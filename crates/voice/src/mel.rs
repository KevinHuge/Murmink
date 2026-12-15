//! 128-bin Whisper / Qwen3-ASR log-Mel spectrogram extractor (16 kHz mono).
//!
//! Matches HuggingFace `WhisperFeatureExtractor(feature_size=128, n_fft=400, hop_length=160)`
//! with Slaney-normalized triangular Mel filters and periodic Hann window.

use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::{f32::consts::PI, sync::Arc};

pub const SAMPLE_RATE: usize = 16_000;
pub const N_FFT: usize = 400;
pub const HOP_LENGTH: usize = 160;
pub const N_FREQ_BINS: usize = N_FFT / 2 + 1; // 201

pub struct MelExtractor {
    n_mels: usize,
    window: Vec<f32>,
    filters: Vec<f32>, // [n_mels, N_FREQ_BINS] row-major
    fft: Arc<dyn Fft<f32>>,
}

impl MelExtractor {
    pub fn new(n_mels: usize) -> Self {
        // Periodic Hann window: 0.5 * (1 - cos(2*pi*n / N))
        let window: Vec<f32> = (0..N_FFT)
            .map(|n| 0.5 * (1.0 - (2.0 * PI * n as f32 / N_FFT as f32).cos()))
            .collect();
        let filters = slaney_mel_filters(SAMPLE_RATE as f64, N_FFT, n_mels);
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(N_FFT);
        Self {
            n_mels,
            window,
            filters,
            fft,
        }
    }

    pub fn n_mels(&self) -> usize {
        self.n_mels
    }

    /// Returns `(n_frames, data)` where `data` has shape `[n_mels, n_frames]` row-major.
    pub fn extract(&self, pcm: &[f32]) -> (usize, Vec<f32>) {
        if pcm.is_empty() {
            return (0, Vec::new());
        }
        // Center reflection padding by N_FFT / 2 on both sides (matches PyTorch/HF STFT center=True),
        // then drop the final frame (Whisper / Qwen3 convention: magnitudes[:, :-1]).
        let pad = N_FFT / 2;
        let mut padded = Vec::with_capacity(pcm.len() + 2 * pad);
        for i in (1..=pad).rev() {
            let idx = i.min(pcm.len().saturating_sub(1));
            padded.push(pcm[idx]);
        }
        padded.extend_from_slice(pcm);
        for i in 1..=pad {
            let idx = pcm.len().saturating_sub(1 + i);
            padded.push(pcm[idx]);
        }

        let total_frames = if padded.len() >= N_FFT {
            (padded.len() - N_FFT) / HOP_LENGTH + 1
        } else {
            0
        };
        let n_frames = total_frames.saturating_sub(1);
        if n_frames == 0 {
            return (0, Vec::new());
        }

        let mut buf = vec![Complex::new(0.0f32, 0.0f32); N_FFT];
        let mut power = vec![0.0f32; N_FREQ_BINS];
        // Store in [n_mels, n_frames] layout directly.
        let mut mel = vec![0.0f32; self.n_mels * n_frames];
        let mut max_log = f32::NEG_INFINITY;

        for t in 0..n_frames {
            let start = t * HOP_LENGTH;
            for i in 0..N_FFT {
                buf[i] = Complex::new(padded[start + i] * self.window[i], 0.0);
            }
            self.fft.process(&mut buf);
            for (k, p) in power.iter_mut().enumerate() {
                let c = buf[k];
                *p = c.re * c.re + c.im * c.im;
            }
            for m in 0..self.n_mels {
                let row = &self.filters[m * N_FREQ_BINS..(m + 1) * N_FREQ_BINS];
                let mut sum = 0.0f32;
                for k in 0..N_FREQ_BINS {
                    sum += row[k] * power[k];
                }
                let log_val = sum.max(1e-10).log10();
                if log_val > max_log {
                    max_log = log_val;
                }
                mel[m * n_frames + t] = log_val;
            }
        }

        let floor = max_log - 8.0;
        for v in &mut mel {
            *v = (v.max(floor) + 4.0) * 0.25;
        }
        (n_frames, mel)
    }
}

fn hz_to_mel_slaney(hz: f64) -> f64 {
    let f_min = 0.0;
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = (min_log_hz - f_min) / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if hz >= min_log_hz {
        min_log_mel + (hz / min_log_hz).ln() / logstep
    } else {
        (hz - f_min) / f_sp
    }
}

fn mel_to_hz_slaney(mel: f64) -> f64 {
    let f_min = 0.0;
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = (min_log_hz - f_min) / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if mel >= min_log_mel {
        min_log_hz * (logstep * (mel - min_log_mel)).exp()
    } else {
        f_min + f_sp * mel
    }
}

fn slaney_mel_filters(sr: f64, n_fft: usize, n_mels: usize) -> Vec<f32> {
    let n_freqs = n_fft / 2 + 1;
    let fft_freqs: Vec<f64> = (0..n_freqs)
        .map(|k| (sr * 0.5) * k as f64 / (n_freqs - 1) as f64)
        .collect();
    let mel_min = hz_to_mel_slaney(0.0);
    let mel_max = hz_to_mel_slaney(sr * 0.5);
    let filter_freqs: Vec<f64> = (0..(n_mels + 2))
        .map(|i| {
            let mel = mel_min + (mel_max - mel_min) * i as f64 / (n_mels + 1) as f64;
            mel_to_hz_slaney(mel)
        })
        .collect();

    let mut weights = vec![0.0f32; n_mels * n_freqs];
    for m in 0..n_mels {
        let f_left = filter_freqs[m];
        let f_center = filter_freqs[m + 1];
        let f_right = filter_freqs[m + 2];
        let enorm = 2.0 / (f_right - f_left);
        for (k, &f) in fft_freqs.iter().enumerate() {
            let lower = (f - f_left) / (f_center - f_left);
            let upper = (f_right - f) / (f_right - f_center);
            let w = lower.min(upper).max(0.0) * enorm;
            weights[m * n_freqs + k] = w as f32;
        }
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mel_extractor_produces_expected_shape_and_range() {
        let ex = MelExtractor::new(128);
        // 1 second of 440 Hz sine wave
        let pcm: Vec<f32> = (0..SAMPLE_RATE)
            .map(|i| (2.0 * PI * 440.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.5)
            .collect();
        let (frames, data) = ex.extract(&pcm);
        assert_eq!(frames, 100);
        assert_eq!(data.len(), 128 * 100);
        assert!(data.iter().all(|v| v.is_finite()));
        let max = data.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let min = data.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(max - min <= 2.01, "dynamic range should be <= 8/4 = 2.0");
    }
}
