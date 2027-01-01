# Task 11 - Config `AutoFlush` / `VadConfig` + parser `config.toml` zero-dep

## Obiettivo
Estendere `src/config.rs` con `DictationMode` (`AutoFlush` default, `Batch` fallback), `VadConfig` e un parser puro zero-dipendenze per `~/.config/ubuntu-speaker/config.toml` (vedi [design-auto-flush.md](../docs/design-auto-flush.md), sezione 3).

## Perimetro (file consentiti)
- **Solo:** `src/config.rs`
- Non modificare `src/main.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Tipi in `src/config.rs`:**
   - `pub enum DictationMode { AutoFlush, Batch }` (default `AutoFlush`).
   - `pub struct VadConfig` con tutti i campi e default definiti in `docs/design-auto-flush.md` sezione 3:
     - `frame_ms: u32` (20)
     - `silence_flush_ms: u32` (900)
     - `min_speech_ms: u32` (400)
     - `max_segment_ms: u32` (20000)
     - `smart_cut_window_ms: u32` (2000)
     - `pre_roll_ms: u32` (300)
     - `post_roll_ms: u32` (250)
     - `min_speech_rms: f32` (0.012)
     - `adaptive_vad: bool` (true)
     - `noise_floor_alpha: f32` (0.05)
     - `start_snr_ratio: f32` (2.5)
     - `stop_snr_ratio: f32` (1.6)
     - `max_queue_segments: usize` (8)
     - `vad_debug: bool` (false)
   - Aggiungere `pub mode: DictationMode` e `pub vad: VadConfig` in `Config` (mantenendo invariati tutti i campi esistenti e i relativi default).
2. **Parser flat puro zero-dipendenze:**
   - `pub fn parse_config_str(content: &str) -> (Config, Vec<String>)`: parte da `Config::default()`, interpreta righe `chiave = valore` ignorando righe vuote, commenti `# ...` (anche inline) e intestazioni `[...]`; accetta stringhe con o senza doppi apici `"..."`.
   - Supporta override di `mode`, tutti i campi di `VadConfig`, più i campi base utili (`hotkey_code`, `threads`, `sample_rate`).
   - Chiavi sconosciute o valori non parsabili / fuori range non fanno fallire il caricamento: lasciano il default e aggiungono un messaggio chiaro al `Vec<String>` dei warning.
3. **Validazione range (`validate_and_fix`):**
   - `frame_ms` in `10..=100`
   - `stop_snr_ratio <= start_snr_ratio`
   - `min_speech_ms < max_segment_ms`
   - `smart_cut_window_ms <= max_segment_ms / 2`
   - `min_speech_rms` in `0.0001..=0.5`, `noise_floor_alpha` in `0.001..=0.5`
   - `max_queue_segments >= 1`
4. **Caricamento da disco:**
   - `pub fn default_config_path() -> Option<PathBuf>` (`$XDG_CONFIG_HOME/ubuntu-speaker/config.toml` o `$HOME/.config/ubuntu-speaker/config.toml`).
   - `pub fn load_config(path: Option<&Path>) -> Config`: se il file non esiste ritorna `Config::default()`; se esiste parsa con `parse_config_str` e logga eventuali warning su `stderr`.

## TDD e verifica
1. Scrivi prima i test unitari in `src/config.rs` (`config::tests`):
   - default di `Config`, `DictationMode::AutoFlush` e `VadConfig`;
   - parsing completo e parziale con commenti `#`, spazi, virgolette e intestazione `[vad]`;
   - chiavi sconosciute e valori malformati generano warning ma non rompono gli altri campi validi;
   - validazione range (es. `stop_snr_ratio > start_snr_ratio`, `frame_ms = 0`, `min_speech_ms >= max_segment_ms`) ripristina i default con warning;
   - `load_config` su file inesistente ritorna default senza errori.
2. Esegui:
   ```bash
   cargo check
   cargo test config::tests
   ```
