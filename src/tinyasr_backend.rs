//! Backend di trascrizione opzionale basato su `dkaraush/tinyasr` (modalita batch).
//!
//! Carica `tinyasr::Models` una sola volta all'avvio ed esegue `Transcription`
//! (append-only, deterministico, 0 MB VRAM) dietro il trait `Transcriber`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use tinyasr::lid::Model as LidModel;
use tinyasr::{Models, Transcription, Word, DEFAULT_BEAM, SAMPLE_RATE};

use crate::transcribe::{clean_transcript, Transcriber};

const DEFAULT_THREADS: usize = 8;
const DEFAULT_FALLBACK_LANG: &str = "it";
const DOWNLOAD_SCRIPT_HINT: &str = "./scripts/download-tinyasr-models.sh";

/// Decodifica un buffer WAV PCM16 mono standard in campioni `f32` normalizzati
/// nell'intervallo `[-1.0, 1.0]` e restituisce `(campioni, sample_rate)`.
///
/// Gestisce la presenza di chunk extra prima o dopo `fmt ` e `data`.
pub fn decode_wav_pcm16_to_f32(wav_bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if wav_bytes.len() < 12 || &wav_bytes[0..4] != b"RIFF" || &wav_bytes[8..12] != b"WAVE" {
        return Err("header WAV RIFF/WAVE non valido o buffer troppo corto".to_string());
    }

    let mut pos: usize = 12;
    let mut audio_format: Option<u16> = None;
    let mut channels: Option<u16> = None;
    let mut sample_rate: Option<u32> = None;
    let mut bits_per_sample: Option<u16> = None;
    let mut pcm_bytes: Option<&[u8]> = None;

    while pos + 8 <= wav_bytes.len() {
        let id = &wav_bytes[pos..pos + 4];
        let size_bytes: [u8; 4] = wav_bytes[pos + 4..pos + 8]
            .try_into()
            .map_err(|_| "dimensione chunk WAV illeggibile".to_string())?;
        let chunk_size = u32::from_le_bytes(size_bytes) as usize;
        pos += 8;

        let end = pos
            .checked_add(chunk_size)
            .ok_or_else(|| "dimensione chunk WAV in overflow".to_string())?;
        if end > wav_bytes.len() {
            return Err("buffer WAV troncato dentro un chunk".to_string());
        }

        if id == b"fmt " {
            if chunk_size < 16 {
                return Err("chunk WAV 'fmt ' troppo corto".to_string());
            }
            let fmt_bytes: [u8; 2] = wav_bytes[pos..pos + 2]
                .try_into()
                .map_err(|_| "campo audio_format WAV illeggibile".to_string())?;
            let ch_bytes: [u8; 2] = wav_bytes[pos + 2..pos + 4]
                .try_into()
                .map_err(|_| "campo channels WAV illeggibile".to_string())?;
            let sr_bytes: [u8; 4] = wav_bytes[pos + 4..pos + 8]
                .try_into()
                .map_err(|_| "campo sample_rate WAV illeggibile".to_string())?;
            let bps_bytes: [u8; 2] = wav_bytes[pos + 14..pos + 16]
                .try_into()
                .map_err(|_| "campo bits_per_sample WAV illeggibile".to_string())?;

            audio_format = Some(u16::from_le_bytes(fmt_bytes));
            channels = Some(u16::from_le_bytes(ch_bytes));
            sample_rate = Some(u32::from_le_bytes(sr_bytes));
            bits_per_sample = Some(u16::from_le_bytes(bps_bytes));
        } else if id == b"data" {
            if chunk_size % 2 != 0 {
                return Err("chunk WAV 'data' con lunghezza dispari".to_string());
            }
            pcm_bytes = Some(&wav_bytes[pos..end]);
        }

        // Allineamento RIFF a parola pari (2 byte).
        pos = end.saturating_add(chunk_size & 1);
    }

    let fmt = audio_format.ok_or_else(|| "chunk WAV 'fmt ' mancante".to_string())?;
    let ch = channels.ok_or_else(|| "numero canali WAV mancante".to_string())?;
    let sr = sample_rate.ok_or_else(|| "sample rate WAV mancante".to_string())?;
    let bps = bits_per_sample.ok_or_else(|| "profondita bit WAV mancante".to_string())?;

    if fmt != 1 || ch != 1 || bps != 16 {
        return Err(format!(
            "formato WAV non supportato: format={fmt}, channels={ch}, bits={bps} (atteso PCM=1, mono=1, 16 bit)"
        ));
    }

    let raw = pcm_bytes.ok_or_else(|| "chunk WAV 'data' mancante".to_string())?;
    let mut samples = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let s = i16::from_le_bytes([pair[0], pair[1]]);
        samples.push(s as f32 / 32768.0);
    }

    Ok((samples, sr))
}

