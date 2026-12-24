use rnnoise_sys::{Denoiser, FRAME_SIZE};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

/// Real-time 48 kHz mono RNNoise frame processor with 1-frame dry alignment,
/// smoothed wet/dry blend, and optional VAD speech-focus gate.
pub struct FrameProcessor {
    denoiser: Denoiser,
    frame: [f32; FRAME_SIZE],
    wet: [f32; FRAME_SIZE],
    dry_delay: [f32; FRAME_SIZE],
    output: [f32; FRAME_SIZE],
    filled: usize,
    mix: f32,
    focus_gain: f32,
    level: AtomicU32,
    reduction: AtomicU32,
    speech: AtomicU32,
    enabled: AtomicBool,
    strength: AtomicI32,
    speech_focus: AtomicBool,
}

impl FrameProcessor {
    pub fn new(enabled: bool, strength: i32, speech_focus: bool) -> Result<Self, &'static str> {
        let denoiser = Denoiser::new()?;
        Ok(Self {
            denoiser,
            frame: [0.0; FRAME_SIZE],
            wet: [0.0; FRAME_SIZE],
            dry_delay: [0.0; FRAME_SIZE],
            output: [0.0; FRAME_SIZE],
            filled: 0,
            mix: 0.8,
            focus_gain: 1.0,
            level: AtomicU32::new(0.0f32.to_bits()),
            reduction: AtomicU32::new(0.0f32.to_bits()),
            speech: AtomicU32::new(0.0f32.to_bits()),
            enabled: AtomicBool::new(enabled),
            strength: AtomicI32::new(strength.clamp(0, 100)),
            speech_focus: AtomicBool::new(speech_focus),
        })
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, value: bool) {
        self.enabled.store(value, Ordering::Relaxed);
    }

    pub fn strength(&self) -> i32 {
        self.strength.load(Ordering::Relaxed)
    }

    pub fn set_strength(&self, value: i32) {
        self.strength.store(value.clamp(0, 100), Ordering::Relaxed);
    }

    pub fn speech_focus(&self) -> bool {
        self.speech_focus.load(Ordering::Relaxed)
    }

    pub fn set_speech_focus(&self, value: bool) {
        self.speech_focus.store(value, Ordering::Relaxed);
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn reduction_db(&self) -> f32 {
        f32::from_bits(self.reduction.load(Ordering::Relaxed))
    }

    pub fn speech_probability(&self) -> f32 {
        f32::from_bits(self.speech.load(Ordering::Relaxed))
    }

    /// Accumulates arbitrary sample chunks into exact 480-sample frames and invokes `on_frame`
    /// synchronously with zero per-frame allocation.
    pub fn push<F: FnMut(&[f32; FRAME_SIZE])>(&mut self, samples: &[f32], mut on_frame: F) {
        for &raw in samples {
            self.frame[self.filled] = if raw.is_finite() {
                raw.clamp(-1.0, 1.0) * 32768.0
            } else {
                0.0
            };
            self.filled += 1;
            if self.filled != FRAME_SIZE {
                continue;
            }
            self.process_frame();
            on_frame(&self.output);
            self.filled = 0;
        }
    }

    fn process_frame(&mut self) {
        let vad = self.denoiser.process_frame(&self.frame, &mut self.wet);
        let target_mix = if self.enabled() {
            self.strength() as f32 / 100.0
        } else {
            0.0
        };
        let target_gain = if self.speech_focus() && target_mix > 0.0 {
            0.12 + 0.88 * ((vad - 0.10) / 0.55).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let mut input_power = 0.0f64;
        let mut output_power = 0.0f64;

        for i in 0..FRAME_SIZE {
            self.mix += (target_mix - self.mix) * 0.004;
            let coeff = if target_gain > self.focus_gain {
                0.01
            } else {
                0.0005
            };
            self.focus_gain += (target_gain - self.focus_gain) * coeff;

            let dry = self.dry_delay[i];
            let clean = (dry + (self.wet[i] - dry) * self.mix) * self.focus_gain / 32768.0;
            let out = if clean.is_finite() {
                clean.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.output[i] = out;
            input_power += (dry as f64) * (dry as f64) / (32768.0 * 32768.0);
            output_power += (out as f64) * (out as f64);
            self.dry_delay[i] = self.frame[i];
        }

        let rms = (input_power / FRAME_SIZE as f64).sqrt() as f32;
        let red = if input_power > 1e-8 {
            (10.0 * ((input_power + 1e-12) / (output_power + 1e-12)).log10() as f32)
                .clamp(0.0, 60.0)
        } else {
            0.0
        };

        self.level.store(rms.to_bits(), Ordering::Relaxed);
        self.reduction.store(red.to_bits(), Ordering::Relaxed);
        self.speech.store(vad.to_bits(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_processor_handles_non_finite_and_reduces_noise() {
        let mut proc = FrameProcessor::new(true, 100, false).expect("init processor");
        let mut state: u32 = 0xCAFE_BABE;
        let mut emitted = 0usize;
        let mut chunk = [0.0f32; 160];

        let mut in_power = 0.0f64;
        let mut out_power = 0.0f64;
        // 1500 chunks of 160 samples = 500 frames (5 seconds @ 48 kHz), measuring after 100-frame warmup.
        for i in 0..1500 {
            for s in &mut chunk {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                *s = (((state >> 8) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0) * 0.04;
            }
            if i == 0 {
                chunk[0] = f32::NAN;
                chunk[1] = f32::INFINITY;
            }
            if emitted >= 100 {
                in_power += chunk.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
            }
            proc.push(&chunk, |frame| {
                emitted += 1;
                assert!(frame.iter().all(|s| s.is_finite() && *s >= -1.0 && *s <= 1.0));
                if emitted >= 100 {
                    out_power += frame.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>();
                }
            });
        }
        assert_eq!(emitted, 500);
        let reduction_db = 10.0 * (in_power / out_power.max(1e-20)).log10();
        assert!(
            reduction_db > 6.0,
            "expected >6 dB broadband noise reduction, got {reduction_db:.2} dB"
        );
    }

    #[test]
    fn bypass_preserves_one_frame_delayed_input() {
        let mut proc = FrameProcessor::new(false, 80, false).expect("init processor");
        let mut samples = [0.0f32; FRAME_SIZE];
        let mut previous = [0.0f32; FRAME_SIZE];
        let mut max_err = 0.0f32;

        for frame_idx in 0..80 {
            for (i, s) in samples.iter_mut().enumerate() {
                *s = 0.2 * ((frame_idx * FRAME_SIZE + i) as f32 * 0.13).sin();
            }
            proc.push(&samples, |out| {
                if frame_idx >= 20 {
                    for i in 0..FRAME_SIZE {
                        max_err = max_err.max((out[i] - previous[i]).abs());
                    }
                }
            });
            previous.copy_from_slice(&samples);
        }
        assert!(
            max_err < 1e-5,
            "bypass must preserve 1-frame delayed input; max_err={max_err}"
        );
    }
}
