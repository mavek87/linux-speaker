//! Modulo VAD (Voice Activity Detection) puro e deterministico basato su RMS.
//!
//! Zero I/O, zero thread, zero dipendenze esterne: opera esclusivamente su `&[i16]`.
//! Vedi docs/design-auto-flush.md sezione 5.

use std::collections::VecDeque;

use crate::config::VadConfig;

/// Rapporto tra soglia di chiusura (`stop_th`) e `min_speech_rms` (isteresi di fallback).
const STOP_THRESHOLD_FALLBACK_RATIO: f32 = 0.6;

/// Stato interno della macchina a stati VAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadState {
    Silence,
    Speaking,
    TrailingSilence,
}

/// Snapshot leggero dello stato VAD per diagnostica (`vad_debug`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadDebugInfo {
    pub rms: f32,
    pub noise_floor: f32,
    pub start_threshold: f32,
    pub stop_threshold: f32,
    pub state: VadState,
}

/// Calcola l'energia RMS normalizzata in `[0.0, 1.0]` di una slice PCM `i16`.
/// Ritorna `0.0` se la slice e vuota.
pub fn compute_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let norm = (s as f64) / 32768.0;
            norm * norm
        })
        .sum();
    (sum_sq / (samples.len() as f64)).sqrt() as f32
}

/// Converte una durata in millisecondi in numero di frame (arrotondato per eccesso).
fn ms_to_frames(ms: u32, frame_ms: u32) -> usize {
    if frame_ms == 0 {
        return 0;
    }
    (ms as u64).div_ceil(frame_ms as u64) as usize
}

/// Appiattisce una slice di coppie `(frame, rms)` in un unico buffer PCM contiguo.
fn flatten_frames(frames: &[(Vec<i16>, f32)]) -> Vec<i16> {
    let total: usize = frames.iter().map(|(f, _)| f.len()).sum();
    let mut out = Vec::with_capacity(total);
    for (frame, _) in frames {
        out.extend_from_slice(frame);
    }
    out
}

