//! Trascrizione audio: trait `Transcriber` + fallback `ParakeetCliTranscriber`.
//!
//! Comando esatto: `parakeet-cli -m <model> -ng -t <threads> -np -f <wav>`
//! (`-ng` = no GPU, 0 MB VRAM; `-np` = no printf progress).
//! Il backend di default e `TinyASR` (`src/tinyasr_backend.rs`); vedi `docs/adr/0002-stt-backend-tinyasr-default.md`.

use std::path::{Path, PathBuf};
use std::process::Command;

pub trait Transcriber: Send + Sync {
    fn transcribe(&self, wav_path: &Path) -> Result<String, String>;

    /// Aggiorna a caldo la lingua del backend (se supportato).
    fn set_language(&self, _lang: &str) -> Result<(), String> {
        Ok(())
    }
}

pub struct ParakeetCliTranscriber {
    pub bin_path: PathBuf,
    pub model_path: PathBuf,
    pub threads: u32,
}

impl ParakeetCliTranscriber {
    /// Costruisce gli argomenti CLI per parakeet-cli (funzione pura, testabile).
    pub fn build_args(&self, wav_path: &Path) -> Vec<String> {
        vec![
            "-m".to_string(),
            self.model_path.to_string_lossy().into_owned(),
            "-ng".to_string(),
            "-t".to_string(),
            self.threads.to_string(),
            "-np".to_string(),
            "-f".to_string(),
            wav_path.to_string_lossy().into_owned(),
        ]
    }
}

impl Transcriber for ParakeetCliTranscriber {
    fn transcribe(&self, wav_path: &Path) -> Result<String, String> {
        let args = self.build_args(wav_path);
        let output = Command::new(&self.bin_path)
            .args(&args)
            .output()
            .map_err(|e| format!("impossibile avviare {}: {e}", self.bin_path.display()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "parakeet-cli fallito (exit {:?}): {}",
                output.status.code(),
                stderr.trim()
            ));
        }

        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok(clean_transcript(&stdout))
    }
}

/// Pulizia output: trim globale e collasso di righe vuote multiple in una singola.
pub fn clean_transcript(raw_stdout: &str) -> String {
    let mut result = String::new();
    let mut prev_empty = false;
    for line in raw_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_empty && !result.is_empty() {
                result.push('\n');
            }
            prev_empty = true;
        } else {
            if !result.is_empty() && !prev_empty {
                result.push('\n');
            }
            result.push_str(trimmed);
            prev_empty = false;
        }
    }
    result.trim().to_string()
}

/// Ritorna `true` se un singolo token normalizzato (minuscolo, solo alfanumerici)
/// e una vocalizzazione/onomatopea spuria da tosse, risata o esitazione isolata.
fn is_spurious_token(w: &str) -> bool {
    if matches!(
        w,
        "a" | "eh" | "ehm" | "uh" | "uhm" | "hm" | "oh" | "uff" | "ah" | "ha"
    ) {
        return true;
    }
    let all_a_or_h = w.len() >= 2 && w.chars().all(|c| c == 'a' || c == 'h');
    let all_h_or_m = w.len() >= 2 && w.chars().all(|c| c == 'h' || c == 'm');
    all_a_or_h || all_h_or_m
}

/// Ritorna `true` se l'intero segmento consiste esclusivamente in vocalizzazioni spurie
/// (es. `"Aaa"`, `"Ahah."`, `"Hahaha"`, `"Ehm..."`, `"Uh"`, `"Hmm"`).
/// Non scarta parole brevi reali (`"ok"`, `"sì"`, `"no"`, `"42"`) né frasi con parole reali.
pub fn is_spurious_vocalization(text: &str) -> bool {
    let tokens: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(|c| c.to_lowercase())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect();

    !tokens.is_empty() && tokens.iter().all(|t| is_spurious_token(t))
}

