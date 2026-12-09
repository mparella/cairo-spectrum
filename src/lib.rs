mod audio;
mod dsp;
mod metadata;
mod render;

use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::JoinHandle;

use audio::{spawn_capture_thread, SharedAudio};
use dsp::MAX_BARS;
use metadata::{spawn_metadata_thread, SharedMetadata};

pub struct SpectrumEngine {
    shared: Arc<SharedAudio>,
    meta: Arc<SharedMetadata>,
    _audio_thread: JoinHandle<()>,
    _meta_thread: JoinHandle<()>,
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_new(num_bars: i32, sensitivity: f64) -> *mut SpectrumEngine {
    let shared = SharedAudio::new(num_bars.max(8) as usize, sensitivity as f32);
    let audio_thread = spawn_capture_thread(Arc::clone(&shared));
    let meta = SharedMetadata::new();
    let meta_thread = spawn_metadata_thread(Arc::clone(&meta));
    Box::into_raw(Box::new(SpectrumEngine {
        shared,
        meta,
        _audio_thread: audio_thread,
        _meta_thread: meta_thread,
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_update_config(
    engine: *mut SpectrumEngine,
    num_bars: i32,
    sensitivity: f64,
) {
    if engine.is_null() {
        return;
    }
    let eng = unsafe { &*engine };
    eng.shared.set_params(num_bars.max(8) as usize, sensitivity as f32);
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_draw(
    engine: *mut SpectrumEngine,
    cr: *mut c_void,
    width: i32,
    height: i32,
    color_style: i32,
    show_buttons: i32,
) {
    if engine.is_null() {
        return;
    }
    let eng = unsafe { &*engine };
    let n = eng.shared.num_bars.load(Ordering::Relaxed).min(MAX_BARS);
    let mut snapshot = [0.0f32; MAX_BARS];
    if let Ok(guard) = eng.shared.bars.lock() {
        snapshot[..n].copy_from_slice(&guard[..n]);
    }
    render::draw_spectrum(cr, width, height, &snapshot[..n], color_style, show_buttons != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_poll_title(
    engine: *mut SpectrumEngine,
    last_version: *mut u64,
    buf: *mut c_char,
    buf_len: usize,
) -> i32 {
    if engine.is_null() || last_version.is_null() || buf.is_null() || buf_len == 0 {
        return 0;
    }
    let eng = unsafe { &*engine };
    let ver = eng.meta.version.load(Ordering::Acquire);
    let prev = unsafe { *last_version };
    if ver == prev {
        return 0;
    }
    if let Ok(guard) = eng.meta.text.lock() {
        let bytes = guard.as_bytes();
        let copy_len = bytes.len().min(buf_len - 1);
        // Avoid splitting a multi-byte UTF-8 sequence if truncated by buf_len.
        let mut end = copy_len;
        while end > 0 && !guard.is_char_boundary(end) {
            end -= 1;
        }
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, end);
            *buf.add(end) = 0;
            *last_version = ver;
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_free(engine: *mut SpectrumEngine) {
    if engine.is_null() {
        return;
    }
    let eng = unsafe { Box::from_raw(engine) };
    eng.shared.running.store(false, Ordering::Relaxed);
    eng.meta.stop();
}
