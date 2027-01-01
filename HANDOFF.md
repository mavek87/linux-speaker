# HANDOFF - linux-speaker

Ultimo aggiornamento: 2026-12-31
Conversazione di origine: `6db80fb6-1160-4569-ae8c-1d65ec167f7d` (chiusa con `/clear`)

## 1. Stato attuale del progetto
- Mini-app nativa **Rust** per dettatura vocale locale su Linux (Wayland/X11 + PipeWire, GNOME/KDE, **0 MB VRAM**).
- Backend STT di default: **`TinyASR`** (`feature = "tinyasr"`) con **`tinylid`** (language auto-detect); fallback **`parakeet-cli`**.
- Inserimento testo: **`dotool`** e **`ydotool`** con autodetection configurabile.
- **Rinomina completata:** progetto rinominato da `ubuntu-speaker` a `linux-speaker` su 16 file attivi, config/modelli migrati, compilato, installato e avviato in `/home/mavek/.local/bin/linux-speaker` (PID registrato nell'ultima sessione: `391912`, log `/tmp/linux-speaker.log`).
- **Cartella spostata:** `/home/mavek/Documenti/workspace/rust/ubuntu-speaker` -> `/home/mavek/Documenti/workspace/rust/linux-speaker`.
- **Task 01-32 completati e archiviati** in `tasks/archive/` (inclusi AutoFlush VAD, fix isteresi `TrailingSilence`, tuning `silence_flush_ms`, install script/desktop launcher, filtro vocalizzi/tosse, `ydotool`, `tinylid`, tray icon verde idle, refactoring, reconnect hotkey dopo sleep, sottomenu lingua nella tray).
- **Ultima verifica pre-spostamento:** `cargo check` (0 warning), `cargo check --no-default-features` (0 warning), `cargo test` (**113/113 passati**), `cargo build --release` OK, `./scripts/install.sh` OK.

## 2. Pulizia gia' eseguita per GitHub
- **Create le ADR in `docs/adr/`** estraendo le decisioni attive da `DECISIONS.md`:
  - `docs/adr/0001-rust-and-zero-vram.md`
  - `docs/adr/0002-stt-backend-tinyasr-default.md`
  - `docs/adr/0003-text-insertion-dotool-ydotool.md`
  - `docs/adr/0004-dynamic-evdev-hotkey-and-tray.md`
- **Aggiornati i file di ingresso:**
  - `README.md`: aggiunta sezione *Stato attuale*, rimossi riferimenti ai file eliminati, aggiunto link a `docs/adr/`.
  - `AGENTS.md`: snellito ai soli vincoli tecnici del repository Rust (aggiornato a `TinyASR` + `tinylid` di default).
- **Rimossi i file interni obsoleti** (sostituiti da Git + `agent-regia` + GitHub Issues):
  - `STATE.md`
  - `AGENTS-KANBAN.md`
  - `AGENTS-ORCHESTRATOR.md`
  - `agents-workers.md`
  - `DECISIONS.md`
- **Mantenuti:** `docs/design-auto-flush.md`, `docs/poc-tinyasr.md`, `tasks/archive/` (da migrare come storico in GitHub Issues quando il repo verra' creato).

## 3. Dettagli tecnici / note lasciate aperte
- **Tuning reale validato durante lo smoke test AutoFlush:** `silence_flush_ms` provato a 650, 600, 500 ms (preferenza finale intorno a 600 ms per bilanciare reattivita' e frasi IT/EN/ES). `TrailingSilence` in `src/vad.rs` corretto per tornare `Speaking` su `rms >= stop_th`.
- **Riferimenti storici residui trovati dopo la rinomina/pulizia:**
  - `Cargo.toml`: il campo `description` cita ancora `parakeet-cli` e `Ubuntu`.
  - `docs/design-auto-flush.md` (riga ~282): riferimento storico a `DECISIONS.md` / `ROADMAP.md`.
  - `.idea/ubuntu-speaker.iml`: file IDE con vecchio nome (verificare se `.idea/` e' ignorato in `.gitignore`).
- **Da ricordare prima di ogni modifica:** eseguire sempre `cargo check`, `cargo check --no-default-features` e `cargo test`.

## 4. Prossimi passi
1. **Ri-verifica rapida nella nuova cartella:** eseguire `cargo check`, `cargo check --no-default-features` e `cargo test` in `/home/mavek/Documenti/workspace/rust/linux-speaker`.
2. **Piccoli cleanup pre-commit:** aggiornare `description` in `Cargo.toml` e rimuovere/aggiornare il vecchio riferimento in `docs/design-auto-flush.md`.
3. **Inizializzazione Git / GitHub:** `git init`, verificare `.gitignore` (`target/`, `.idea/`, ecc.), primo commit e creazione del repository remoto `linux-speaker`.
4. **Migrazione storico task:** importare `tasks/archive/` come GitHub Issues usando il workflow di `agent-regia` (`domains/software/github-workflow.md`), poi decidere se rimuovere `tasks/archive/` dal repo.
5. **Test reale su `agent-regia`:** collegare le skill di `agent-regia` in `~/.agents/skills/` e gestire da li' i prossimi task/issue di `linux-speaker`.
