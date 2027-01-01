# Task 31 - Riconnessione automatica hotkey dopo sleep tastiera wireless

- **Stato:** Fatto (2026-12-31)
- **File toccati:** `src/hotkey.rs`
- **Problema:** dopo uno sleep prolungato della tastiera wireless `Logitech K800`, `/dev/input/event19` veniva ricreato e il thread hotkey non lo riagganciava più (e usciva definitivamente se la lista diventava vuota).
- **Soluzione (KISS/YAGNI):**
  - Rimosso il `return` definitivo su `keyboards.is_empty()`.
  - Zero scansioni a regime: riscansiona `/dev/input` ogni 2 s solo dopo una disconnessione (`needs_rescan = true`), tramite `discover_keyboards_excluding` per non riaprire device già attivi.
- **Verifica:** `cargo check` (0 warning), `cargo test hotkey::tests` (6/6 verdi), `cargo build --release`, installato e riavviato.
