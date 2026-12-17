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
pub extern "C" fn spectrum_engine_num_color_styles() -> i32 {
    render::NUM_COLOR_STYLES
}

fn parse_custom_colors(custom_colors: *const f64) -> [(f64, f64, f64); 3] {
    if !custom_colors.is_null() {
        let s = unsafe { std::slice::from_raw_parts(custom_colors, 9) };
        [
            (s[0].clamp(0.0, 1.0), s[1].clamp(0.0, 1.0), s[2].clamp(0.0, 1.0)),
            (s[3].clamp(0.0, 1.0), s[4].clamp(0.0, 1.0), s[5].clamp(0.0, 1.0)),
            (s[6].clamp(0.0, 1.0), s[7].clamp(0.0, 1.0), s[8].clamp(0.0, 1.0)),
        ]
    } else {
        [(1.00, 0.17, 0.84), (0.49, 0.30, 1.00), (0.00, 0.90, 1.00)]
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_sample_gradient(
    color_style: i32,
    custom_colors: *const f64,
    out_rgb_15: *mut f64,
) {
    if out_rgb_15.is_null() {
        return;
    }
    let stops = render::style_stops(color_style, parse_custom_colors(custom_colors));
    let out = unsafe { std::slice::from_raw_parts_mut(out_rgb_15, 15) };
    let fracs = [0.0, 0.25, 0.5, 0.75, 1.0];
    for (idx, &t) in fracs.iter().enumerate() {
        let (r, g, b) = render::dot_color(stops, t);
        out[idx * 3] = r;
        out[idx * 3 + 1] = g;
        out[idx * 3 + 2] = b;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_draw_preview(
    cr: *mut c_void,
    width: i32,
    height: i32,
    num_bars: i32,
    color_style: i32,
    custom_colors: *const f64,
    show_buttons: i32,
    is_playing: i32,
    phase: f64,
    hover_alpha: f64,
    btn_hover: *const f64,
) {
    let n = (num_bars.clamp(8, MAX_BARS as i32)) as usize;
    let mut bars = [0.0f32; MAX_BARS];
    let playing = is_playing != 0;
    for (i, slot) in bars[..n].iter_mut().enumerate() {
        let env = ((i as f64 / (n.saturating_sub(1).max(1)) as f64) * std::f64::consts::PI).sin();
        let wave = if playing {
            let w1 = (phase * 1.6 + i as f64 * 0.45).sin();
            let w2 = (phase * 0.9 - i as f64 * 0.22).cos();
            0.14 + 0.84 * env * (0.55 + 0.45 * (w1 * w2).abs())
        } else {
            0.10 + 0.16 * env
        };
        *slot = wave.clamp(0.05, 0.98) as f32;
    }

    let bh = if !btn_hover.is_null() {
        let s = unsafe { std::slice::from_raw_parts(btn_hover, 3) };
        [s[0], s[1], s[2]]
    } else {
        [0.0; 3]
    };

    render::draw_spectrum(
        cr,
        width,
        height,
        &bars[..n],
        color_style,
        parse_custom_colors(custom_colors),
        show_buttons != 0,
        playing,
        hover_alpha,
        bh,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn spectrum_engine_draw(
    engine: *mut SpectrumEngine,
    cr: *mut c_void,
    width: i32,
    height: i32,
    color_style: i32,
    custom_colors: *const f64,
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

    let custom = parse_custom_colors(custom_colors);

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
        custom,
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