/// Pulizia di un segmento breve in modalita AutoFlush:
/// riusa `clean_transcript`, collassa ogni sequenza di whitespace in un singolo
/// spazio e scarta (`None`) il segmento se vuoto, senza caratteri alfanumerici
/// o composto solo da vocalizzazioni spurie (tosse/risate/esitazioni isolate).
/// Maiuscole, accenti italiani e punteggiatura interna sono preservati.
pub fn sanitize_segment_text(raw: &str) -> Option<String> {
    let s = clean_transcript(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if s.is_empty() || !s.chars().any(|c| c.is_alphanumeric()) || is_spurious_vocalization(&s) {
        return None;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcriber() -> ParakeetCliTranscriber {
        ParakeetCliTranscriber {
            bin_path: PathBuf::from("/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli"),
            model_path: PathBuf::from("/opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin"),
            threads: 8,
        }
    }

    #[test]
    fn build_args_argomenti_attesi() {
        let t = transcriber();
        let args = t.build_args(Path::new("/tmp/test.wav"));
        assert_eq!(
            args,
            vec![
                "-m",
                "/opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
                "-ng",
                "-t",
                "8",
                "-np",
                "-f",
                "/tmp/test.wav",
            ]
        );
    }

    #[test]
    fn build_args_threads_personalizzato() {
        let t = ParakeetCliTranscriber { threads: 4, ..transcriber() };
        let args = t.build_args(Path::new("/tmp/x.wav"));
        assert!(args.contains(&"-ng".to_string()));
        assert!(args.contains(&"-np".to_string()));
        let idx = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[idx + 1], "4");
    }

    #[test]
    fn clean_transcript_trim_semplice() {
        assert_eq!(clean_transcript("  ciao mondo  \n"), "ciao mondo");
    }

    #[test]
    fn clean_transcript_righe_vuote_collassate() {
        let raw = "prima riga\n\n\nseconda riga\n\n\n";
        assert_eq!(clean_transcript(raw), "prima riga\nseconda riga");
    }

    #[test]
    fn clean_transcript_output_vuoto() {
        assert_eq!(clean_transcript(""), "");
        assert_eq!(clean_transcript("   \n  \n"), "");
    }

    #[test]
    fn clean_transcript_riga_sola_con_spazi() {
        assert_eq!(clean_transcript("   \n  testo  \n   \n"), "testo");
    }

    #[test]
    fn sanitize_collassa_spazi_tab_newline() {
        assert_eq!(
            sanitize_segment_text("Ciao   mondo\t\n da   tutti"),
            Some("Ciao mondo da tutti".to_string())
        );
        // maiuscole e punteggiatura interna invariate
        assert_eq!(
            sanitize_segment_text("  UNA  prova, con!  " ),
            Some("UNA prova, con!".to_string())
        );
    }

    #[test]
    fn sanitize_accenti_e_termini_tecnici_preservati() {
        let out = sanitize_segment_text("Perché Docker, GitHub e città!").expect("Some atteso");
        assert_eq!(out, "Perché Docker, GitHub e città!");
    }

    #[test]
    fn sanitize_vuoto_o_solo_whitespace_none() {
        assert_eq!(sanitize_segment_text(""), None);
        assert_eq!(sanitize_segment_text("   \n\t  "), None);
    }

    #[test]
    fn sanitize_sola_punteggiatura_none() {
        assert_eq!(sanitize_segment_text("."), None);
        assert_eq!(sanitize_segment_text("..."), None);
        assert_eq!(sanitize_segment_text(","), None);
        assert_eq!(sanitize_segment_text("- ? !"), None);
    }

    #[test]
    fn is_spurious_vocalization_vocalizzazioni_isolate() {
        assert!(is_spurious_vocalization("a"));
        assert!(is_spurious_vocalization("aa"));
        assert!(is_spurious_vocalization("aaa"));
        assert!(is_spurious_vocalization("AAA!"));
        assert!(is_spurious_vocalization("ah"));
        assert!(is_spurious_vocalization("ahh"));
        assert!(is_spurious_vocalization("Ahah."));
        assert!(is_spurious_vocalization("ahahah"));
        assert!(is_spurious_vocalization("ha"));
        assert!(is_spurious_vocalization("haha"));
        assert!(is_spurious_vocalization("Hahaha"));
        assert!(is_spurious_vocalization("eh"));
        assert!(is_spurious_vocalization("Ehm..."));
        assert!(is_spurious_vocalization("uh"));
        assert!(is_spurious_vocalization("uhm"));
        assert!(is_spurious_vocalization("hm"));
        assert!(is_spurious_vocalization("Hmm"));
        assert!(is_spurious_vocalization("mm"));
        assert!(is_spurious_vocalization("mmm"));
        assert!(is_spurious_vocalization("oh"));
        assert!(is_spurious_vocalization("uff"));
    }

    #[test]
    fn is_spurious_vocalization_parole_breve_reali_preservate() {
        assert!(!is_spurious_vocalization("ok"));
        assert!(!is_spurious_vocalization("si"));
        assert!(!is_spurious_vocalization("sì"));
        assert!(!is_spurious_vocalization("no"));
        assert!(!is_spurious_vocalization("va"));
        assert!(!is_spurious_vocalization("bene"));
        assert!(!is_spurious_vocalization("ciao"));
        assert!(!is_spurious_vocalization("e"));
        assert!(!is_spurious_vocalization("o"));
        assert!(!is_spurious_vocalization("42"));
    }

    #[test]
    fn sanitize_scarta_vocalizzazioni_spurie() {
        assert_eq!(sanitize_segment_text("Aaa"), None);
        assert_eq!(sanitize_segment_text("AAA!"), None);
        assert_eq!(sanitize_segment_text("Ahah."), None);
        assert_eq!(sanitize_segment_text("Hahaha"), None);
        assert_eq!(sanitize_segment_text("Ehm..."), None);
        assert_eq!(sanitize_segment_text("Uh"), None);
        assert_eq!(sanitize_segment_text("Hmm"), None);
    }

    #[test]
    fn sanitize_parole_breve_reali_restanti_some() {
        assert_eq!(sanitize_segment_text("ok"), Some("ok".to_string()));
        assert_eq!(sanitize_segment_text("sì"), Some("sì".to_string()));
        assert_eq!(sanitize_segment_text("no"), Some("no".to_string()));
        assert_eq!(sanitize_segment_text("42"), Some("42".to_string()));
        assert_eq!(sanitize_segment_text("ciao"), Some("ciao".to_string()));
    }

    #[test]
    fn sanitize_frase_con_ehm_o_ah_inizio_restante_some() {
        assert_eq!(
            sanitize_segment_text("Ehm, alcune cose rimangono"),
            Some("Ehm, alcune cose rimangono".to_string())
        );
        assert_eq!(
            sanitize_segment_text("Ah ok va bene"),
            Some("Ah ok va bene".to_string())
        );
    }

    #[test]
    fn sanitize_parola_o_numero_breve_some() {
        assert_eq!(sanitize_segment_text("ok"), Some("ok".to_string()));
        assert_eq!(sanitize_segment_text("42"), Some("42".to_string()));
        assert_eq!(sanitize_segment_text("  , ok ,  "), Some(", ok ,".to_string()));
    }
}