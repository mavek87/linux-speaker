# linux-speaker

Native **Rust** mini-app for Linux (Wayland/X11 + PipeWire, tested on Ubuntu GNOME) for local multilingual voice dictation (**IT / EN / ES / PT**) with **0 MB VRAM**.

By default it uses **`TinyASR`** (`dkaraush/tinyasr`, pure Rust on CPU) + **`tinylid`** (automatic per-segment language detection) inside the **`AutoFlush`** pause-based pipeline. It keeps **`parakeet-cli`** and **`Batch`** mode as configurable fallbacks.

## Current status
- **Build and tests:** `cargo check` (0 warnings), `cargo check --no-default-features` (0 warnings), `cargo test` (116/116 passing), `cargo build --release` OK.
- **Insertion:** `dotoolc` / `ydotool` with auto-detection (`inserter_backend = "auto"`).
- **Tray:** `ksni` `StatusNotifierItem` (green = ready, red = recording, blue = transcribing) + `Language` submenu (only with `TinyASR`).
- **Hotkey:** `Scroll Lock` (code `70`) with automatic reconnection after keyboard sleep.

## Main features
- **Dynamic global hotkey** (`evdev`, default `Scroll Lock`, code `70`): no static `/dev/input/eventX` configuration.
- **`StatusNotifierItem` (`ksni`) tray icon** with a white `S` and 3 states: **green** (ready), **red** (recording), **blue** (transcribing).
- **Auto-flush on pauses (`AutoFlush`, default):** transcribes and inserts text while you keep speaking via `pw-record --raw`, adaptive RMS VAD with hysteresis, and an ordered FIFO queue.
- **Universal insertion:** `dotoolc type` / `ydotool` with auto-detection (works in editors, browsers and terminals without touching the clipboard).
- **Spurious vocalization filter:** discards isolated cough/laugh/hesitation sounds (`"Aaa"`, `"Ahah"`, `"Ehm"`, `"Uh"`).
- **Zero accumulated audio files:** temporary WAVs in `/tmp/` are removed right after each transcription and on shutdown.

## System prerequisites
- Rust (`rustc` + `cargo`, tested with `1.101.0`)
- `pipewire` (`pw-record`)
- `dotool` with the `dotoold` daemon running (or `ydotool`)
- User in the `input` group (`groups | grep input`)
- On GNOME: `ubuntu-appindicators` extension for the tray icon

## Quick install (default `TinyASR`)
```bash
# 1. Download the TinyASR models (~38 MB compressed -> ~/.local/share/linux-speaker/models/)
./scripts/download-tinyasr-models.sh

# 2. Build in release mode and install the binary, SVG icon and desktop launcher in ~/.local/
./scripts/install.sh --build

# 3. Run
linux-speaker
```
To remove the binary, icon and launcher (leaving the config untouched):
```bash
./scripts/install.sh --uninstall
```

## Configuration (`~/.config/linux-speaker/config.toml`)
All fields are optional; if the file is missing, the defaults are used. Example:
```toml
stt_backend = "tinyasr"     # "tinyasr" (default) | "parakeet"
tinyasr_lang = "auto"       # "auto" (default, tinylid) | "it" | "en" | "es" | "pt"
inserter_backend = "auto"   # "auto" (default: dotoolc -> ydotool) | "dotool" | "ydotool"
mode = "auto_flush"         # "auto_flush" (default) | "batch"

# VAD tuning (recommended values on mavek-pc)
min_speech_rms = 0.006
silence_flush_ms = 1000
pre_roll_ms = 450
post_roll_ms = 450
vad_debug = false
```

## `parakeet-cli` fallback (optional)
Build `parakeet-cli` from `whisper.cpp v1.9.6` (CPU only) and download `ggml-parakeet-tdt-0.6b-v3-q8_0.bin` (~638 MB), then set `stt_backend = "parakeet"` in `config.toml`.
To build without `tinyasr`:
```bash
cargo build --release --no-default-features
```

## Tests
```bash
cargo check
cargo check --no-default-features
cargo test
```

## Documentation
- [docs/architecture/](docs/architecture/) - Architectural decisions (ADRs)
- [docs/design/auto-flush.md](docs/design/auto-flush.md) - `AutoFlush` / VAD pipeline design
- [docs/poc/tinyasr.md](docs/poc/tinyasr.md) - `TinyASR` vs `parakeet-cli` POC and comparative benchmark
- [AGENTS.md](AGENTS.md) - Repository-specific rules for AI agents
