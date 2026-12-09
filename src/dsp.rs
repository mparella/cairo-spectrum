//! x86-64 AVX2 + FMA DSP routines for real-time audio spectrum analysis.

use std::arch::asm;
use std::f32::consts::PI;

pub const FFT_SIZE: usize = 512;
pub const MAX_BARS: usize = 48;

pub struct DspState {
    hann: [f32; FFT_SIZE],
    re: [f32; FFT_SIZE],
    im: [f32; FFT_SIZE],
    mag: [f32; FFT_SIZE / 2],
    bars: [f32; MAX_BARS],
    target: [f32; MAX_BARS],
    twiddle_re: [f32; FFT_SIZE / 2],
    twiddle_im: [f32; FFT_SIZE / 2],
    bitrev: [usize; FFT_SIZE],
}

impl DspState {
    pub fn new() -> Self {
        let mut hann = [0.0f32; FFT_SIZE];
        for i in 0..FFT_SIZE {
            hann[i] = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
        }
        let mut twiddle_re = [0.0f32; FFT_SIZE / 2];
        let mut twiddle_im = [0.0f32; FFT_SIZE / 2];
        for k in 0..(FFT_SIZE / 2) {
            let angle = -2.0 * PI * k as f32 / FFT_SIZE as f32;
            twiddle_re[k] = angle.cos();
            twiddle_im[k] = angle.sin();
        }
        let mut bitrev = [0usize; FFT_SIZE];
        let bits = FFT_SIZE.trailing_zeros();
        for i in 0..FFT_SIZE {
            bitrev[i] = i.reverse_bits() >> (usize::BITS - bits);
        }
        Self {
            hann,
            re: [0.0; FFT_SIZE],
            im: [0.0; FFT_SIZE],
            mag: [0.0; FFT_SIZE / 2],
            bars: [0.0; MAX_BARS],
            target: [0.0; MAX_BARS],
            twiddle_re,
            twiddle_im,
            bitrev,
        }
    }

