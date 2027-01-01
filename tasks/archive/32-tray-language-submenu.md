# Task 32 - Sottomenu tray `Lingua` con cambio a caldo e persistenza TOML

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `src/config.rs`, `src/state.rs`, `src/transcribe.rs`, `src/tinyasr_backend.rs`, `src/tray.rs`, `src/main.rs`
- **Obiettivo:** consentire il cambio rapido della lingua dalla tray icon (`Auto`, `Italiano`, `English`, `Español`) senza riavviare l'app, salvando la scelta in `~/.config/ubuntu-speaker/config.toml`. Il sottomenu non viene mostrato quando il backend attivo è `Parakeet`.
- **Soluzione:**
  - `RadioGroup` in `Submenu` `"Lingua: <label>"` su `ksni` (`lang_menu_enabled = cfg!(feature = "tinyasr") && cfg.stt_backend == SttBackend::TinyAsr`).
  - `Transcriber::set_language` (no-op di default) + implementazione hot-switch su `TinyAsrTranscriber` (`RwLock<String>` + lazy-load `tinylid.bin` via `Mutex<Option<LidModel>>`).
  - `set_config_key_in_toml` e `save_tinyasr_lang` in `src/config.rs` per aggiornare solo `tinyasr_lang` preservando il resto del file.
- **Verifica:** `cargo check`, `cargo check --no-default-features` (0 warning), `cargo test` (**113/113 verdi**, inclusi `set_config_key_in_toml_*`, `language_menu_label_e_opzioni`, `menu_lingua_presente_solo_se_abilitato`), installato e riavviato.
