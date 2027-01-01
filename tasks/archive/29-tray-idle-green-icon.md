# Task 29 - Tray icon verde in stato `Idle` (pronta)

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `src/tray.rs`
- **Obiettivo:** Rendere più intuitiva la barra di sistema cambiando lo sfondo dello stato `Idle` (pronta) da arancione a **verde `#43A047`**, mantenendo `Recording` rosso (`#E53935`), `Transcribing` blu (`#1E88E5`) e l'icona app `assets/ubuntu-speaker.svg` arancione (`#F57C00`).
- **Verifica:** `cargo test tray::tests` (8/8 verdi), `cargo build --release`, installato e riavviato.