/// Segmentatore vocale con stima adattiva del rumore di fondo (EMA),
/// isteresi a doppia soglia, pre-roll, post-roll e taglio smart su `max_segment_ms`.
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
    /// Crea un nuovo `VadSegmenter` a partire dalla configurazione e dalla frequenza di campionamento.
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

    /// Numero di campioni attesi per singolo frame (`sample_rate * frame_ms / 1000`).
    pub fn frame_samples(&self) -> usize {
        self.frame_samples
    }

    /// Alimenta un frame PCM.
    /// Ritorna `Some(Vec<i16>)` quando un segmento e pronto per la trascrizione.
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

    /// Chiude la sessione corrente e restituisce l'eventuale segmento residuo valido
    /// (troncando l'eventuale coda di silenzio oltre `post_roll_frames`).
    pub fn finish(&mut self) -> Option<Vec<i16>> {
        if self.state != VadState::Silence && self.speech_frames >= self.min_speech_frames {
            Some(self.take_segment_with_post_roll())
        } else {
            self.reset_segment();
            None
        }
    }

    /// Restituisce uno snapshot leggero dello stato e delle soglie correnti.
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

    /// Genera un frame costante (onda continua / DC) di ampiezza `amp`.
    fn const_frame(len: usize, amp: i16) -> Vec<i16> {
        vec![amp; len]
    }

    /// Genera un'onda quadra simmetrica di ampiezza `amp` (RMS esatto = `amp / 32768.0`).
    fn square_frame(len: usize, amp: i16) -> Vec<i16> {
        (0..len)
            .map(|i| if i % 2 == 0 { amp } else { -amp })
            .collect()
    }

    /// Converte una RMS desiderata in ampiezza `i16` per onda quadra.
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

        // Onda quadra con ampiezza 16384 -> RMS = 0.5 esattamente.
        let half = square_frame(320, 16384);
        let rms_half = compute_rms(&half);
        assert!((rms_half - 0.5).abs() < 1e-5, "atteso ~0.5, ottenuto {rms_half}");

        // Ampiezza costante nota ~0.1.
        let amp = rms_to_amp(0.1);
        let tenth = const_frame(320, amp);
        let rms_tenth = compute_rms(&tenth);
        assert!(
            (rms_tenth - 0.1).abs() < 1e-3,
            "atteso ~0.1, ottenuto {rms_tenth}"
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

        // 500 ms silenzio, 200 ms voce (10 frame < 20 frame = 400 ms), 1200 ms silenzio.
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

        // 1 s di silenzio (riempie tutto il pre-roll da 300 ms = 15 frame).
        assert!(push_n(&mut seg, &silence, 50).is_empty());
        // 1 s di voce (50 frame).
        assert!(push_n(&mut seg, &voice, 50).is_empty());
        // 1 s di silenzio (50 frame >= silence_flush 45 frame -> flush al 45esimo).
        let emitted = push_n(&mut seg, &silence, 50);

        assert_eq!(emitted.len(), 1);
        let expected_frames = pre_roll_frames + 50 + post_roll_frames;
        assert_eq!(
            emitted[0].len(),
            expected_frames * n,
            "lunghezza attesa: {expected_frames} frame"
        );
        // Il pre-roll iniziale e silenzio, la parte centrale contiene voce.
        assert_eq!(compute_rms(&emitted[0][..pre_roll_frames * n]), 0.0);
        assert!(
            compute_rms(&emitted[0][pre_roll_frames * n..(pre_roll_frames + 50) * n]) > 0.09
        );
        // La coda di post-roll e silenzio.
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
        assert!(push_n(&mut seg, &voice, 25).is_empty()); // 500 ms voce
        assert!(push_n(&mut seg, &silence, 15).is_empty()); // 300 ms pausa (< 900 ms)
        assert!(push_n(&mut seg, &voice, 25).is_empty()); // 500 ms voce
        let emitted = push_n(&mut seg, &silence, 50); // 1000 ms pausa -> 1 solo segmento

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

        // 200 frame (4 s) di rumore costante RMS 0.015: non deve mai scattare.
        let emitted = push_n(&mut seg, &noise, 200);
        assert!(emitted.is_empty());
        let snap = seg.debug_snapshot();
        assert_eq!(snap.state, VadState::Silence);
        assert!(
            (snap.noise_floor - 0.015).abs() < 0.002,
            "noise_floor atteso ~0.015, ottenuto {}",
            snap.noise_floor
        );
        assert!(
            snap.start_threshold > 0.032,
            "start_threshold deve scalare sopra 0.015 * 2.5, ottenuto {}",
            snap.start_threshold
        );

        // Un suono debole sotto start_threshold adattiva (es. 0.025) non deve scattare.
        let soft = square_frame(n, rms_to_amp(0.025));
        assert!(push_n(&mut seg, &soft, 5).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);

        // La voce vera (0.1) invece scatta subito.
        assert!(push_n(&mut seg, &loud_voice, 30).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
    }

    #[test]
    fn trailing_silence_resta_speaking_sopra_stop_threshold() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let silence = const_frame(n, 0);
        let voice = square_frame(n, rms_to_amp(0.05));
        // Valore tra stop_th (0.0072) e start_th (0.012): isteresi bassa, non silenzio.
        let soft = square_frame(n, rms_to_amp(0.009));

        assert!(push_n(&mut seg, &silence, 20).is_empty());
        assert!(push_n(&mut seg, &voice, 25).is_empty());
        // Una breve valle sotto stop_th entra in TrailingSilence.
        assert!(push_n(&mut seg, &silence, 1).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::TrailingSilence);
        // 1 s di voce debole (50 frame > silence_flush 45) tra stop_th e start_th
        // deve riportare in Speaking, non chiudere il segmento.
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

        // Appena supera la soglia fissa 0.02, entra in Speaking.
        let above = square_frame(n, rms_to_amp(0.022));
        assert!(push_n(&mut seg, &above, 25).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
        // Resta in Speaking anche se scende tra stop_th (0.012) e start_th (0.02) per isteresi.
        let mid = square_frame(n, rms_to_amp(0.015));
        assert!(push_n(&mut seg, &mid, 5).is_empty());
        assert_eq!(seg.debug_snapshot().state, VadState::Speaking);
    }

    #[test]
    fn taglio_smart_su_max_segment_ms_taglia_sulla_valle_di_energia() {
        let mut cfg = test_config();
        cfg.max_segment_ms = 6000; // 300 frame
        cfg.smart_cut_window_ms = 2000; // ultimi 100 frame (indici 200..300)
        cfg.pre_roll_ms = 0;
        let mut seg = VadSegmenter::new(cfg, SAMPLE_RATE);
        let n = seg.frame_samples();
        let voice = square_frame(n, rms_to_amp(0.15));
        let valley = square_frame(n, rms_to_amp(0.005));

        // 250 frame di voce continua (0..250).
        assert!(push_n(&mut seg, &voice, 250).is_empty());
        // 1 frame di valle netta all'indice 250.
        assert!(push_n(&mut seg, &valley, 1).is_empty());
        // Altri 48 frame di voce (indici 251..299): totale 299 frame, nessun taglio.
        assert!(push_n(&mut seg, &voice, 48).is_empty());
        // Il 300esimo frame (indice 299) fa scattare il taglio smart esattamente sull'indice 250.
        let emitted = seg.push_frame(&voice);
        let segment = emitted.expect("deve emettere il segmento al raggiungimento di max_segment_ms");

        assert_eq!(segment.len(), 251 * n, "deve tagliare esattamente alla valle (0..=250)");
        // L'ultimo frame emesso deve essere la valle.
        assert!(compute_rms(&segment[250 * n..]) < 0.01);

        // Il residuo (49 frame di voce = 980 ms >= 400 ms) viene conservato e restituito da finish().
        let remainder = seg.finish().expect("il residuo dopo il taglio smart deve essere emesso");
        assert_eq!(remainder.len(), 49 * n);
    }

    #[test]
    fn finish_gestisce_parlato_attivo_silenzio_e_parlato_breve() {
        let mut seg = VadSegmenter::new(test_config(), SAMPLE_RATE);
        let n = seg.frame_samples();
        let voice = square_frame(n, rms_to_amp(0.1));
        let silence = const_frame(n, 0);

        // Silenzio -> None.
        assert!(push_n(&mut seg, &silence, 10).is_empty());
        assert!(seg.finish().is_none());

        // Parlato troppo breve (10 frame < 20 frame) -> None.
        assert!(push_n(&mut seg, &voice, 10).is_empty());
        assert!(seg.finish().is_none());

        // Parlato valido (30 frame >= 20 frame) + coda silenzio lunga (30 frame > post_roll 13) -> tronco coda.
        assert!(push_n(&mut seg, &voice, 30).is_empty());
        assert!(push_n(&mut seg, &silence, 30).is_empty());
        let out = seg.finish().expect("deve emettere il segmento residuo");
        let post_roll_frames = ms_to_frames(250, 20);
        assert_eq!(out.len(), (30 + post_roll_frames) * n);
        assert_eq!(seg.debug_snapshot().state, VadState::Silence);
    }
}
