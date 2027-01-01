//! Registrazione audio tramite `pw-record` (Task 02).
//!
//! Wrapper sottile attorno a un singolo processo `pw-record`: la logica pura
//! (costruzione argomenti, validazione WAV) è separata dal glue OS.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const PW_RECORD_BIN: &str = "pw-record";
const WAV_HEADER_LEN: usize = 44;
const WAV_HEADER_MIN_LEN: u64 = WAV_HEADER_LEN as u64;

/// Argomenti comuni di `pw-record` (mono, 16 bit signed LE) per batch e streaming.
fn common_pw_record_args(sample_rate: u32) -> Vec<String> {
    vec![
        format!("--rate={sample_rate}"),
        "--channels=1".to_string(),
        "--format=s16".to_string(),
    ]
}

/// Costruisce gli argomenti CLI di `pw-record` (senza il nome del binario).
pub fn build_pw_record_args(output_path: &Path, sample_rate: u32) -> Vec<String> {
    let mut args = common_pw_record_args(sample_rate);
    args.push(output_path.to_string_lossy().into_owned());
    args
}

/// Verifica che il WAV esista e contenga più del solo header (44 byte).
fn validate_wav(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path)
        .map_err(|err| format!("file WAV assente {}: {err}", path.display()))?;
    if meta.len() <= WAV_HEADER_MIN_LEN {
        return Err(format!(
            "file WAV troppo piccolo ({} byte, minimo > {WAV_HEADER_MIN_LEN}): {}",
            meta.len(),
            path.display()
        ));
    }
    Ok(())
}

/// Invia `SIGINT` al processo `pid` tramite il comando di sistema `kill`.
fn send_sigint(pid: u32) -> Result<(), String> {
    let output = Command::new("kill")
        .arg("-s")
        .arg("INT")
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("impossibile eseguire kill per pid {pid}: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "kill -s INT {pid} fallito ({}): {}",
            output.status,
            stderr.trim()
        ))
    }
}

/// Ferma un processo `pw-record` già avviato: se è già terminato ritorna subito,
/// altrimenti invia `SIGINT` (loggando su stderr se il segnale fallisce) e attende la fine.
fn stop_pw_record_child(mut child: Child) -> Result<(), String> {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return Ok(());
    }
    if let Err(err) = send_sigint(child.id()) {
        eprintln!("audio: {err}");
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|err| format!("wait su {PW_RECORD_BIN} fallito: {err}"))
}

/// Registratore audio basato su un singolo processo `pw-record`.
pub struct AudioRecorder {
    output_path: PathBuf,
    sample_rate: u32,
    child: Option<Child>,
}

impl AudioRecorder {
    pub fn new(output_path: PathBuf, sample_rate: u32) -> Self {
        Self {
            output_path,
            sample_rate,
            child: None,
        }
    }

    /// Avvia `pw-record`; fallisce se una registrazione è già attiva.
    pub fn start(&mut self) -> Result<(), String> {
        if self.child.is_some() {
            return Err("registrazione già in corso".to_string());
        }

        if let Err(err) = fs::remove_file(&self.output_path) {
            if err.kind() != ErrorKind::NotFound {
                eprintln!(
                    "audio: rimozione WAV residuo {} fallita: {err}",
                    self.output_path.display()
                );
            }
        }

        let args = build_pw_record_args(&self.output_path, self.sample_rate);
        let child = Command::new(PW_RECORD_BIN)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| format!("avvio {PW_RECORD_BIN} fallito: {err}"))?;

        self.child = Some(child);
        Ok(())
    }

    /// Ferma `pw-record` con `SIGINT` e valida il WAV prodotto.
    pub fn stop(&mut self) -> Result<PathBuf, String> {
        let child = self
            .child
            .take()
            .ok_or_else(|| "nessuna registrazione in corso".to_string())?;
        stop_pw_record_child(child)?;

        validate_wav(&self.output_path)?;
        Ok(self.output_path.clone())
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            if let Err(err) = stop_pw_record_child(child) {
                eprintln!("audio: stop in Drop fallito: {err}");
            }
        }
    }
}

/// Costruisce gli argomenti CLI di `pw-record` in modalità streaming su stdout.
pub fn build_pw_record_raw_args(sample_rate: u32) -> Vec<String> {
    let mut args = vec!["--raw".to_string()];
    args.extend(common_pw_record_args(sample_rate));
    args.push("-".to_string());
    args
}

