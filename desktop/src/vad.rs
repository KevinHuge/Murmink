//! Real-time streaming Voice Activity Detection (VAD) powered by `earshot` (pure Rust).
//!
//! Operates on 16 ms frames (256 samples @ 16 kHz mono i16) during live capture so
//! completed utterances are dispatched to ASR while the user is still speaking, and
//! leading/trailing silence is never sent to inference.

use earshot::{Detector, FRAME_SIZE};
use std::collections::VecDeque;

const SPEECH_START_PROB: f32 = 0.50;
const SPEECH_CONT_PROB: f32 = 0.35;
const PRE_ROLL_FRAMES: usize = 18; // ~288 ms
const SILENCE_COMMIT_FRAMES: usize = 38; // ~608 ms pause commits a segment
const MIN_SPEECH_FRAMES: usize = 14; // ~224 ms minimum voiced duration
const MAX_SEGMENT_FRAMES: usize = 1250; // 20 s cap for continuous speech
const SPLIT_SEARCH_FRAMES: usize = 188; // search last ~3 s for quietest split point
const MAX_FALLBACK_SAMPLES: usize = 16_000 * 60; // keep fallback up to 60 s if VAD never triggers

pub struct Segmenter {
    detector: Box<Detector>,
    pending: Vec<i16>,
    pre_roll: VecDeque<[i16; FRAME_SIZE]>,
    in_speech: bool,
    voiced_frames: usize,
    silence_frames: usize,
    current: Vec<[i16; FRAME_SIZE]>,
    probs: Vec<f32>,
    emitted_any: bool,
    fallback: Vec<i16>,
}

impl Default for Segmenter {
    fn default() -> Self {
        Self::new()
    }
}

impl Segmenter {
    pub fn new() -> Self {
        Self {
            detector: Detector::default_boxed(),
            pending: Vec::with_capacity(FRAME_SIZE * 2),
            pre_roll: VecDeque::with_capacity(PRE_ROLL_FRAMES + 1),
            in_speech: false,
            voiced_frames: 0,
            silence_frames: 0,
            current: Vec::new(),
            probs: Vec::new(),
            emitted_any: false,
            fallback: Vec::new(),
        }
    }

    /// Push newly resampled 16 kHz mono `i16` samples. Returns zero or more
    /// completed speech segments ready for immediate ASR inference.
    pub fn push_samples(&mut self, samples: &[i16]) -> Vec<Vec<i16>> {
        if !self.emitted_any && self.fallback.len() < MAX_FALLBACK_SAMPLES {
            let take = (MAX_FALLBACK_SAMPLES - self.fallback.len()).min(samples.len());
            self.fallback.extend_from_slice(&samples[..take]);
        }
        self.pending.extend_from_slice(samples);
        let mut out = Vec::new();
        while self.pending.len() >= FRAME_SIZE {
            let mut frame = [0i16; FRAME_SIZE];
            frame.copy_from_slice(&self.pending[..FRAME_SIZE]);
            self.pending.drain(..FRAME_SIZE);
            let prob = self.detector.predict(frame.as_slice()).as_f32();
            if let Some(seg) = self.push_frame(frame, prob) {
                out.push(seg);
            }
        }
        out
    }

    fn push_frame(&mut self, frame: [i16; FRAME_SIZE], prob: f32) -> Option<Vec<i16>> {
        if !self.in_speech {
            if prob >= SPEECH_START_PROB {
                self.in_speech = true;
                self.voiced_frames = 1;
                self.silence_frames = 0;
                self.current.clear();
                self.probs.clear();
                for pre in self.pre_roll.drain(..) {
                    self.current.push(pre);
                    self.probs.push(0.0);
                }
                self.current.push(frame);
                self.probs.push(prob);
            } else {
                if self.pre_roll.len() >= PRE_ROLL_FRAMES {
                    self.pre_roll.pop_front();
                }
                self.pre_roll.push_back(frame);
            }
            return None;
        }

        self.current.push(frame);
        self.probs.push(prob);
        if prob >= SPEECH_CONT_PROB {
            self.voiced_frames += 1;
            self.silence_frames = 0;
        } else {
            self.silence_frames += 1;
        }

        if self.silence_frames >= SILENCE_COMMIT_FRAMES {
            // Keep ~160 ms (10 frames) of trailing silence for natural prosody, trim the rest.
            let trim = self.silence_frames.saturating_sub(10);
            let keep = self.current.len().saturating_sub(trim);
            let seg = if self.voiced_frames >= MIN_SPEECH_FRAMES {
                self.emitted_any = true;
                self.fallback.clear();
                Some(flatten_frames(&self.current[..keep]))
            } else {
                None
            };
            self.reset_active();
            return seg;
        }

        if self.current.len() >= MAX_SEGMENT_FRAMES {
            // Split cleanly at the lowest speech-probability frame in the tail search window.
            let search_start = self.current.len().saturating_sub(SPLIT_SEARCH_FRAMES);
            let mut best_idx = self.current.len();
            let mut best_score = f32::INFINITY;
            for idx in search_start..self.current.len() {
                let energy = frame_rms(&self.current[idx]);
                let score = self.probs[idx] + energy * 0.25;
                if score < best_score {
                    best_score = score;
                    best_idx = idx + 1;
                }
            }
            let seg = flatten_frames(&self.current[..best_idx]);
            let tail_frames: Vec<[i16; FRAME_SIZE]> = self.current.drain(best_idx..).collect();
            let tail_probs: Vec<f32> = self.probs.drain(best_idx..).collect();
            self.current = tail_frames;
            self.probs = tail_probs;
            self.voiced_frames = self
                .probs
                .iter()
                .filter(|&&p| p >= SPEECH_CONT_PROB)
                .count();
            self.silence_frames = 0;
            self.emitted_any = true;
            self.fallback.clear();
            return Some(seg);
        }

        None
    }

