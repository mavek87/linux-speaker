//! Pure, deterministic RMS-based VAD (Voice Activity Detection) module.
//!
//! Zero I/O, zero threads, zero external dependencies: operates exclusively on `&[i16]`.
//! See docs/design/auto-flush.md section 5.

use std::collections::VecDeque;

use crate::config::VadConfig;

/// Ratio between closing threshold (`stop_th`) and `min_speech_rms` (fallback hysteresis).
const STOP_THRESHOLD_FALLBACK_RATIO: f32 = 0.6;

/// Internal state of the VAD state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadState {
    Silence,
    Speaking,
    TrailingSilence,
}

/// Lightweight VAD state snapshot for diagnostics (`vad_debug`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadDebugInfo {
    pub rms: f32,
    pub noise_floor: f32,
    pub start_threshold: f32,
    pub stop_threshold: f32,
    pub state: VadState,
}

/// Computes the normalized RMS energy in `[0.0, 1.0]` of an `i16` PCM slice.
/// Returns `0.0` if the slice is empty.
pub fn compute_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    // Integer sum of squares (max: 32768^2 * n fits in u64 for any realistic frame).
    let sum_sq: u64 = samples
        .iter()
        .map(|&s| (s as i32 * s as i32) as u64)
        .sum();
    let mean_sq = sum_sq as f64 / samples.len() as f64;
    (mean_sq.sqrt() / 32768.0) as f32
}

/// Converts a duration in milliseconds to a number of frames (rounded up).
fn ms_to_frames(ms: u32, frame_ms: u32) -> usize {
    if frame_ms == 0 {
        return 0;
    }
    (ms as u64).div_ceil(frame_ms as u64) as usize
}

/// Flattens a slice of `(frame, rms)` pairs into a single contiguous PCM buffer.
fn flatten_frames(frames: &[(Vec<i16>, f32)]) -> Vec<i16> {
    let total: usize = frames.iter().map(|(f, _)| f.len()).sum();
    let mut out = Vec::with_capacity(total);
    for (frame, _) in frames {
        out.extend_from_slice(frame);
    }
    out
}

/// Speech segmenter with adaptive background noise estimation (EMA),
/// dual-threshold hysteresis, pre-roll, post-roll and smart cut on `max_segment_ms`.
pub struct VadSegmenter {
    config: VadConfig,
    frame_samples: usize,
    silence_flush_frames: usize,
    min_speech_frames: usize,
    max_segment_frames: usize,
    smart_cut_window_frames: usize,
    pre_roll_frames: usize,
    post_roll_frames: usize,

    state: VadState,
    noise_floor: Option<f32>,
    last_rms: f32,
    last_start_threshold: f32,
    last_stop_threshold: f32,

    pre_roll: VecDeque<(Vec<i16>, f32)>,
    segment: Vec<(Vec<i16>, f32)>,
    speech_frames: usize,
    trailing_silence_frames: usize,
}

impl VadSegmenter {
    /// Creates a new `VadSegmenter` from the configuration and sample rate.
    pub fn new(config: VadConfig, sample_rate: u32) -> Self {
        let frame_samples = ((sample_rate as u64) * (config.frame_ms as u64) / 1000) as usize;
        let silence_flush_frames = ms_to_frames(config.silence_flush_ms, config.frame_ms);
        let min_speech_frames = ms_to_frames(config.min_speech_ms, config.frame_ms);
        let max_segment_frames = ms_to_frames(config.max_segment_ms, config.frame_ms);
        let smart_cut_window_frames = ms_to_frames(config.smart_cut_window_ms, config.frame_ms);
        let pre_roll_frames = ms_to_frames(config.pre_roll_ms, config.frame_ms);
        let post_roll_frames = ms_to_frames(config.post_roll_ms, config.frame_ms);
        let initial_start = config.min_speech_rms;
        let initial_stop = config.min_speech_rms * STOP_THRESHOLD_FALLBACK_RATIO;

        Self {
            config,
            frame_samples,
            silence_flush_frames,
            min_speech_frames,
            max_segment_frames,
            smart_cut_window_frames,
            pre_roll_frames,
            post_roll_frames,
            state: VadState::Silence,
            noise_floor: None,
            last_rms: 0.0,
            last_start_threshold: initial_start,
            last_stop_threshold: initial_stop,
            pre_roll: VecDeque::with_capacity(pre_roll_frames),
            segment: Vec::new(),
            speech_frames: 0,
            trailing_silence_frames: 0,
        }
    }

    /// Number of samples expected per frame (`sample_rate * frame_ms / 1000`).
    pub fn frame_samples(&self) -> usize {
        self.frame_samples
    }