/// Encode PCM16 mono in un file WAV RIFF/WAVE con header standard da 44 byte.
pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let riff_size = (WAV_HEADER_LEN - 8 + data_len) as u32;
    let byte_rate = sample_rate * 2;

    let mut out = Vec::with_capacity(WAV_HEADER_LEN + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Scrive un WAV PCM16 su disco; fallisce se `samples` è vuoto.
pub fn write_wav_pcm16(path: &Path, samples: &[i16], sample_rate: u32) -> Result<(), String> {
    if samples.is_empty() {
        return Err("nessun campione audio da scrivere nel WAV".to_string());
    }
    let bytes = encode_wav_pcm16(samples, sample_rate);
    fs::write(path, bytes)
        .map_err(|err| format!("scrittura WAV {} fallita: {err}", path.display()))
}

/// Handle leggero e thread-safe per interrompere un `StreamingAudioRecorder`
/// da un altro thread (es. pressione hotkey mentre il thread capture è in `read_frame`).
#[derive(Debug, Clone)]
pub struct StreamingStopHandle {
    pid: u32,
    stopped: Arc<AtomicBool>,
}

impl StreamingStopHandle {
    /// Invia `SIGINT` al processo `pw-record` sottostante.
    ///
    /// Il flag condiviso garantisce che il segnale parta una sola volta:
    /// se lo stream è già stato fermato non si rischia un `SIGINT` su un PID riutilizzato.
    pub fn stop(&self) -> Result<(), String> {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        send_sigint(self.pid)
    }
}

/// Registratore audio streaming basato su `pw-record --raw ... -` (stdout PCM16 LE).
pub struct StreamingAudioRecorder {
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    stopped: Arc<AtomicBool>,
    /// Buffer di lettura riusato tra i frame per evitare allocazioni a ogni `read_frame`.
    read_buf: Vec<u8>,
}

impl StreamingAudioRecorder {
    /// Avvia `pw-record` in modalità raw con output PCM su stdout.
    pub fn start(sample_rate: u32) -> Result<Self, String> {
        let args = build_pw_record_raw_args(sample_rate);
        let mut child = Command::new(PW_RECORD_BIN)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| format!("avvio {PW_RECORD_BIN} fallito: {err}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("stdout di {PW_RECORD_BIN} non disponibile"))?;
        Ok(Self {
            child: Some(child),
            stdout: Some(stdout),
            stopped: Arc::new(AtomicBool::new(false)),
            read_buf: Vec::new(),
        })
    }

    /// Restituisce un handle thread-safe per fermare il processo `pw-record` attivo.
    pub fn stop_handle(&self) -> Option<StreamingStopHandle> {
        self.child.as_ref().map(|child| StreamingStopHandle {
            pid: child.id(),
            stopped: Arc::clone(&self.stopped),
        })
    }

    /// Legge un frame PCM completo; `Ok(false)` su EOF pulito.
    pub fn read_frame(&mut self, out: &mut [i16]) -> Result<bool, String> {
        let stdout = self
            .stdout
            .as_mut()
            .ok_or_else(|| format!("stream stdout di {PW_RECORD_BIN} non aperto"))?;
        self.read_buf.resize(out.len() * 2, 0);
        match stdout.read_exact(&mut self.read_buf) {
            Ok(()) => {
                for (dst, pair) in out.iter_mut().zip(self.read_buf.as_chunks::<2>().0) {
                    *dst = i16::from_le_bytes([pair[0], pair[1]]);
                }
                Ok(true)
            }
            Err(err) if err.kind() == ErrorKind::UnexpectedEof => Ok(false),
            Err(err) => Err(format!("lettura da {PW_RECORD_BIN} fallita: {err}")),
        }
    }

    /// Ferma `pw-record` con `SIGINT` (se ancora attivo) e attende la sua terminazione.
    pub fn stop(&mut self) -> Result<(), String> {
        // Marca lo stream come fermato prima di attendere: evita che un handle ancora
        // vivo mandi `SIGINT` a un eventuale PID riutilizzato dopo la morte del processo.
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.take() {
            self.stdout = None;
            stop_pw_record_child(child)?;
        }
        Ok(())
    }
}

impl Drop for StreamingAudioRecorder {
    fn drop(&mut self) {
        if let Err(err) = self.stop() {
            eprintln!("audio: stop streaming in Drop fallito: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn temp_wav(name: &str, len: usize) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "linux-speaker-audio-test-{}-{}.wav",
            std::process::id(),
            name
        ));
        let _ = fs::remove_file(&path);
        let data = vec![0u8; len];
        if let Err(err) = fs::write(&path, data) {
            eprintln!("impossibile creare file di test {}: {err}", path.display());
        }
        path
    }

    #[test]
    fn build_pw_record_args_rate_16000() {
        let args = build_pw_record_args(Path::new("/tmp/linux-speaker.wav"), 16000);
        assert_eq!(
            args,
            vec![
                "--rate=16000",
                "--channels=1",
                "--format=s16",
                "/tmp/linux-speaker.wav",
            ]
        );
    }

    #[test]
    fn build_pw_record_args_rate_diverso() {
        let args = build_pw_record_args(Path::new("/tmp/altro.wav"), 48000);
        assert_eq!(args[0], "--rate=48000");
        assert_eq!(args[1], "--channels=1");
        assert_eq!(args[2], "--format=s16");
        assert_eq!(args[3], "/tmp/altro.wav");
    }

    #[test]
    fn build_pw_record_args_path_con_spazi() {
        let args = build_pw_record_args(Path::new("/tmp/mio file.wav"), 16000);
        assert_eq!(args.len(), 4);
        assert_eq!(args[3], "/tmp/mio file.wav");
    }

    #[test]
    fn validate_wav_file_mancante() {
        let path = std::env::temp_dir().join(format!(
            "linux-speaker-audio-test-{}-mancante.wav",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        assert!(validate_wav(&path).is_err());
    }

    #[test]
    fn validate_wav_solo_header_44_byte() {
        let path = temp_wav("44", 44);
        assert!(validate_wav(&path).is_err());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn validate_wav_oltre_header() {
        let path = temp_wav("45", 45);
        assert!(validate_wav(&path).is_ok());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn build_pw_record_raw_args_rate_16000() {
        assert_eq!(
            build_pw_record_raw_args(16000),
            vec!["--raw", "--rate=16000", "--channels=1", "--format=s16", "-"]
        );
    }

    #[test]
    fn build_pw_record_raw_args_rate_48000() {
        assert_eq!(
            build_pw_record_raw_args(48000),
            vec!["--raw", "--rate=48000", "--channels=1", "--format=s16", "-"]
        );
    }

    #[test]
    fn encode_wav_pcm16_header_e_campioni() {
        let samples: [i16; 4] = [0, 1, -1, -32768];
        let bytes = encode_wav_pcm16(&samples, 16000);
        assert_eq!(bytes.len(), 44 + samples.len() * 2);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(&bytes[36..40], b"data");

        let chunk_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        assert_eq!(chunk_size as usize, 36 + samples.len() * 2);
        let fmt_size = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(fmt_size, 16);
        let audio_format = u16::from_le_bytes(bytes[20..22].try_into().unwrap());
        assert_eq!(audio_format, 1);
        let channels = u16::from_le_bytes(bytes[22..24].try_into().unwrap());
        assert_eq!(channels, 1);
        let sample_rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        assert_eq!(sample_rate, 16000);
        let byte_rate = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(byte_rate, 32000);
        let block_align = u16::from_le_bytes(bytes[32..34].try_into().unwrap());
        assert_eq!(block_align, 2);
        let bits = u16::from_le_bytes(bytes[34..36].try_into().unwrap());
        assert_eq!(bits, 16);
        let data_size = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        assert_eq!(data_size as usize, samples.len() * 2);

        let decoded: Vec<i16> = bytes[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(decoded, samples);
        assert_eq!(&bytes[44..46], &[0x00, 0x00]);
        assert_eq!(&bytes[46..48], &[0x01, 0x00]);
        assert_eq!(&bytes[48..50], &[0xFF, 0xFF]);
        assert_eq!(&bytes[50..52], &[0x00, 0x80]);
    }

    #[test]
    fn encode_wav_pcm16_rate_48000() {
        let bytes = encode_wav_pcm16(&[123], 48000);
        let sample_rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        assert_eq!(sample_rate, 48000);
        let byte_rate = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(byte_rate, 96000);
        assert_eq!(bytes.len(), 46);
    }

    #[test]
    fn write_wav_pcm16_crea_file_valido() {
        let path = std::env::temp_dir().join(format!(
            "linux-speaker-audio-test-{}-write.wav",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let samples: [i16; 3] = [100, -100, 200];
        assert!(write_wav_pcm16(&path, &samples, 16000).is_ok());
        assert!(validate_wav(&path).is_ok());
        let contents = fs::read(&path).unwrap();
        assert_eq!(contents, encode_wav_pcm16(&samples, 16000));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn write_wav_pcm16_rifiuta_samples_vuoto() {
        let path = std::env::temp_dir().join(format!(
            "linux-speaker-audio-test-{}-vuoto.wav",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        assert!(write_wav_pcm16(&path, &[], 16000).is_err());
        assert!(!path.exists());
    }
}