    fn reset_active(&mut self) {
        self.in_speech = false;
        self.voiced_frames = 0;
        self.silence_frames = 0;
        self.current.clear();
        self.probs.clear();
        self.pre_roll.clear();
    }

    /// Flush any remaining speech when recording stops.
    pub fn finish(&mut self) -> Option<Vec<i16>> {
        if !self.pending.is_empty() {
            let mut frame = [0i16; FRAME_SIZE];
            let n = self.pending.len().min(FRAME_SIZE);
            frame[..n].copy_from_slice(&self.pending[..n]);
            self.pending.clear();
            let prob = self.detector.predict(frame.as_slice()).as_f32();
            if let Some(seg) = self.push_frame(frame, prob) {
                return Some(seg);
            }
        }
        if self.in_speech && self.voiced_frames >= 6 {
            let trim = self.silence_frames.saturating_sub(10);
            let keep = self.current.len().saturating_sub(trim);
            let seg = flatten_frames(&self.current[..keep]);
            self.reset_active();
            if !seg.is_empty() {
                self.emitted_any = true;
                self.fallback.clear();
                return Some(seg);
            }
        }
        self.reset_active();
        None
    }

    /// Returns energy-trimmed fallback audio ONLY if VAD never triggered across
    /// the entire recording (e.g., very quiet whispering or unusual microphone).
    pub fn take_fallback(&mut self) -> Option<Vec<i16>> {
        if self.emitted_any || self.fallback.is_empty() {
            return None;
        }
        let trimmed = trim_silence_energy(&self.fallback);
        self.fallback.clear();
        if trimmed.len() >= 1_600 {
            Some(trimmed)
        } else {
            None
        }
    }
}

/// Segments an offline 16 kHz PCM buffer (e.g. an imported WAV file) using VAD,
/// falling back to the energy-trimmed buffer if VAD detects no voiced regions.
pub fn segment_offline(pcm: &[i16]) -> Vec<Vec<i16>> {
    let mut seg = Segmenter::new();
    let mut parts = seg.push_samples(pcm);
    if let Some(tail) = seg.finish() {
        parts.push(tail);
    }
    if parts.is_empty() {
        let trimmed = trim_silence_energy(pcm);
        if !trimmed.is_empty() {
            parts.push(trimmed);
        }
    }
    parts
}

fn flatten_frames(frames: &[[i16; FRAME_SIZE]]) -> Vec<i16> {
    let mut out = Vec::with_capacity(frames.len() * FRAME_SIZE);
    for f in frames {
        out.extend_from_slice(f);
    }
    out
}

fn frame_rms(frame: &[i16; FRAME_SIZE]) -> f32 {
    let sum: f64 = frame
        .iter()
        .map(|&s| {
            let v = s as f64 / 32768.0;
            v * v
        })
        .sum();
    (sum / FRAME_SIZE as f64).sqrt() as f32
}

fn trim_silence_energy(pcm: &[i16]) -> Vec<i16> {
    if pcm.is_empty() {
        return Vec::new();
    }
    let window = 320; // 20 ms
    let threshold = 180i32; // ~0.0055 amplitude
    let mut first = None;
    let mut last = 0usize;
    for (i, chunk) in pcm.chunks(window).enumerate() {
        let peak = chunk
            .iter()
            .map(|s| s.unsigned_abs() as i32)
            .max()
            .unwrap_or(0);
        if peak >= threshold {
            if first.is_none() {
                first = Some(i * window);
            }
            last = ((i + 1) * window).min(pcm.len());
        }
    }
    let Some(start) = first else {
        return pcm.to_vec();
    };
    let pad = 3_200; // 200 ms margin
    let lo = start.saturating_sub(pad);
    let hi = (last + pad).min(pcm.len());
    pcm[lo..hi].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_silence_emits_no_segments() {
        let mut seg = Segmenter::new();
        let silence = vec![0i16; 16_000 * 2];
        assert!(seg.push_samples(&silence).is_empty());
        assert!(seg.finish().is_none());
    }

    #[test]
    fn state_machine_commits_after_silence_hangover_and_preserves_preroll() {
        let mut seg = Segmenter::new();
        let quiet = [10i16; FRAME_SIZE];
        let loud = [4000i16; FRAME_SIZE];
        // 10 frames of pre-roll
        for _ in 0..10 {
            assert!(seg.push_frame(quiet, 0.05).is_none());
        }
        // 20 frames of speech
        for _ in 0..20 {
            assert!(seg.push_frame(loud, 0.90).is_none());
        }
        // Hangover silence triggers commit on frame 38
        let mut committed = None;
        for _ in 0..SILENCE_COMMIT_FRAMES {
            if let Some(s) = seg.push_frame(quiet, 0.05) {
                committed = Some(s);
                break;
            }
        }
        let s = committed.expect("should commit utterance after silence hangover");
        // Should contain 10 pre-roll + 20 speech + 10 trailing silence frames = 40 frames
        assert_eq!(s.len(), 40 * FRAME_SIZE);
    }

    #[test]
    fn finish_flushes_in_progress_speech() {
        let mut seg = Segmenter::new();
        let loud = [3000i16; FRAME_SIZE];
        for _ in 0..12 {
            assert!(seg.push_frame(loud, 0.85).is_none());
        }
        let tail = seg.finish().expect("finish should flush active speech");
        assert_eq!(tail.len(), 12 * FRAME_SIZE);
    }
}
