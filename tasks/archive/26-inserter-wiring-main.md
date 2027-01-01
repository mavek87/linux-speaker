# Task 26 - Wiring `build_inserter` (`auto` | `dotool` | `ydotool`) in `src/main.rs`

## Obiettivo
Collegare la selezione/auto-detection del backend di inserimento testo (`InserterBackend`) in `src/main.rs` tramite una factory `build_inserter(cfg: &Config) -> Result<Box<dyn TextInserter>, String>`.

## Perimetro (file consentiti)
- **Solo:** `src/main.rs`
- Non modificare `src/config.rs`, `src/inserter.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 24** e **Task 25** completati.

## Requisiti
1. **`build_inserter(cfg: &Config) -> Result<(Box<dyn TextInserter>, &'static str), String>`:**
   - `InserterBackend::Dotool` -> `DotoolTypeInserter` (`"dotool"`);
   - `InserterBackend::Ydotool` -> `YdotoolTypeInserter` (`"ydotool"`);
   - `InserterBackend::Auto` -> usa `inserter::detect_inserter_kind(&cfg.dotool_client_bin, &cfg.ydotool_client_bin)`:
     - `Some("dotool")` -> `DotoolTypeInserter`;
     - `Some("ydotool")` -> `YdotoolTypeInserter`;
     - `None` -> errore chiaro su stderr indicando che né `dotoolc` né `ydotool` sono disponibili nel `PATH`.
2. Loggare all'avvio quale inserter è stato selezionato (`inserter={name}`).
3. Passare `&*inserter` alle funzioni `handle_segment_transcribed` e `handle_transcription_result`.
4. Verificare con `cargo check`, `cargo check --no-default-features`, `cargo test` e `cargo build --release`.
