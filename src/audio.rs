//! Background PulseAudio / PipeWire monitor capture thread via libpulse-simple FFI.

use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::dsp::{DspState, FFT_SIZE, MAX_BARS};

const PA_STREAM_RECORD: c_int = 2;
const PA_SAMPLE_FLOAT32LE: c_int = 5;

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

unsafe extern "C" {
    fn pa_simple_new(
        server: *const c_char,
        name: *const c_char,
        dir: c_int,
        dev: *const c_char,
        stream_name: *const c_char,
        ss: *const PaSampleSpec,
        map: *const c_void,
        attr: *const PaBufferAttr,
        error: *mut c_int,
    ) -> *mut c_void;
    fn pa_simple_read(s: *mut c_void, data: *mut c_void, bytes: usize, error: *mut c_int) -> c_int;
    fn pa_simple_free(s: *mut c_void);
}

pub struct SharedAudio {
    pub bars: Mutex<[f32; MAX_BARS]>,
    pub num_bars: AtomicUsize,
    pub sensitivity_bits: AtomicU32,
    pub running: AtomicBool,
}

impl SharedAudio {
    pub fn new(num_bars: usize, sensitivity: f32) -> Arc<Self> {
        Arc::new(Self {
            bars: Mutex::new([0.0; MAX_BARS]),
            num_bars: AtomicUsize::new(num_bars.clamp(8, MAX_BARS)),
            sensitivity_bits: AtomicU32::new(sensitivity.to_bits()),
            running: AtomicBool::new(true),
        })
    }

    pub fn set_params(&self, num_bars: usize, sensitivity: f32) {
        self.num_bars.store(num_bars.clamp(8, MAX_BARS), Ordering::Relaxed);
        self.sensitivity_bits.store(sensitivity.to_bits(), Ordering::Relaxed);
    }
}

pub fn spawn_capture_thread(shared: Arc<SharedAudio>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let app_name = CString::new("Cairo-Dock Spectrum").unwrap();
        let stream_name = CString::new("monitor").unwrap();
        let device = CString::new("@DEFAULT_MONITOR@").unwrap();
        let ss = PaSampleSpec {
            format: PA_SAMPLE_FLOAT32LE,
            rate: 48000,
            channels: 1,
        };
        let frag_bytes = (FFT_SIZE * std::mem::size_of::<f32>()) as u32;
        let attr = PaBufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: frag_bytes,
        };

        let mut dsp = DspState::new();
        let mut buf = [0.0f32; FFT_SIZE];

        while shared.running.load(Ordering::Relaxed) {
            let mut err: c_int = 0;
            let pa = unsafe {
                pa_simple_new(
                    ptr::null(),
                    app_name.as_ptr(),
                    PA_STREAM_RECORD,
                    device.as_ptr(),
                    stream_name.as_ptr(),
                    &ss,
                    ptr::null(),
                    &attr,
                    &mut err,
                )
            };
            if pa.is_null() {
                thread::sleep(Duration::from_secs(1));
                continue;
            }

            while shared.running.load(Ordering::Relaxed) {
                let rc = unsafe {
                    pa_simple_read(
                        pa,
                        buf.as_mut_ptr() as *mut c_void,
                        FFT_SIZE * std::mem::size_of::<f32>(),
                        &mut err,
                    )
                };
                if rc < 0 {
                    break;
                }
                let n = shared.num_bars.load(Ordering::Relaxed);
                let sens = f32::from_bits(shared.sensitivity_bits.load(Ordering::Relaxed));
                let levels = dsp.process(&buf, n, sens);
                if let Ok(mut guard) = shared.bars.lock() {
                    guard[..n].copy_from_slice(levels);
                }
            }

            unsafe { pa_simple_free(pa) };
            thread::sleep(Duration::from_millis(500));
        }
    })
}
