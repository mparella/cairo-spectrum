//! Cairo dot-matrix spectrum visualizer & hover transport overlay renderer.

use std::ffi::c_void;

unsafe extern "C" {
    fn cairo_save(cr: *mut c_void);
    fn cairo_restore(cr: *mut c_void);
    fn cairo_set_operator(cr: *mut c_void, op: i32);
    fn cairo_paint(cr: *mut c_void);
    fn cairo_set_source_rgba(cr: *mut c_void, r: f64, g: f64, b: f64, a: f64);
    fn cairo_rectangle(cr: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn cairo_fill(cr: *mut c_void);
    fn cairo_stroke(cr: *mut c_void);
    fn cairo_set_line_width(cr: *mut c_void, width: f64);
    fn cairo_new_path(cr: *mut c_void);
    fn cairo_move_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_line_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_curve_to(
        cr: *mut c_void,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x3: f64,
        y3: f64,
    );
    fn cairo_arc(cr: *mut c_void, xc: f64, yc: f64, radius: f64, angle1: f64, angle2: f64);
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

/// Active accent RGB used to highlight whichever transport button is hovered.
fn accent_color(style: i32) -> (f64, f64, f64) {
    match style {
        // Accent Blue -> bright electric cyan-blue
        1 => (0.24, 0.82, 1.00),
        // Monochrome -> pure crisp white
        2 => (1.00, 1.00, 1.00),
        // Synthwave -> electric cyan
        _ => (0.18, 0.90, 1.00),
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub const HIT_PREV: i32 = -1;
pub const HIT_PLAY_PAUSE: i32 = 0;
pub const HIT_NEXT: i32 = 1;
pub const HIT_NONE: i32 = 2;

/// Shared horizontal transport cluster layout: returns `(center_x, button_spacing, pill_w, btn_pill_w)`.
pub fn button_layout(w: f64, h: f64) -> (f64, f64, f64, f64) {
    let cx = w * 0.5;
    let spacing = (h * 0.95).clamp(24.0, 44.0).min(w * 0.28);
    let btn_pill_w = (spacing * 0.84).clamp(20.0, 34.0);
    let pill_w = (spacing * 2.0 + btn_pill_w + 8.0).min((w - 4.0).max(24.0));
    (cx, spacing, pill_w, btn_pill_w)
}

/// Map a normalized horizontal cursor coordinate `norm_x` in `[0.0, 1.0]` to:
/// `-1` = Previous, `0` = Play/Pause, `1` = Next, `2` = Outside button capsule.
pub fn hit_test_button(w: f64, h: f64, norm_x: f64) -> i32 {
    if !(0.0..=1.0).contains(&norm_x) {
        return HIT_NONE;
    }
    let x = norm_x * w;
    let (cx, spacing, pill_w, _) = button_layout(w, h);
    let pill_half = pill_w * 0.5;
    if x < cx - pill_half || x > cx + pill_half {
        return HIT_NONE;
    }
    let mid_half = spacing * 0.5;
    if x < cx - mid_half {
        HIT_PREV
    } else if x > cx + mid_half {
        HIT_NEXT
    } else {
        HIT_PLAY_PAUSE
    }
}

/// Trace a clockwise rounded rectangle path.
unsafe fn path_rounded_rect(cr: *mut c_void, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let pi = std::f64::consts::PI;
    unsafe {
        cairo_new_path(cr);
        cairo_arc(cr, x + w - r, y + r, r, -0.5 * pi, 0.0);
        cairo_arc(cr, x + w - r, y + h - r, r, 0.0, 0.5 * pi);
        cairo_arc(cr, x + r, y + h - r, r, 0.5 * pi, pi);
        cairo_arc(cr, x + r, y + r, r, pi, 1.5 * pi);
        cairo_close_path(cr);
    }
}

/// Trace a triangle with smooth quadratic-Bezier rounded corners.
unsafe fn path_rounded_triangle(cr: *mut c_void, pts: [(f64, f64); 3], corner_inset: f64) {
    unsafe {
        cairo_new_path(cr);
        for i in 0..3 {
            let prev = pts[(i + 2) % 3];
            let curr = pts[i];
            let next = pts[(i + 1) % 3];

            let v1x = prev.0 - curr.0;
            let v1y = prev.1 - curr.1;
            let len1 = (v1x * v1x + v1y * v1y).sqrt().max(1e-6);

            let v2x = next.0 - curr.0;
            let v2y = next.1 - curr.1;
            let len2 = (v2x * v2x + v2y * v2y).sqrt().max(1e-6);

            let d = corner_inset.min(len1 * 0.38).min(len2 * 0.38);

            let ax = curr.0 + (v1x / len1) * d;
            let ay = curr.1 + (v1y / len1) * d;
            let bx = curr.0 + (v2x / len2) * d;
            let by = curr.1 + (v2y / len2) * d;

            if i == 0 {
                cairo_move_to(cr, ax, ay);
            } else {
                cairo_line_to(cr, ax, ay);
            }

            let c1x = ax + (2.0 / 3.0) * (curr.0 - ax);
            let c1y = ay + (2.0 / 3.0) * (curr.1 - ay);
            let c2x = bx + (2.0 / 3.0) * (curr.0 - bx);
            let c2y = by + (2.0 / 3.0) * (curr.1 - by);
            cairo_curve_to(cr, c1x, c1y, c2x, c2y, bx, by);
        }
        cairo_close_path(cr);
    }
}

/// Draw a sleek rounded single-triangle skip button (`|<` for dir < 0, `>|` for dir > 0).
unsafe fn draw_skip_button(
    cr: *mut c_void,
    cx: f64,
    cy: f64,
    size: f64,
    dir: f64,
    color: (f64, f64, f64, f64),
) {
    let tri_w = size * 0.80;
    let bar_w = (size * 0.18).clamp(1.6, 2.5);
    let bar_h = size * 0.90;
    let gap = (size * 0.08).clamp(0.8, 1.5);
    let total_w = bar_w + gap + tri_w;
    let x0 = cx - total_w * 0.5;
    let corner_inset = (size * 0.21).clamp(1.2, 3.0);

    unsafe {
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        if dir < 0.0 {
            // Previous: |<
            path_rounded_rect(cr, x0, cy - bar_h * 0.5, bar_w, bar_h, bar_w * 0.5);
            cairo_fill(cr);

            let tx = x0 + bar_w + gap;
            path_rounded_triangle(
                cr,
                [
                    (tx, cy),
                    (tx + tri_w, cy - size * 0.5),
                    (tx + tri_w, cy + size * 0.5),
                ],
                corner_inset,
            );
            cairo_fill(cr);
        } else {
            // Next: >|
            let tx = x0;
            path_rounded_triangle(
                cr,
                [
                    (tx, cy - size * 0.5),
                    (tx + tri_w, cy),
                    (tx, cy + size * 0.5),
                ],
                corner_inset,
            );
            cairo_fill(cr);

            path_rounded_rect(
                cr,
                tx + tri_w + gap,
                cy - bar_h * 0.5,
                bar_w,
                bar_h,
                bar_w * 0.5,
            );
            cairo_fill(cr);
        }
    }
}

/// Draw the larger centered Play (rounded triangle) or Pause (two rounded pill bars) icon.
unsafe fn draw_play_pause_button(
    cr: *mut c_void,
    cx: f64,
    cy: f64,
    size: f64,
    is_playing: bool,
    color: (f64, f64, f64, f64),
) {
    unsafe {
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        if is_playing {
            let bar_h = size * 0.88;
            let bar_w = (size * 0.26).clamp(2.4, 4.2);
            let gap = (size * 0.24).clamp(2.2, 4.0);
            let total_w = bar_w * 2.0 + gap;
            let x0 = cx - total_w * 0.5;
            let r = bar_w * 0.45;

            path_rounded_rect(cr, x0, cy - bar_h * 0.5, bar_w, bar_h, r);
            cairo_fill(cr);
            path_rounded_rect(cr, x0 + bar_w + gap, cy - bar_h * 0.5, bar_w, bar_h, r);
            cairo_fill(cr);
        } else {
            let tri_w = size * 0.86;
            let shift = tri_w * 0.08;
            let left_x = cx - tri_w * 0.5 + shift;
            let corner_inset = (size * 0.21).clamp(1.5, 3.6);
            path_rounded_triangle(
                cr,
                [
                    (left_x, cy - size * 0.5),
                    (left_x + tri_w, cy),
                    (left_x, cy + size * 0.5),
                ],
                corner_inset,
            );
            cairo_fill(cr);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_spectrum(
    cr: *mut c_void,
    width: i32,
    height: i32,
    bars: &[f32],
    color_style: i32,
    show_buttons: bool,
    is_playing: bool,
    hover_alpha: f64,
    btn_hover: [f64; 3],
) {
    if cr.is_null() || width <= 4 || height <= 4 || bars.is_empty() {
        return;
    }
    let w = width as f64;
    let h = height as f64;
    let overlay_alpha = if show_buttons {
        hover_alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };

    unsafe {
        cairo_save(cr);
        cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
        cairo_paint(cr);
        cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

        // Full-width spectrum bars (dim smoothly while the hover transport overlay is visible).
        let spec_x = 4.0;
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
        let spec_dim = 1.0 - 0.72 * overlay_alpha;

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
                let base_alpha = if r == 0 && level < 0.04 { 0.38 } else { 0.96 };
                let y = bottom_y - r as f64 * row_step;
                cairo_set_source_rgba(cr, cr_r, cr_g, cr_b, base_alpha * spec_dim);
                cairo_rectangle(cr, x, y, dot_w, dot_h);
                cairo_fill(cr);
            }
        }

        // Hover-only centered transport overlay: |<  Play/Pause  >|
        if overlay_alpha > 0.005 {
            let (cx, spacing, pill_w, btn_pill_w) = button_layout(w, h);
            let cy = h * 0.5;
            let (acc_r, acc_g, acc_b) = accent_color(color_style);

            let pill_h = (h * 0.80).clamp(20.0, 34.0);
            let btn_pill_h = (pill_h - 4.0).max(16.0);

            // Subtle dark frosted capsule behind the controls for crisp contrast.
            path_rounded_rect(
                cr,
                cx - pill_w * 0.5,
                cy - pill_h * 0.5,
                pill_w,
                pill_h,
                pill_h * 0.5,
            );
            cairo_set_source_rgba(cr, 0.04, 0.05, 0.08, 0.46 * overlay_alpha);
            cairo_fill(cr);

            path_rounded_rect(
                cr,
                cx - pill_w * 0.5 + 0.5,
                cy - pill_h * 0.5 + 0.5,
                (pill_w - 1.0).max(1.0),
                (pill_h - 1.0).max(1.0),
                pill_h * 0.5,
            );
            cairo_set_line_width(cr, 1.0);
            cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.09 * overlay_alpha);
            cairo_stroke(cr);

            let centers = [cx - spacing, cx, cx + spacing];
            let play_size = (h * 0.42).clamp(11.0, 17.5);
            let skip_size = play_size * 0.72;

            for idx in 0..3 {
                let bh = btn_hover[idx].clamp(0.0, 1.0);
                let bx = centers[idx];

                // Soft accent pill behind the actively hovered button.
                if bh > 0.01 {
                    let hp_w = if idx == 1 { btn_pill_w * 1.04 } else { btn_pill_w };
                    path_rounded_rect(
                        cr,
                        bx - hp_w * 0.5,
                        cy - btn_pill_h * 0.5,
                        hp_w,
                        btn_pill_h,
                        btn_pill_h * 0.5,
                    );
                    cairo_set_source_rgba(cr, acc_r, acc_g, acc_b, 0.22 * bh * overlay_alpha);
                    cairo_fill(cr);
                }

                // Crisp white/silver by default -> active accent color on individual hover.
                let (base_r, base_g, base_b, base_a) = if idx == 1 {
                    (0.96, 0.97, 1.00, 0.94)
                } else {
                    (0.90, 0.92, 0.96, 0.82)
                };
                let color = (
                    lerp(base_r, acc_r, bh),
                    lerp(base_g, acc_g, bh),
                    lerp(base_b, acc_b, bh),
                    lerp(base_a, 1.00, bh) * overlay_alpha,
                );
                let pop_scale = 1.0 + 0.08 * bh;

                match idx {
                    0 => draw_skip_button(cr, bx, cy, skip_size * pop_scale, -1.0, color),
                    1 => draw_play_pause_button(
                        cr,
                        bx,
                        cy,
                        play_size * pop_scale,
                        is_playing,
                        color,
                    ),
                    _ => draw_skip_button(cr, bx, cy, skip_size * pop_scale, 1.0, color),
                }
            }
        }

        cairo_restore(cr);
    }
}
