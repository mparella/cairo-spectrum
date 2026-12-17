mod audio;
mod dsp;
mod metadata;
mod render;

use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use audio::{spawn_capture_thread, SharedAudio};
use dsp::MAX_BARS;
use metadata::{spawn_metadata_thread, SharedMetadata};

struct UiAnimState {
    hover_alpha: f64,
    btn_hover: [f64; 3],
}

pub struct SpectrumEngine {
    shared: Arc<SharedAudio>,
    meta: Arc<SharedMetadata>,
    ui: Mutex<UiAnimState>,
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
        ui: Mutex::new(UiAnimState {
            hover_alpha: 0.0,
            btn_hover: [0.0; 3],
        }),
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
    eng.shared
        .set_params(num_bars.max(8) as usize, sensitivity as f32);
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_hit_test(width: i32, height: i32, norm_x: f64) -> i32 {
    if width <= 0 || height <= 0 || !norm_x.is_finite() {
        return render::HIT_NONE;
    }
    render::hit_test_button(width as f64, height as f64, norm_x)
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_draw(
    engine: *mut SpectrumEngine,
    cr: *mut c_void,
    width: i32,
    height: i32,
    color_style: i32,
    show_buttons: i32,
    hover_norm_x: f64,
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

    let is_playing = eng.meta.is_playing.load(Ordering::Acquire);
    let hovered = show_buttons != 0 && hover_norm_x.is_finite() && hover_norm_x >= 0.0;

    let (hover_alpha, btn_hover) = if let Ok(mut ui) = eng.ui.lock() {
        if hovered {
            ui.hover_alpha += (1.0 - ui.hover_alpha) * 0.38;
            if ui.hover_alpha > 0.995 {
                ui.hover_alpha = 1.0;
            }
            let active_idx = match render::hit_test_button(width as f64, height as f64, hover_norm_x)
            {
                render::HIT_PREV => Some(0usize),
                render::HIT_PLAY_PAUSE => Some(1usize),
                render::HIT_NEXT => Some(2usize),
                _ => None,
            };
            for (i, val) in ui.btn_hover.iter_mut().enumerate() {
                let target = if active_idx == Some(i) { 1.0 } else { 0.0 };
                *val += (target - *val) * 0.38;
                if (*val - target).abs() < 0.005 {
                    *val = target;
                }
            }
        } else {
            ui.hover_alpha *= 1.0 - 0.26;
            if ui.hover_alpha < 0.005 {
                ui.hover_alpha = 0.0;
                ui.btn_hover = [0.0; 3];
            }
        }
        (ui.hover_alpha, ui.btn_hover)
    } else {
        (0.0, [0.0; 3])
    };

    render::draw_spectrum(
        cr,
        width,
        height,
        &snapshot[..n],
        color_style,
        show_buttons != 0,
        is_playing,
        hover_alpha,
        btn_hover,
    );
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