/// Concatena le parole restituite da `tinyasr` rispettando il flag `join`.
fn join_words(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !w.join {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// Backend di trascrizione locale `tinyasr` in modalita batch (`Transcription`),
/// con supporto opzionale al rilevamento automatico della lingua tramite `tinylid`
/// e cambio lingua a caldo dalla tray icon.
pub struct TinyAsrTranscriber {
    models: Models,
    lid_path: Option<PathBuf>,
    lid: Mutex<Option<LidModel>>,
    lang: RwLock<String>,
}

fn load_lid_model(lid_path: Option<&Path>) -> Result<LidModel, String> {
    let path = lid_path.ok_or_else(|| {
        format!("tinyasr_lang = \"auto\" richiede tinylid.bin; esegui {DOWNLOAD_SCRIPT_HINT}")
    })?;
    if !path.exists() {
        return Err(format!(
            "modello TinyLID non trovato in {}; esegui {DOWNLOAD_SCRIPT_HINT}",
            path.display()
        ));
    }
    let bytes = fs::read(path)
        .map_err(|err| format!("impossibile leggere modello TinyLID {}: {err}", path.display()))?;
    let mut lid_model = LidModel::from_bytes(&bytes)
        .map_err(|err| format!("errore caricamento modello TinyLID {}: {err}", path.display()))?;
    lid_model.set_threads(DEFAULT_THREADS);
    Ok(lid_model)
}

impl TinyAsrTranscriber {
    /// Verifica i percorsi dei modelli e carica `tinyasr::Models` (e `tinylid` se `lang == "auto"`)
    /// una sola volta.
    pub fn new(
        model_path: &Path,
        vad_path: &Path,
        lid_path: Option<&Path>,
        lang: String,
    ) -> Result<Self, String> {
        if !model_path.exists() {
            return Err(format!(
                "modello tinyasr non trovato in {}; esegui {DOWNLOAD_SCRIPT_HINT}",
                model_path.display()
            ));
        }
        if !vad_path.exists() {
            return Err(format!(
                "modello VAD tinyasr non trovato in {}; esegui {DOWNLOAD_SCRIPT_HINT}",
                vad_path.display()
            ));
        }

        let mut models = Models::load_file(model_path, vad_path).map_err(|err| {
            format!(
                "errore caricamento modelli tinyasr ({}, {}): {err}",
                model_path.display(),
                vad_path.display()
            )
        })?;
        models.set_threads(DEFAULT_THREADS);

        let is_auto = lang.eq_ignore_ascii_case("auto");
        let lid = if is_auto {
            Some(load_lid_model(lid_path)?)
        } else {
            None
        };

        Ok(Self {
            models,
            lid_path: lid_path.map(Path::to_path_buf),
            lid: Mutex::new(lid),
            lang: RwLock::new(lang),
        })
    }

    fn resolve_lang(&self, pcm: &[f32]) -> String {
        let configured = self
            .lang
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| DEFAULT_FALLBACK_LANG.to_string());
        if configured.eq_ignore_ascii_case("auto") {
            let candidates = self.models.langs();
            if let Ok(guard) = self.lid.lock() {
                if let Some(lid) = guard.as_ref() {
                    if let Some((detected, prob)) = lid.detect(pcm, &candidates) {
                        eprintln!("[tinyasr] lingua rilevata: {detected} (p={prob:.2})");
                        return detected;
                    }
                }
            }
            eprintln!("[tinyasr] lingua non determinata, fallback a '{DEFAULT_FALLBACK_LANG}'");
            return candidates
                .iter()
                .copied()
                .find(|&l| l == DEFAULT_FALLBACK_LANG)
                .or_else(|| candidates.first().copied())
                .unwrap_or(DEFAULT_FALLBACK_LANG)
                .to_string();
        }
        configured
    }
}

impl Transcriber for TinyAsrTranscriber {
    fn transcribe(&self, wav_path: &Path) -> Result<String, String> {
        let wav_bytes = fs::read(wav_path)
            .map_err(|err| format!("impossibile leggere WAV {}: {err}", wav_path.display()))?;
        let (pcm, sample_rate) = decode_wav_pcm16_to_f32(&wav_bytes)?;
        if sample_rate != SAMPLE_RATE {
            return Err(format!(
                "sample rate WAV non supportato: {sample_rate} Hz (atteso {SAMPLE_RATE} Hz)"
            ));
        }

        let lang = self.resolve_lang(&pcm);
        let mut tr = Transcription::new(&self.models, &lang, DEFAULT_BEAM)
            .map_err(|err| format!("tinyasr Transcription::new fallito: {err}"))?;
        tr.push(&pcm);
        tr.finish();

        let mut all_words = Vec::new();
        for piece in tr {
            all_words.extend(piece);
        }

        Ok(clean_transcript(&join_words(&all_words)))
    }

    fn set_language(&self, lang: &str) -> Result<(), String> {
        let normalized = lang.trim().to_ascii_lowercase();
        let is_auto = normalized == "auto";
        if !is_auto && !self.models.langs().iter().any(|l| l == &normalized) {
            return Err(format!(
                "lingua TinyASR '{lang}' non supportata (disponibili: auto, {})",
                self.models.langs().join(", ")
            ));
        }

        if is_auto {
            let mut guard = self
                .lid
                .lock()
                .map_err(|_| "lock TinyLID corrotto".to_string())?;
            if guard.is_none() {
                *guard = Some(load_lid_model(self.lid_path.as_deref())?);
            }
        }
        let mut lang_guard = self
            .lang
            .write()
            .map_err(|_| "lock lingua corrotto".to_string())?;
        *lang_guard = normalized;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode_wav_pcm16;

    #[test]
    fn decode_wav_pcm16_roundtrip_da_encode_wav_pcm16() {
        let input: [i16; 5] = [0, 16384, -16384, 32767, -32768];
        let wav = encode_wav_pcm16(&input, 16000);

        let (samples, sr) = decode_wav_pcm16_to_f32(&wav).expect("decodifica valida attesa");
        assert_eq!(sr, 16000);
        assert_eq!(samples.len(), input.len());

        let expected: Vec<f32> = input.iter().map(|&s| s as f32 / 32768.0).collect();
        for (got, exp) in samples.iter().zip(expected.iter()) {
            assert!((got - exp).abs() < 1e-6, "got={got}, exp={exp}");
        }
    }

    #[test]
    fn decode_wav_pcm16_gestisce_chunk_extra() {
        let input: [i16; 2] = [8192, -8192];
        let mut wav = encode_wav_pcm16(&input, 16000);

        // Inserisce un chunk JUNK (payload dispari da 3 byte + 1 byte di padding RIFF)
        // subito dopo il chunk `fmt ` (offset 36).
        let mut junk = Vec::new();
        junk.extend_from_slice(b"JUNK");
        junk.extend_from_slice(&3u32.to_le_bytes());
        junk.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0x00]);
        let new_riff_size = (wav.len() + junk.len() - 8) as u32;
        wav[4..8].copy_from_slice(&new_riff_size.to_le_bytes());
        wav.splice(36..36, junk);

        let (samples, sr) = decode_wav_pcm16_to_f32(&wav).expect("decodifica con chunk extra attesa");
        assert_eq!(sr, 16000);
        assert_eq!(samples.len(), 2);
        assert!((samples[0] - 0.25).abs() < 1e-6);
        assert!((samples[1] + 0.25).abs() < 1e-6);
    }

    #[test]
    fn decode_wav_pcm16_buffer_troncato_o_header_invalido() {
        assert!(decode_wav_pcm16_to_f32(&[]).is_err());
        assert!(decode_wav_pcm16_to_f32(b"NOT_A_WAV_HEADER").is_err());

        let wav = encode_wav_pcm16(&[100, 200, 300], 16000);
        let truncated = &wav[..wav.len() - 1];
        assert!(decode_wav_pcm16_to_f32(truncated).is_err());
    }

    #[test]
    fn decode_wav_pcm16_formato_non_mono_o_non_pcm_rifiutato() {
        let mut wav = encode_wav_pcm16(&[0, 0], 16000);
        // channels = 2 (offset 22..24)
        wav[22..24].copy_from_slice(&2u16.to_le_bytes());
        assert!(decode_wav_pcm16_to_f32(&wav).is_err());
    }

    #[test]
    fn new_percorsi_inesistenti_ritorna_errore_con_script_download() {
        let missing_model = Path::new("/tmp/non-esiste-tinyasr-model-12345.tzf");
        let missing_vad = Path::new("/tmp/non-esiste-tinyasr-vad-12345.onnx");
        let missing_lid = Path::new("/tmp/non-esiste-tinylid-12345.bin");

        let err = TinyAsrTranscriber::new(
            missing_model,
            missing_vad,
            Some(missing_lid),
            "auto".to_string(),
        )
        .err()
        .expect("errore atteso per modello mancante");
        assert!(
            err.contains("download-tinyasr-models.sh"),
            "messaggio atteso con riferimento allo script di download, ricevuto: {err}"
        );
    }
}
