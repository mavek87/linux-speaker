# Task 03 - Modulo `transcribe.rs` (`Transcriber` + `parakeet-cli`)

- **Modello consigliato:** Qwen4 locale (o DeepSeek V4.1 Flash)
- **Dipende da:** Task 01

## Obiettivo
Implementare il trait `Transcriber` e l'implementazione MVP `ParakeetCliTranscriber` in `src/transcribe.rs`.

## File da creare/modificare
- `src/transcribe.rs`

## Specifiche
- Trait:
  ```rust
  pub trait Transcriber: Send + Sync {
      fn transcribe(&self, wav_path: &Path) -> Result<String, String>;
  }
  ```
- Struct `ParakeetCliTranscriber { bin_path: PathBuf, model_path: PathBuf, threads: u32 }`.
- Comando esatto:
  ```text
  <bin_path> -m <model_path> -ng -t <threads> -np -f <wav_path>
  ```
- Cattura `stdout` e `stderr`:
  - se exit status non è successo, restituisce `Err` includendo exit code e `stderr`;
  - altrimenti restituisce `Ok(clean_transcript(&stdout))`.
- Funzioni pure testabili:
  - `build_args(&self, wav_path: &Path) -> Vec<String>`
  - `clean_transcript(raw_stdout: &str) -> String` (trim, rimozione di eventuali righe vuote multiple).

## Criteri di accettazione
- `cargo check` e `cargo test` passano.
- Test unitari verificano gli argomenti CLI (`-ng`, `-t`, `-np`, `-m`, `-f`) e la pulizia dell'output.
- Nessun test richiede l'esecuzione reale di `parakeet-cli`.
