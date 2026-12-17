use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const DEFAULT_TITLE: &str = "Spectrum";
const MAX_CHARS: usize = 64;
const SIGTERM: i32 = 15;

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

pub struct SharedMetadata {
    pub running: AtomicBool,
    pub is_playing: AtomicBool,
    pub text: Mutex<String>,
    pub version: AtomicU64,
    pub child_pid: AtomicU32,
}

impl SharedMetadata {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            running: AtomicBool::new(true),
            is_playing: AtomicBool::new(false),
            text: Mutex::new(DEFAULT_TITLE.to_string()),
            version: AtomicU64::new(1),
            child_pid: AtomicU32::new(0),
        })
    }

    fn set_text(&self, new_text: String) {
        if let Ok(mut guard) = self.text.lock() {
            if *guard != new_text {
                *guard = new_text;
                self.version.fetch_add(1, Ordering::Release);
            }
        }
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::Release);
        let pid = self.child_pid.swap(0, Ordering::AcqRel);
        if pid != 0 {
            unsafe {
                kill(pid as i32, SIGTERM);
            }
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", collected.trim_end())
    } else {
        collected
    }
}

fn format_metadata_line(line: &str) -> String {
    let mut parts = line.splitn(3, "|||");
    let status = parts.next().unwrap_or("").trim();
    let artist = parts.next().unwrap_or("").trim();
    let title = parts.next().unwrap_or("").trim();

    if status.eq_ignore_ascii_case("Stopped") || (artist.is_empty() && title.is_empty()) {
        return DEFAULT_TITLE.to_string();
    }

    let base = if artist.is_empty() {
        title.to_string()
    } else if title.is_empty() {
        artist.to_string()
    } else {
        format!("{artist} — {title}")
    };

    let labeled = if status.eq_ignore_ascii_case("Paused") {
        format!("⏸ {base}")
    } else {
        base
    };

    truncate_chars(&labeled, MAX_CHARS)
}

pub fn spawn_metadata_thread(meta: Arc<SharedMetadata>) -> JoinHandle<()> {
    thread::spawn(move || {
        while meta.running.load(Ordering::Acquire) {
            let child = Command::new("playerctl")
                .args([
                    "--follow",
                    "metadata",
                    "--format",
                    "{{status}}|||{{artist}}|||{{title}}",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();

            if let Ok(mut proc) = child {
                meta.child_pid.store(proc.id(), Ordering::Release);
                if let Some(stdout) = proc.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines() {
                        if !meta.running.load(Ordering::Acquire) {
                            break;
                        }
                        match line {
                            Ok(l) => {
                                let status = l.split("|||").next().unwrap_or("").trim();
                                meta.is_playing
                                    .store(status.eq_ignore_ascii_case("Playing"), Ordering::Release);
                                meta.set_text(format_metadata_line(&l));
                            }
                            Err(_) => break,
                        }
                    }
                }
                let _ = proc.kill();
                let _ = proc.wait();
                meta.child_pid.store(0, Ordering::Release);
            }

            if !meta.running.load(Ordering::Acquire) {
                break;
            }
            meta.is_playing.store(false, Ordering::Release);
            meta.set_text(DEFAULT_TITLE.to_string());
            for _ in 0..15 {
                if !meta.running.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    })
}
