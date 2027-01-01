# Task 22 - Modulo `src/tinyasr_backend.rs` (`TinyAsrTranscriber` dietro `Transcriber`)

## Obiettivo
Implementare `TinyAsrTranscriber` in un modulo dedicato `src/tinyasr_backend.rs` (dietro feature Cargo `tinyasr`, abilitata di default) che implementa il trait `crate::transcribe::Transcriber` usando `dkaraush/tinyasr` in modalità batch (`Transcription`), con **0 MB VRAM** e caricamento modello una sola volta all'avvio (vedi [poc-tinyasr.md](../docs/poc-tinyasr.md), sezione 6).

## Perimetro (file consentiti)
- **Nuovo file:** `src/tinyasr_backend.rs`
- **File modificati:** `Cargo.toml`, `Cargo.lock`, e la sola riga `#[cfg(feature = "tinyasr")] mod tinyasr_backend;` in `src/main.rs`.
- Non modificare `src/transcribe.rs`, `src/config.rs`, `src/vad.rs`, `src/audio.rs` né `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 20** (o solo il trait `Transcriber` esistente: in realtà `TinyAsrTranscriber::new(model_path, vad_path, lang, threads)` può ricevere i campi direttamente, quindi è indipendente anche dal Task 20!).

## Requisiti
1. **`Cargo.toml`:**
   - Aggiungere feature `[features] default = ["tinyasr"]` e `tinyasr = ["dep:tinyasr"]`.
   - Aggiungere `tinyasr = { git = "https://github.com/dkaraush/tinyasr.git", optional = true }` (fissare il `rev` corrente testato nel POC per build riproducibile!).
   - Verificare che `cargo check --no-default-features` compili pulitamente senza `tinyasr`.
2. **Helper puro `decode_wav_pcm16_to_f32(wav_bytes: &[u8]) -> Result<(Vec<f32>, u32), String>`:**
   - Parsa un WAV PCM16 mono standard (header RIFF/WAVE, trova il chunk `data` in modo pulito anche se presenti chunk extra, estrae `sample_rate` dal chunk `fmt `, converte i campioni `i16` LE in `f32` normalizzato `/ 32768.0`).
   - Testabile in TDD in memoria senza file reali né modelli TinyASR!
3. **Struct `TinyAsrTranscriber`:**
   - `pub fn new(model_path: &Path, vad_path: &Path, lang: String) -> Result<Self, String>`:
     - verifica che `model_path` e `vad_path` esistano (in caso contrario ritorna errore chiaro indicando `./scripts/download-tinyasr-models.sh`);
     - carica `tinyasr::Models` una volta sola (niente reload ad ogni segmento!).
   - Implementa `Transcriber` (`Send + Sync`): legge il WAV con `decode_wav_pcm16_to_f32`, esegue `tinyasr::Transcription` batch (append-only, deterministico), applica `crate::transcribe::clean_transcript` e ritorna `Result<String, String>`.
   - Zero `unwrap()` / `panic!` sui path di runtime.

## TDD e verifica
1. Scrivi test unitari in `src/tinyasr_backend.rs` (`tinyasr_backend::tests`):
   - `decode_wav_pcm16_to_f32` su WAV generato da `crate::audio::encode_wav_pcm16` (verifica sample rate e valori `f32` entro tolleranza);
   - `decode_wav_pcm16_to_f32` su buffer troncato / header invalido -> `Err(...)`;
   - `TinyAsrTranscriber::new` su percorsi inesistenti -> `Err(...)` con messaggio chiaro che cita lo script di download.
2. Esegui:
   ```bash
   cargo check
   cargo check --no-default-features
   cargo test tinyasr_backend::tests
   ```
