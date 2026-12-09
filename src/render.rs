//! Cairo dot-matrix spectrum visualizer & skip button renderer.

use std::ffi::c_void;

unsafe extern "C" {
    fn cairo_save(cr: *mut c_void);
    fn cairo_restore(cr: *mut c_void);
    fn cairo_set_operator(cr: *mut c_void, op: i32);
    fn cairo_paint(cr: *mut c_void);
    fn cairo_set_source_rgba(cr: *mut c_void, r: f64, g: f64, b: f64, a: f64);
    fn cairo_rectangle(cr: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn cairo_fill(cr: *mut c_void);
    fn cairo_move_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_line_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_close_path(cr: *mut c_void);
}

const CAIRO_OPERATOR_CLEAR: i32 = 0;
const CAIRO_OPERATOR_OVER: i32 = 2;

/// Compute RGB color for a normalized vertical dot position `t` (0.0 = bottom, 1.0 = top).
fn dot_color(style: i32, t: f64) -> (f64, f64, f64) {
    match style {
        // 1: Accent Blue (#0090e1 -> electric cyan #4de8ff)
        1 => {
            let r = 0.00 + 0.30 * t;
            let g = 0.45 + 0.48 * t;
            let b = 0.85 + 0.15 * t;
            (r, g, b)
        }
        // 2: Monochrome (crisp silver/white matching tray icons)
        2 => {
            let v = 0.78 + 0.22 * t;
            (v, v, v)
        }
        // 0: Synthwave (magenta #ff2bd6 -> purple #7c4dff -> cyan #00e5ff)
        _ => {
            if t < 0.5 {
                let u = t * 2.0;
                (
                    1.00 + (0.49 - 1.00) * u,
                    0.17 + (0.30 - 0.17) * u,
                    0.84 + (1.00 - 0.84) * u,
                )
            } else {
                let u = (t - 0.5) * 2.0;
                (
                    0.49 + (0.00 - 0.49) * u,
                    0.30 + (0.90 - 0.30) * u,
                    1.00,
                )
            }
        }
    }
}

/// Draw crisp vector previous (dir = -1) or next (dir = +1) skip icon.
unsafe fn draw_skip_icon(cr: *mut c_void, cx: f64, cy: f64, size: f64, dir: f64) {
    let h = size * 0.5;
    let bar_w = (size * 0.18).max(1.4);
    let tri_w = size * 0.48;
    unsafe {
        cairo_set_source_rgba(cr, 0.94, 0.94, 0.96, 0.82);
        if dir < 0.0 {
            // Previous: |<
            let x0 = cx - (bar_w + tri_w) * 0.5;
            cairo_rectangle(cr, x0, cy - h, bar_w, size);
            cairo_fill(cr);

            let tx = x0 + bar_w + 0.6;
            cairo_move_to(cr, tx, cy);
            cairo_line_to(cr, tx + tri_w, cy - h);
            cairo_line_to(cr, tx + tri_w, cy + h);
            cairo_close_path(cr);
            cairo_fill(cr);
        } else {
            // Next: >|
            let x0 = cx - (bar_w + tri_w) * 0.5;
            cairo_move_to(cr, x0, cy - h);
            cairo_line_to(cr, x0 + tri_w, cy);
            cairo_line_to(cr, x0, cy + h);
            cairo_close_path(cr);
            cairo_fill(cr);

            cairo_rectangle(cr, x0 + tri_w + 0.6, cy - h, bar_w, size);
            cairo_fill(cr);
        }
    }
}

pub fn draw_spectrum(
    cr: *mut c_void,
    width: i32,
    height: i32,
    bars: &[f32],
    color_style: i32,
    show_buttons: bool,
) {
    if cr.is_null() || width <= 4 || height <= 4 || bars.is_empty() {
        return;
    }
    let w = width as f64;
    let h = height as f64;

    unsafe {
        cairo_save(cr);
        cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
        cairo_paint(cr);
        cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

        let btn_zone = if show_buttons { (h * 0.85).clamp(16.0, 26.0) } else { 0.0 };
        if show_buttons {
            let icon_sz = (h * 0.42).clamp(8.0, 13.0);
            draw_skip_icon(cr, btn_zone * 0.5, h * 0.5, icon_sz, -1.0);
            draw_skip_icon(cr, w - btn_zone * 0.5, h * 0.5, icon_sz, 1.0);
        }

        let spec_x = btn_zone + 3.0;
        let spec_w = (w - 2.0 * spec_x).max(8.0);
        let pad_y = (h * 0.14).max(2.0);
        let spec_h = (h - 2.0 * pad_y).max(6.0);

        let n = bars.len();
        let col_step = spec_w / n as f64;
        let dot_w = (col_step * 0.68).clamp(1.5, 4.0);
        let dot_h = (dot_w * 0.85).clamp(1.5, 3.2);
        let row_gap = (dot_h * 0.45).max(1.0);
        let row_step = dot_h + row_gap;
        let max_rows = ((spec_h + row_gap) / row_step).floor().max(3.0) as usize;

        let bottom_y = h - pad_y - dot_h;

        for (i, &level) in bars.iter().enumerate() {
            let x = spec_x + i as f64 * col_step + (col_step - dot_w) * 0.5;
            let lit = ((level as f64 * max_rows as f64).round() as usize).clamp(1, max_rows);

            for r in 0..lit {
                let t = if max_rows > 1 {
                    r as f64 / (max_rows - 1) as f64
                } else {
                    0.0
                };
                let (cr_r, cr_g, cr_b) = dot_color(color_style, t);
                let alpha = if r == 0 && level < 0.04 { 0.38 } else { 0.96 };
                let y = bottom_y - r as f64 * row_step;
                cairo_set_source_rgba(cr, cr_r, cr_g, cr_b, alpha);
                cairo_rectangle(cr, x, y, dot_w, dot_h);
                cairo_fill(cr);
            }
        }

        cairo_restore(cr);
    }
}
