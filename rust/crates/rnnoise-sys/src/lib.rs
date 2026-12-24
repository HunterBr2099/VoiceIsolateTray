//! Safe wrapper around the statically compiled RNNoise v0.1 C library
//! (`vendor/rnnoise` + `native/rnn_optimized.c`).

use std::ffi::c_void;
use std::sync::Mutex;

pub const FRAME_SIZE: usize = 480;

unsafe extern "C" {
    fn rnnoise_create() -> *mut c_void;
    fn rnnoise_destroy(state: *mut c_void);
    fn rnnoise_process_frame(state: *mut c_void, out: *mut f32, input: *const f32) -> f32;
}

static INIT_LOCK: Mutex<()> = Mutex::new(());

/// Owns a native `DenoiseState*` from RNNoise v0.1.
pub struct Denoiser {
    state: *mut c_void,
}

// SAFETY: Each Denoiser owns an independent RNNoise DenoiseState allocation.
// Shared read-only FFT/DCT tables are initialized under `INIT_LOCK` during `new()`.
unsafe impl Send for Denoiser {}

impl Denoiser {
    pub fn backend_name() -> &'static str {
        if cfg!(target_feature = "avx2") {
            "static-rnnoise (AVX2)"
        } else {
            "static-rnnoise (x64)"
        }
    }

    /// Creates a new RNNoise denoiser state and warms up shared tables under a mutex.
    pub fn new() -> Result<Self, &'static str> {
        let _guard = INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `rnnoise_create` allocates and returns a new DenoiseState or null on OOM.
        let state = unsafe { rnnoise_create() };
        if state.is_null() {
            return Err("RNNoise initialization failed (out of memory).");
        }
        // RNNoise v0.1 initializes a shared FFT table on the first processed frame.
        let mut silence = [0.0f32; FRAME_SIZE];
        // SAFETY: `state` is non-null and `silence` has exactly `FRAME_SIZE` floats.
        unsafe {
            rnnoise_process_frame(state, silence.as_mut_ptr(), silence.as_ptr());
        }
        Ok(Self { state })
    }

    /// Processes a single 480-sample (10 ms @ 48 kHz) frame in PCM16 float scale (`[-32768, 32768]`).
    /// Returns the model's voice activity probability in `[0.0, 1.0]`.
    pub fn process_frame(&mut self, input: &[f32; FRAME_SIZE], output: &mut [f32; FRAME_SIZE]) -> f32 {
        // SAFETY: `self.state` is valid for the lifetime of `self`, and both arrays have length `FRAME_SIZE`.
        unsafe { rnnoise_process_frame(self.state, output.as_mut_ptr(), input.as_ptr()) }
    }
}

impl Drop for Denoiser {
    fn drop(&mut self) {
        if !self.state.is_null() {
            // SAFETY: `self.state` was allocated by `rnnoise_create` and has not been freed yet.
            unsafe {
                rnnoise_destroy(self.state);
            }
            self.state = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_synthetic_noise() {
        let mut denoiser = Denoiser::new().expect("rnnoise init");
        let mut input = [0.0f32; FRAME_SIZE];
        let mut output = [0.0f32; FRAME_SIZE];
        let mut state: u32 = 0x1234_5678;

        let mut in_energy = 0.0f64;
        let mut out_energy = 0.0f64;
        for frame_idx in 0..80 {
            for sample in &mut input {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let normalized = ((state >> 8) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0;
                *sample = normalized * 0.05 * 32768.0;
            }
            let vad = denoiser.process_frame(&input, &mut output);
            assert!(vad.is_finite());
            if frame_idx >= 20 {
                in_energy += input.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
                out_energy += output.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
            }
        }
        let reduction_db = 10.0 * ((in_energy + 1e-12) / (out_energy + 1e-12)).log10();
        assert!(
            reduction_db > 10.0,
            "expected >10 dB noise reduction, got {reduction_db:.2} dB"
        );
    }
}
