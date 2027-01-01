# Task 13 - Streaming PCM `pw-record --raw` + encoder WAV 44 byte

## Obiettivo
Estendere `src/audio.rs` mantenendo intatto `AudioRecorder` (modalità `Batch`) e aggiungendo l'encoder WAV PCM16 puro in memoria e il wrapper `StreamingAudioRecorder` basato su `pw-record --raw ... -` (vedi [design-auto-flush.md](../docs/design-auto-flush.md), sezione 6).

## Perimetro (file consentiti)
- **Solo:** `src/audio.rs`
- Non modificare `src/main.rs`, `src/config.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Retrocompatibilità:** `build_pw_record_args`, `validate_wav` e `AudioRecorder` devono restare intatti e funzionanti.
2. **Funzioni pure (zero dipendenze Cargo):**
   - `pub fn build_pw_record_raw_args(sample_rate: u32) -> Vec<String>`: ritorna `["--raw", "--rate=<rate>", "--channels=1", "--format=s16", "-"]`.
   - `pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8>`: genera un file WAV RIFF/WAVE valido con header standard da 44 byte (PCM format `1`, `1` canale, `16` bit/sample, `byte_rate = sample_rate * 2`, `block_align = 2`) seguito dai campioni `i16` in little-endian.
   - `pub fn write_wav_pcm16(path: &Path, samples: &[i16], sample_rate: u32) -> Result<(), String>`: scrive i byte di `encode_wav_pcm16` su disco e valida che `samples` non sia vuoto.
3. **Wrapper `StreamingAudioRecorder`:**
   - `pub fn start(sample_rate: u32) -> Result<Self, String>`: avvia `pw-record` con `build_pw_record_raw_args(sample_rate)`, `stdin(Stdio::null())`, `stdout(Stdio::piped())`, `stderr(Stdio::inherit())`.
   - `pub fn read_frame(&mut self, out: &mut [i16]) -> Result<bool, String>`: legge `out.len() * 2` byte da `stdout` (`read_exact`), converte ciascuna coppia di byte LE in `i16`. Ritorna `Ok(true)` su frame completo, `Ok(false)` su EOF pulito (`ErrorKind::UnexpectedEof`), `Err(...)` su altri errori I/O.
   - `pub fn stop(&mut self) -> Result<(), String>` e `impl Drop`: riusano `send_sigint` (DRY) e chiamano `wait()` sul processo figlio senza lasciare processi `pw-record` orfani.

## TDD e verifica
1. Scrivi prima i test unitari in `src/audio.rs` (`audio::tests`) mantenendo tutti i test esistenti:
   - `build_pw_record_raw_args` con `16000` e `48000`;
   - `encode_wav_pcm16` verifica lunghezza `44 + samples.len() * 2`, magic `RIFF`, `WAVE`, `fmt `, `data`, sample rate LE, canali = 1, bit = 16, chunk size e codifica LE dei campioni (inclusi valori negativi);
   - `write_wav_pcm16` crea un file che passa `validate_wav`, e fallisce su `samples` vuoto.
2. Esegui:
   ```bash
   cargo check
   cargo test audio::tests
   ```
