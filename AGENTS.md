# AGENTS.md - linux-speaker

Repository-specific rules for any AI agent (the general orchestration and workflow rules live outside the repository, in `agent-regia`).

## Context
- Native **Rust** mini-app for Linux (Wayland/X11 + PipeWire, tested on Ubuntu GNOME).
- Local multilingual voice dictation (IT/EN/ES/PT) on CPU (**0 MB VRAM**): default backend **`TinyASR`** (`feature = "tinyasr"`) with **`tinylid`**, fallback **`parakeet-cli`**.
- Overview and setup: [README.md](README.md).
- Architectural decisions: [docs/architecture/](docs/architecture/).

## Project technical constraints
- **Never** hardcode `/dev/input/eventX`: always use dynamic discovery from `/dev/input` + `/sys/class/input`.
- Avoid `unwrap()` / `panic!` on expected runtime paths (hardware, files, external processes); return `Result<_, String>` with clear context.
- Log to stderr (`eprintln!`).
- Use small, clear traits (`Transcriber`, `TextInserter`) to keep STT backends and inserters interchangeable.
- Always separate pure logic (config, state machine, VAD, arg builder, parsing) from OS/hardware glue (`pw-record`, `dotoolc`, `ydotool`, `evdev`, D-Bus).
- No Cargo dependencies not required by the current task.

## Mandatory verification
Before closing a change:
```bash
cargo check
cargo check --no-default-features
cargo test
```
- For changes isolated to a single module, use `cargo test <module>::tests` while working.
- Unit tests **must not** open the real microphone, `/dev/input`, `dotoolc`, `ydotool`, or run `parakeet-cli`.

## Documentation style
- Language: English.
- No Unicode dashes (en dash / em dash): use standard punctuation or ASCII `-` only.
