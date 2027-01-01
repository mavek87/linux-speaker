# Task 27 - `TinyASR` default + fix refresh tray GNOME su transizioni rapide

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `src/config.rs`, `src/tray.rs`
- **Obiettivo:**
  1. Impostare `SttBackend::TinyAsr` come default (con fallback automatico a `Parakeet` con `--no-default-features`).
  2. Risolvere il race visivo di GNOME `ubuntu-appindicators` che lasciava la tray icon bloccata in blu sulle transizioni lampo `Transcribing -> Idle` (~34 ms con `TinyASR`).
- **Soluzione:**
  - `SttBackend::default()` condizionato alla feature `tinyasr`.
  - In `TrayHandle::update_state(AppState::Idle)`: secondo refresh `NewIcon` dopo 150 ms protetto da `refresh_gen` atomico e `refresh_nonce` su un byte invisibile (`alpha = 0`) dell'angolo inferiore destro.
- **Verifica:** `cargo check`, `cargo test tray::tests` (8/8 verdi), `cargo build --release`, installato e verificato live.