    /// Feeds a PCM frame.
    /// Returns `Some(Vec<i16>)` when a segment is ready for transcription.
    pub fn push_frame(&mut self, frame: &[i16]) -> Option<Vec<i16>> {
        if frame.is_empty() {
            return None;
        }
        let rms = compute_rms(frame);
        self.last_rms = rms;

        if self.state == VadState::Silence {
            self.update_noise_floor(rms);
        }

        let (start_th, stop_th) = self.compute_thresholds();
        self.last_start_threshold = start_th;
        self.last_stop_threshold = stop_th;

        match self.state {
            VadState::Silence => {
                if rms >= start_th {
                    self.start_segment_from_preroll(frame, rms);
                    if self.should_force_cut() {
                        return Some(self.perform_smart_cut(stop_th));
                    }
                } else {
                    self.push_preroll(frame, rms);
                }
                None
            }
            VadState::Speaking => {
                self.push_segment_frame(frame, rms);
                if rms < stop_th {
                    self.state = VadState::TrailingSilence;
                    self.trailing_silence_frames = 1;
                } else {
                    self.speech_frames += 1;
                }
                if self.should_force_cut() {
                    return Some(self.perform_smart_cut(stop_th));
                }
                None
            }
            VadState::TrailingSilence => {
                self.push_segment_frame(frame, rms);
                if rms >= stop_th {
                    self.state = VadState::Speaking;
                    self.trailing_silence_frames = 0;
                    self.speech_frames += 1;
                    if self.should_force_cut() {
                        return Some(self.perform_smart_cut(stop_th));
                    }
                    return None;
                }

                self.trailing_silence_frames += 1;
                if self.trailing_silence_frames >= self.silence_flush_frames {
                    if self.speech_frames >= self.min_speech_frames {
                        return Some(self.take_segment_with_post_roll());
                    }
                    self.reset_segment();
                    return None;
                }

                if self.should_force_cut() {
                    return Some(self.perform_smart_cut(stop_th));
                }
                None
            }
        }
    }

    /// Closes the current session and returns any valid residual segment
    /// (truncating any silence tail beyond `post_roll_frames`).
    pub fn finish(&mut self) -> Option<Vec<i16>> {
        if self.state != VadState::Silence && self.speech_frames >= self.min_speech_frames {
            Some(self.take_segment_with_post_roll())
        } else {
            self.reset_segment();
            None
        }
    }

    /// Returns a lightweight snapshot of the current state and thresholds.
    pub fn debug_snapshot(&self) -> VadDebugInfo {
        VadDebugInfo {
            rms: self.last_rms,
            noise_floor: self.noise_floor.unwrap_or(0.0),
            start_threshold: self.last_start_threshold,
            stop_threshold: self.last_stop_threshold,
            state: self.state,
        }
    }

    fn update_noise_floor(&mut self, rms: f32) {
        let updated = match self.noise_floor {
            None => rms.min(self.config.min_speech_rms),
            Some(prev) => {
                let alpha = self.config.noise_floor_alpha;
                (1.0 - alpha) * prev + alpha * rms
            }
        };
        self.noise_floor = Some(updated);
    }

    fn compute_thresholds(&self) -> (f32, f32) {
        let min_rms = self.config.min_speech_rms;
        if self.config.adaptive_vad {
            let nf = self.noise_floor.unwrap_or(0.0);
            let start_th = (nf * self.config.start_snr_ratio).max(min_rms);
            let stop_th =
                (nf * self.config.stop_snr_ratio).max(min_rms * STOP_THRESHOLD_FALLBACK_RATIO);
            (start_th, stop_th)
        } else {
            (min_rms, min_rms * STOP_THRESHOLD_FALLBACK_RATIO)
        }
    }

    fn push_preroll(&mut self, frame: &[i16], rms: f32) {
        if self.pre_roll_frames == 0 {
            return;
        }
        if self.pre_roll.len() >= self.pre_roll_frames {
            self.pre_roll.pop_front();
        }
        self.pre_roll.push_back((frame.to_vec(), rms));
    }

    fn start_segment_from_preroll(&mut self, frame: &[i16], rms: f32) {
        self.segment.clear();
        self.segment.extend(self.pre_roll.drain(..));
        self.segment.push((frame.to_vec(), rms));
        self.speech_frames = 1;
        self.trailing_silence_frames = 0;
        self.state = VadState::Speaking;
    }

    fn push_segment_frame(&mut self, frame: &[i16], rms: f32) {
        self.segment.push((frame.to_vec(), rms));
    }

