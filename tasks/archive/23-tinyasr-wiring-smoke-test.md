# Task 23 - Wiring `TinyAsrTranscriber` in `src/main.rs` + smoke test comparativo

## Obiettivo
Collegare la selezione del backend STT (`SttBackend::Parakeet` | `SttBackend::TinyAsr`) in `src/main.rs`, verificare `cargo check`/`cargo test`/`cargo build --release` con e senza feature `tinyasr`, ed eseguire lo smoke test reale su `mavek-pc` (inclusa la verifica del filtro tosse del Task 19).

## Perimetro (file consentiti)
- **Solo:** `src/main.rs`, `DECISIONS.md`, `ROADMAP.md`
- Non modificare `src/vad.rs`, `src/audio.rs`, `src/inserter.rs`, `src/tray.rs`, `src/hotkey.rs`, `Cargo.toml` né `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 19**, **Task 20**, **Task 21** e **Task 22** completati.

## Requisiti
1. **Factory pulita in `src/main.rs` (`build_transcriber(cfg: &Config) -> Result<Arc<dyn Transcriber>, String>`):**
   - `SttBackend::Parakeet` -> `ParakeetCliTranscriber` (comportamento identico ad oggi).
   - `SttBackend::TinyAsr`:
     - con `#[cfg(feature = "tinyasr")]`: inizializza `TinyAsrTranscriber::new(&cfg.tinyasr_model_path, &cfg.tinyasr_vad_path, cfg.tinyasr_lang.clone())?`;
     - con `#[cfg(not(feature = "tinyasr"))]`: ritorna errore chiaro indicando di compilare con la feature `tinyasr`.
   - Logga all'avvio quale backend STT è attivo (`backend={:?}`).
2. **Smoke test su `mavek-pc`:**
   - Scaricare i modelli con `./scripts/download-tinyasr-models.sh`.
   - Provare `stt_backend = "tinyasr"` in `~/.config/ubuntu-speaker/config.toml` con dettatura reale `AutoFlush` (frasi IT+EN, monologo, colpo di tosse -> niente `"Aaa"`/`"Ahah"`, `nvidia-smi` -> 0 MB VRAM).
   - Verificare che `stt_backend = "parakeet"` continui a funzionare invariato.
3. **Documentazione:**
   - Aggiornare `DECISIONS.md` (sezione 9) e spuntare `Backend TinyASR` in `ROADMAP.md`.

## Verifica
```bash
cargo check
cargo check --no-default-features
cargo test
cargo build --release
```
