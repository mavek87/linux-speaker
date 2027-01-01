# Task 30 - Refactoring incrementale KISS/DRY e pulizia documentazione

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `src/main.rs`, `src/config.rs`, `src/vad.rs`, `src/audio.rs`, `src/transcribe.rs`, `src/hotkey.rs`, `README.md`, `AGENTS.md`, `AGENTS-KANBAN.md`, `AGENTS-ORCHESTRATOR.md`, `agents-workers.md` (rimossi `ROADMAP.md` e `MVP_SPEC.md`)
- **Interventi applicati e testati singolarmente:**
  - `src/main.rs`: estratta funzione `transition(&mut sm, &tray_handle, event, reason)`.
  - `src/config.rs`: estratti helper `check_range<T>`, `parse_field<T>` e `parse_path_field`.
  - `src/vad.rs`: costante `STOP_THRESHOLD_FALLBACK_RATIO = 0.6`, unico `segment: Vec<(Vec<i16>, f32)>` al posto dei due `Vec` paralleli, rimosso `#![allow(dead_code)]`.
  - `src/audio.rs`: estratto helper `common_pw_record_args`.
  - `src/transcribe.rs`: `use std::path::PathBuf;` spostato in cima, semplificato `build_args`.
  - `src/hotkey.rs`: rimosso wrapper dead code `is_event_file_name`.
  - Docs: eliminati `ROADMAP.md` e `MVP_SPEC.md`, aggiornato `README.md` allo stato reale del progetto (`TinyASR`, `AutoFlush`, `config.toml`, `scripts/install.sh`).
- **Verifica:** `cargo check` e `cargo check --no-default-features` (0 warning), `cargo test` (98/98 verdi), `cargo build --release`.