    fn should_force_cut(&self) -> bool {
        self.max_segment_frames > 0 && self.segment.len() >= self.max_segment_frames
    }

    fn perform_smart_cut(&mut self, stop_th: f32) -> Vec<i16> {
        let len = self.segment.len();
        let window_start = len.saturating_sub(self.smart_cut_window_frames.max(1));

        let mut cut_idx = window_start;
        let mut min_rms = f32::INFINITY;
        for (i, (_, r)) in self.segment.iter().enumerate().skip(window_start) {
            if *r < min_rms {
                min_rms = *r;
                cut_idx = i;
            }
        }

        if cut_idx + 1 >= self.min_speech_frames && cut_idx + 1 < len {
            let emitted = flatten_frames(&self.segment[..=cut_idx]);
            self.segment.drain(..=cut_idx);
            self.recompute_state_from_remainder(stop_th);
            emitted
        } else {
            let emitted = flatten_frames(&self.segment);
            self.reset_segment();
            emitted
        }
    }

    fn recompute_state_from_remainder(&mut self, stop_th: f32) {
        if self.segment.is_empty() {
            self.reset_segment();
            return;
        }
        self.speech_frames = self.segment.iter().filter(|(_, r)| *r >= stop_th).count();
        self.trailing_silence_frames = self
            .segment
            .iter()
            .rev()
            .take_while(|(_, r)| *r < stop_th)
            .count();
        self.state = if self.trailing_silence_frames == 0 {
            VadState::Speaking
        } else {
            VadState::TrailingSilence
        };
    }

    fn take_segment_with_post_roll(&mut self) -> Vec<i16> {
        let excess_silence = self
            .trailing_silence_frames
            .saturating_sub(self.post_roll_frames);
        let keep_len = self.segment.len().saturating_sub(excess_silence);
        let emitted = flatten_frames(&self.segment[..keep_len]);
        self.reset_segment();
        emitted
    }

