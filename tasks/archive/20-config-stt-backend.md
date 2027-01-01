# Task 20 - Config backend STT (`Parakeet` | `TinyAsr`) in `src/config.rs`

## Obiettivo
Estendere `src/config.rs` per permettere di selezionare da `~/.config/ubuntu-speaker/config.toml` il motore STT (`parakeet` default oppure `tinyasr`) e i percorsi dei modelli TinyASR, senza rompere la retrocompatibilità esistente (vedi [poc-tinyasr.md](../docs/poc-tinyasr.md), sezione 6).

## Perimetro (file consentiti)
- **Solo:** `src/config.rs`
- Non modificare `src/main.rs`, `src/transcribe.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. Aggiungere `pub enum SttBackend { Parakeet, TinyAsr }` con `Default = SttBackend::Parakeet`.
2. Aggiungere in `Config`:
   - `pub stt_backend: SttBackend` (default `SttBackend::Parakeet`)
   - `pub tinyasr_model_path: PathBuf` (default `$XDG_DATA_HOME/ubuntu-speaker/models/en-es-it-pt.tzf` o `$HOME/.local/share/ubuntu-speaker/models/en-es-it-pt.tzf`, fallback `/tmp/tinyasr-en-es-it-pt.tzf` se `$HOME` assente)
   - `pub tinyasr_vad_path: PathBuf` (default `$XDG_DATA_HOME/ubuntu-speaker/models/silero_vad.onnx` o `$HOME/.local/share/ubuntu-speaker/models/silero_vad.onnx`)
   - `pub tinyasr_lang: String` (default `"it"`)
3. Estendere `parse_config_str` per supportare le chiavi:
   - `stt_backend` (`"parakeet"` | `"tinyasr"`, case-insensitive; altri valori generano warning e mantengono default `Parakeet`)
   - `tinyasr_model_path` (path stringa non vuoto; espansione `~/` a `$HOME` se presente)
   - `tinyasr_vad_path` (path stringa non vuoto; espansione `~/` a `$HOME` se presente)
   - `tinyasr_lang` (stringa non vuota, es. `"it"`, `"en"`)
4. Riusare un helper puro per il path base `$XDG_DATA_HOME` / `$HOME/.local/share` (DRY, coerente con `default_config_path`).
5. Mantenere intatti tutti i campi, default e test esistenti.

## TDD e verifica
1. Aggiungi test unitari in `src/config.rs` (`config::tests`):
   - default di `stt_backend` (`Parakeet`), `tinyasr_lang` (`"it"`) e percorsi `tinyasr_*`;
   - parsing valido di `stt_backend = "tinyasr"`, `tinyasr_lang = "en"`, `tinyasr_model_path` e `tinyasr_vad_path`;
   - valore invalido di `stt_backend = "altro"` produce warning e mantiene `Parakeet`;
   - `tinyasr_lang = ""` produce warning e mantiene `"it"`.
2. Esegui:
   ```bash
   cargo check
   cargo test config::tests
   ```
