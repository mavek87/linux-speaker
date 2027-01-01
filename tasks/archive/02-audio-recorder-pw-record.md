# Task 02 - Modulo `audio.rs` (`pw-record`)

- **Modello consigliato:** DeepSeek V4.1 Flash (o Qwen4 locale)
- **Dipende da:** Task 01

## Obiettivo
Implementare `AudioRecorder` in `src/audio.rs` per avviare e fermare in modo sicuro la registrazione audio WAV 16 kHz mono tramite `pw-record`.

## File da creare/modificare
- `src/audio.rs`

## Specifiche
- `AudioRecorder::new(output_path: PathBuf, sample_rate: u32)`
- `start(&mut self) -> Result<(), String>`:
  - fallisce se già in registrazione;
  - rimuove eventuale file WAV residuo (best effort);
  - lancia `pw-record --rate=<sample_rate> --channels=1 --format=s16 <output_path>`.
- `stop(&mut self) -> Result<PathBuf, String>`:
  - invia **`SIGINT`** al processo `pw-record` (usare `kill -INT <pid>` oppure `libc::kill` per chiudere correttamente l'header WAV, evitare `SIGKILL`);
  - attende il termine con `wait()`;
  - verifica che il file esista e abbia dimensione `> 44` byte.
- Implementare `Drop` per assicurare che `pw-record` non resti mai orfano se lo struct esce dallo scope.
- Funzione helper pura `build_pw_record_args(output_path: &Path, sample_rate: u32) -> Vec<String>` con unit test.

## Criteri di accettazione
- `cargo check` e `cargo test` passano.
- Nessun test unitario apre il microfono reale.