    /// Process 512 mono f32 audio samples into `num_bars` smoothed 0..1 levels.
    pub fn process(&mut self, input: &[f32; FFT_SIZE], num_bars: usize, sensitivity: f32) -> &[f32] {
        let n_bars = num_bars.clamp(8, MAX_BARS);

        // 1. Copy & apply Hann window using inline x86-64 AVX2 assembly
        self.re.copy_from_slice(input);
        self.im.fill(0.0);
        avx2_hann_window(&mut self.re, &self.hann);

        // 2. Bit-reversal permutation
        for i in 0..FFT_SIZE {
            let j = self.bitrev[i];
            if i < j {
                self.re.swap(i, j);
            }
        }

        // 3. In-place radix-2 Cooley-Tukey FFT
        let mut len = 2;
        while len <= FFT_SIZE {
            let half = len / 2;
            let step = FFT_SIZE / len;
            let mut i = 0;
            while i < FFT_SIZE {
                for j in 0..half {
                    let tw_idx = j * step;
                    let wr = self.twiddle_re[tw_idx];
                    let wi = self.twiddle_im[tw_idx];
                    let u_r = self.re[i + j];
                    let u_i = self.im[i + j];
                    let v_r = self.re[i + j + half] * wr - self.im[i + j + half] * wi;
                    let v_i = self.re[i + j + half] * wi + self.im[i + j + half] * wr;
                    self.re[i + j] = u_r + v_r;
                    self.im[i + j] = u_i + v_i;
                    self.re[i + j + half] = u_r - v_r;
                    self.im[i + j + half] = u_i - v_i;
                }
                i += len;
            }
            len <<= 1;
        }

        // 4. Magnitude of first N/2 bins using inline x86-64 AVX2 + FMA assembly
        avx2_magnitude(&self.re[..FFT_SIZE / 2], &self.im[..FFT_SIZE / 2], &mut self.mag);

        // 5. Log-spaced frequency bin aggregation (approx 55 Hz -> 14 kHz at 48 kHz)
        let min_bin = 1.0f32;
        let max_bin = (FFT_SIZE / 2 - 1) as f32 * 0.62;
        let log_ratio = (max_bin / min_bin).ln();

        for b in 0..n_bars {
            let f0 = min_bin * (log_ratio * (b as f32 / n_bars as f32)).exp();
            let f1 = min_bin * (log_ratio * ((b + 1) as f32 / n_bars as f32)).exp();
            let i0 = (f0.floor() as usize).clamp(1, FFT_SIZE / 2 - 1);
            let i1 = (f1.ceil() as usize).clamp(i0 + 1, FFT_SIZE / 2);

            let mut peak = 0.0f32;
            for k in i0..i1 {
                if self.mag[k] > peak {
                    peak = self.mag[k];
                }
            }
            // Gentle treble tilt + dB compression so bass & highs look balanced
            let tilt = 1.0 + 0.65 * (b as f32 / n_bars as f32);
            let scaled = (peak / (FFT_SIZE as f32 * 0.14)) * sensitivity * tilt;
            let db = if scaled > 1e-5 {
                ((scaled.ln() + 4.8) / 4.8).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.target[b] = db;
        }
        for b in n_bars..MAX_BARS {
            self.target[b] = 0.0;
        }

        // 6. Exponential attack/decay smoothing across all bars using inline AVX2 + FMA assembly
        avx2_smooth_bars(&mut self.bars, &self.target, 0.58, 0.16);
        &self.bars[..n_bars]
    }
}

/// Inline x86-64 AVX2 Hann window multiplication (8 f32 samples per iteration).
#[inline(never)]
fn avx2_hann_window(samples: &mut [f32; FFT_SIZE], weights: &[f32; FFT_SIZE]) {
    let mut i = 0usize;
    let s_ptr = samples.as_mut_ptr();
    let w_ptr = weights.as_ptr();
    while i < FFT_SIZE {
        unsafe {
            asm!(
                "vmovups ymm0, [{s}]",
                "vmovups ymm1, [{w}]",
                "vmulps ymm0, ymm0, ymm1",
                "vmovups [{s}], ymm0",
                s = in(reg) s_ptr.add(i),
                w = in(reg) w_ptr.add(i),
                out("ymm0") _,
                out("ymm1") _,
                options(nostack, preserves_flags),
            );
        }
        i += 8;
    }
}

/// Inline x86-64 AVX2 + FMA complex magnitude: sqrt(re*re + im*im), 8 bins per iteration.
#[inline(never)]
fn avx2_magnitude(re: &[f32], im: &[f32], out: &mut [f32]) {
    let n = out.len() & !7;
    let mut i = 0usize;
    let r_ptr = re.as_ptr();
    let i_ptr = im.as_ptr();
    let o_ptr = out.as_mut_ptr();
    while i < n {
        unsafe {
            asm!(
                "vmovups ymm0, [{r}]",
                "vmovups ymm1, [{im}]",
                "vmulps ymm0, ymm0, ymm0",
                "vfmadd231ps ymm0, ymm1, ymm1",
                "vsqrtps ymm0, ymm0",
                "vmovups [{o}], ymm0",
                r = in(reg) r_ptr.add(i),
                im = in(reg) i_ptr.add(i),
                o = in(reg) o_ptr.add(i),
                out("ymm0") _,
                out("ymm1") _,
                options(nostack, preserves_flags),
            );
        }
        i += 8;
    }
}

/// Inline x86-64 AVX2 + FMA attack/decay smoothing across 8 bars per iteration:
/// alpha = (target > cur) ? attack : decay;
/// cur = cur + (target - cur) * alpha;
#[inline(never)]
fn avx2_smooth_bars(cur: &mut [f32; MAX_BARS], target: &[f32; MAX_BARS], attack: f32, decay: f32) {
    let mut i = 0usize;
    let c_ptr = cur.as_mut_ptr();
    let t_ptr = target.as_ptr();
    let atk = attack;
    let dec = decay;
    while i < MAX_BARS {
        unsafe {
            asm!(
                "vbroadcastss ymm3, dword ptr [{atk}]",
                "vbroadcastss ymm4, dword ptr [{dec}]",
                "vmovups ymm0, [{c}]",
                "vmovups ymm1, [{t}]",
                "vcmpps ymm2, ymm0, ymm1, 1",       // ymm2 = (cur < target) ? 0xFFFFFFFF : 0
                "vblendvps ymm2, ymm4, ymm3, ymm2", // ymm2 = (cur < target) ? attack : decay
                "vsubps ymm1, ymm1, ymm0",          // target - cur
                "vfmadd231ps ymm0, ymm1, ymm2",     // cur += (target - cur) * alpha
                "vmovups [{c}], ymm0",
                c = in(reg) c_ptr.add(i),
                t = in(reg) t_ptr.add(i),
                atk = in(reg) &atk,
                dec = in(reg) &dec,
                out("ymm0") _,
                out("ymm1") _,
                out("ymm2") _,
                out("ymm3") _,
                out("ymm4") _,
                options(nostack, preserves_flags),
            );
        }
        i += 8;
    }
}