    fn reset_segment(&mut self) {
        self.segment.clear();
        self.speech_frames = 0;
        self.trailing_silence_frames = 0;
        self.state = VadState::Silence;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: u32 = 16000;

    fn test_config() -> VadConfig {
        VadConfig::default()
    }

    /// Generates a constant (DC) frame of amplitude `amp`.
    fn const_frame(len: usize, amp: i16) -> Vec<i16> {
        vec![amp; len]
    }

    /// Generates a symmetric square wave of amplitude `amp` (exact RMS = `amp / 32768.0`).
    fn square_frame(len: usize, amp: i16) -> Vec<i16> {
        (0..len)
            .map(|i| if i % 2 == 0 { amp } else { -amp })
            .collect()
    }

    /// Converts a desired RMS into an `i16` amplitude for a square wave.
    fn rms_to_amp(target_rms: f32) -> i16 {
        (target_rms * 32768.0).round().clamp(0.0, 32767.0) as i16
    }

    fn push_n(seg: &mut VadSegmenter, frame: &[i16], count: usize) -> Vec<Vec<i16>> {
        let mut emitted = Vec::new();
        for _ in 0..count {
            if let Some(chunk) = seg.push_frame(frame) {
                emitted.push(chunk);
            }
        }
        emitted
    }

    #[test]
    fn compute_rms_slice_vuota_silenzio_e_ampiezza_nota() {
        assert_eq!(compute_rms(&[]), 0.0);
        assert_eq!(compute_rms(&vec![0i16; 320]), 0.0);

        // Square wave with amplitude 16384 -> RMS = 0.5 exactly.
        let half = square_frame(320, 16384);
        let rms_half = compute_rms(&half);
        assert!((rms_half - 0.5).abs() < 1e-5, "expected ~0.5, got {rms_half}");

        // Known constant amplitude ~0.1.
        let amp = rms_to_amp(0.1);
        let tenth = const_frame(320, amp);
        let rms_tenth = compute_rms(&tenth);
        assert!(
            (rms_tenth - 0.1).abs() < 1e-3,
            "expected ~0.1, got {rms_tenth}"
        );
    }

    #[test]
    fn frame_samples_calcolato_correttamente() {
        let seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        assert_eq!(seg.frame_samples(), 320);

        let mut cfg = test_config();
        cfg.frame_ms = 30;
        let seg30 = VadSegmenter::new(cfg, SAMPLE_RATE);
        assert_eq!(seg30.frame_samples(), 480);
    }

    #[test]
    fn solo_silenzio_nessun_segmento() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let silence = const_frame(seg.frame_samples(), 0);
        let emitted = push_n(&mut seg, &silence, 200);
        assert!(emitted.is_empty());
        assert!(seg.finish().is_none());
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);
    }

    #[test]
    fn rumore_breve_sotto_min_speech_scartato() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let silence = const_frame(n, 0);
        let voice = square_frame(n, rms_to_amp(0.1));

        // 500 ms silence, 200 ms speech (10 frames < 20 frames = 400 ms), 1200 ms silence.
        assert!(push_n(&mut seg, &silence, 25).is_empty());
        assert!(push_n(&mut seg, &voice, 10).is_empty());
        assert!(push_n(&mut seg, &silence, 60).is_empty());
        assert!(seg.finish().is_none());
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);
    }

    #[test]
    fn parlato_1s_piu_pausa_1s_include_preroll_e_tronca_postroll() {
        let cfg = test_config();
        let pre_roll_frames = ms_to_frames(cfg.pre_roll_ms, cfg.frame_ms);
        let post_roll_frames = ms_to_frames(cfg.post_roll_ms, cfg.frame_ms);
        let mut seg = VadSegmenter::new(cfg, SAMPLE_RATE);
        let n = seg.frame_samples();
        let silence = const_frame(n, 0);
        let voice = square_frame(n, rms_to_amp(0.1));

        // 1 s silence (fills the entire 300 ms = 15-frame pre-roll).
        assert!(push_n(&mut seg, &silence, 50).is_empty());
        // 1 s speech (50 frames).
        assert!(push_n(&mut seg, &voice, 50).is_empty());
        // 1 s silence (50 frames >= silence_flush 45 frames -> flush at the 45th).
        let emitted = push_n(&mut seg, &silence, 50);

        assert_eq!(emitted.len(), 1);
        let expected_frames = pre_roll_frames + 50 + post_roll_frames;
        assert_eq!(
            emitted[0].len(),
            expected_frames * n,
            "expected length: {expected_frames} frames"
        );
        // The initial pre-roll is silence, the middle part contains speech.
        assert_eq!(compute_rms(&emitted[0][..pre_roll_frames * n]), 0.0);
        assert!(
            compute_rms(&emitted[0][pre_roll_frames * n..(pre_roll_frames + 50) * n]) > 0.09
        );
        // The post-roll tail is silence.
        assert_eq!(
            compute_rms(&emitted[0][(pre_roll_frames + 50) * n..]),
            0.0
        );
    }

    #[test]
    fn micropausa_interna_300ms_non_spezza_il_segmento() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let silence = const_frame(n, 0);
        let voice = square_frame(n, rms_to_amp(0.1));

        assert!(push_n(&mut seg, &silence, 20).is_empty());
        assert!(push_n(&mut seg, &voice, 25).is_empty()); // 500 ms speech
        assert!(push_n(&mut seg, &silence, 15).is_empty()); // 300 ms pause (< 900 ms)
        assert!(push_n(&mut seg, &voice, 25).is_empty()); // 500 ms speech
        let emitted = push_n(&mut seg, &silence, 50); // 1000 ms pause -> only 1 segment

        assert_eq!(emitted.len(), 1);
        let pre_roll_frames = 15;
        let post_roll_frames = ms_to_frames(250, 20);
        assert_eq!(emitted[0].len(), (pre_roll_frames + 25 + 15 + 25 + post_roll_frames) * n);
    }

    #[test]
    fn rumore_di_fondo_costante_noise_floor_converge_e_non_scatta() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let noise = square_frame(n, rms_to_amp(0.015));
        let loud_voice = square_frame(n, rms_to_amp(0.1));

        // 200 frames (4 s) of constant noise RMS 0.015: must never trigger.
        let emitted = push_n(&mut seg, &noise, 200);
        assert!(emitted.is_empty());
        let snap = seg.debug_snapshot();
        assert_eq!(snap.state, VadState::Silence);
        assert!(
            (snap.noise_floor - 0.015).abs() < 0.002,
            "expected noise_floor ~0.015, got {}",
            snap.noise_floor
        );
        assert!(
            snap.start_threshold > 0.032,
            "start_threshold must scale above 0.015 * 2.5, got {}",
            snap.start_threshold
        );

        // A weak sound below the adaptive start_threshold (e.g. 0.025) must not trigger.
        let soft = square_frame(n, rms_to_amp(0.025));
        assert!(push_n(&mut seg, &soft, 5).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);

        // Real speech (0.1) however triggers immediately.
        assert!(push_n(&mut seg, &loud_voice, 30).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
    }

    #[test]
    fn trailing_silence_resta_speaking_sopra_stop_threshold() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let silence = const_frame(n, 0);
        let voice = square_frame(n, rms_to_amp(0.05));
        // Value between stop_th (0.0072) and start_th (0.012): low hysteresis, not silence.
        let soft = square_frame(n, rms_to_amp(0.009));

        assert!(push_n(&mut seg, &silence, 20).is_empty());
        assert!(push_n(&mut seg, &voice, 25).is_empty());
        // A brief dip below stop_th enters TrailingSilence.
        assert!(push_n(&mut seg, &silence, 1).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::TrailingSilence);
        // 1 s of weak speech (50 frames > silence_flush 45) between stop_th and start_th
        // must return to Speaking, not close the segment.
        assert!(push_n(&mut seg, &soft, 50).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
        assert!(push_n(&mut seg, &voice, 25).is_empty());
        let emitted = push_n(&mut seg, &silence, 60);
        assert_eq!(emitted.len(), 1);
    }

    #[test]
    fn adaptive_vad_false_usa_soglia_fissa() {
        let mut cfg = test_config();
        cfg.adaptive_vad = false;
        cfg.min_speech_rms = 0.02;
        let mut seg = VadSegmenter::new(cfg, SAMPLE_RATE);
        let n = seg.frame_samples();

        let below = square_frame(n, rms_to_amp(0.018));
        assert!(push_n(&mut seg, &below, 30).is_empty());
        let snap = seg.debug_snapshot();
        assert_eq!(snap.state, VadState::Silence);
        assert!((snap.start_threshold - 0.02).abs() < 1e-6);
        assert!((snap.stop_threshold - 0.012).abs() < 1e-6);

        // As soon as it exceeds the fixed 0.02 threshold, it enters Speaking.
        let above = square_frame(n, rms_to_amp(0.022));
        assert!(push_n(&mut seg, &above, 25).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
        // Stays in Speaking even if it drops between stop_th (0.012) and start_th (0.02) due to hysteresis.
        let mid = square_frame(n, rms_to_amp(0.015));
        assert!(push_n(&mut seg, &mid, 5).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
    }

    #[test]
    fn taglio_smart_su_max_segment_ms_taglia_sulla_valle_di_energia() {
        let mut cfg = test_config();
        cfg.max_segment_ms = 6000; // 300 frame
        cfg.smart_cut_window_ms = 2000; // last 100 frames (indices 200..300)
        cfg.pre_roll_ms = 0;
        let mut seg = VadSegmenter::new(cfg, SAMPLE_RATE);
        let n = seg.frame_samples();
        let voice = square_frame(n, rms_to_amp(0.15));
        let valley = square_frame(n, rms_to_amp(0.005));

        // 250 frames of continuous speech (0..250).
        assert!(push_n(&mut seg, &voice, 250).is_empty());
        // 1 frame of clear valley at index 250.
        assert!(push_n(&mut seg, &valley, 1).is_empty());
        // Another 48 speech frames (indices 251..299): 299 frames total, no cut.
        assert!(push_n(&mut seg, &voice, 48).is_empty());
        // The 300th frame (index 299) triggers the smart cut exactly at index 250.
        let emitted = seg.push_frame(&voice);
        let segment = emitted.expect("must emit the segment when max_segment_ms is reached");

        assert_eq!(segment.len(), 251 * n, "must cut exactly at the valley (0..=250)");
        // The last emitted frame must be the valley.
        assert!(compute_rms(&segment[250 * n..]) < 0.01);

        // The remainder (49 speech frames = 980 ms >= 400 ms) is kept and returned by finish().
        let remainder = seg.finish().expect("the remainder after the smart cut must be emitted");
        assert_eq!(remainder.len(), 49 * n);
    }

    #[test]
    fn finish_gestisce_parlato_attivo_silenzio_e_parlato_breve() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let voice = square_frame(n, rms_to_amp(0.1));
        let silence = const_frame(n, 0);

        // Silence -> None.
        assert!(push_n(&mut seg, &silence, 10).is_empty());
        assert!(seg.finish().is_none());

        // Speech too short (10 frames < 20 frames) -> None.
        assert!(push_n(&mut seg, &voice, 10).is_empty());
        assert!(seg.finish().is_none());

        // Valid speech (30 frames >= 20 frames) + long silence tail (30 frames > post_roll 13) -> truncate tail.
        assert!(push_n(&mut seg, &voice, 30).is_empty());
        assert!(push_n(&mut seg, &silence, 30).is_empty());
        let out = seg.finish().expect("must emit the residual segment");
        let post_roll_frames = ms_to_frames(250, 20);
        assert_eq!(out.len(), (30 + post_roll_frames) * n);
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);
    }
}
