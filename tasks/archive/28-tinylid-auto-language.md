# Task 28 - Rilevamento automatico lingua con `tinylid.bin` (`tinyasr_lang = "auto"`)

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `scripts/download-tinyasr-models.sh`, `src/config.rs`, `src/tinyasr_backend.rs`, `src/main.rs`
- **Obiettivo:** Rendere `TinyASR` multilingua automatico per segmento (`it`, `en`, `es`, `pt`) senza dover impostare una lingua fissa in `config.toml`, mantenendo la possibilità di forzarne una manualmente.
- **Soluzione:**
  - Aggiunto download/decompressione di `tinylid.bin.gz` -> `tinylid.bin` nello script modelli.
  - Default `tinyasr_lang = "auto"` e nuovo campo `tinyasr_lid_path` in `Config`.
  - Integrazione `tinyasr::lid::Model` in `TinyAsrTranscriber::resolve_lang` usando `models.langs()` con log di diagnostica e fallback a `"it"`.
- **Verifica:** `cargo check`, `cargo check --no-default-features`, `cargo test` (98/98 verdi), test reale IT+EN+ES+PT superato.
