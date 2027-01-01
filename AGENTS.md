# AGENTS.md - linux-speaker

Regole specifiche di questo repository per qualsiasi agente AI (le regole generali di orchestrazione e workflow vivono fuori dal repo, in `agent-regia`).

## Contesto
- Mini-app nativa **Rust** per Linux (Wayland/X11 + PipeWire, testata su Ubuntu GNOME).
- Dettatura vocale locale multilingua (IT/EN/ES/PT) su CPU (**0 MB VRAM**): backend di default **`TinyASR`** (`feature = "tinyasr"`) con **`tinylid`**, fallback **`parakeet-cli`**.
- Panoramica e setup: [README.md](README.md).
- Decisioni architetturali: [docs/adr/](docs/adr/).

## Vincoli tecnici del progetto
- **Mai** hardcodare `/dev/input/eventX`: usare sempre la discovery dinamica da `/dev/input` + `/sys/class/input`.
- Evita `unwrap()` / `panic!` sui path di runtime previsti (hardware, file, processi esterni); ritorna `Result<_, String>` con contesto chiaro.
- Log su stderr (`eprintln!`).
- Usa trait piccoli e chiari (`Transcriber`, `TextInserter`) per mantenere intercambiabili backend STT e inserter.
- Separa sempre la logica pura (config, state machine, VAD, arg builder, parsing) dal glue OS/hardware (`pw-record`, `dotoolc`, `ydotool`, `evdev`, D-Bus).
- Niente dipendenze Cargo non richieste dal task corrente.

## Verifica obbligatoria
Prima di chiudere una modifica:
```bash
cargo check
cargo check --no-default-features
cargo test
```
- Per modifiche isolate a un singolo modulo, durante il lavoro usa `cargo test <modulo>::tests`.
- I test unitari **non** devono aprire il microfono reale, `/dev/input`, `dotoolc`, `ydotool` o eseguire `parakeet-cli`.

## Stile documentazione
- Lingua: italiano.
- Niente trattini Unicode (`–` / `—`): usa punteggiatura standard o solo ASCII `-`.
