# ADR 0004: Dynamic evdev keyboard discovery and minimal tray icon

- **Status:** Accepted
- **Date:** 2026-12-31

## Context
`/dev/input/eventX` paths change at boot, on hotplug, and after wireless keyboard sleep. Virtual devices created by `dotool`/`ydotool`/`uinput` must also be ignored.

## Decision
- **Never** store or hardcode `/dev/input/eventX`: perform dynamic discovery from `/dev/input` + `/sys/class/input/*/device/{name,capabilities/key}`, excluding virtual devices (`ydotool`, `dotool`, `uinput`, `virtual`).
- Handle automatic reconnection on keyboard device error/sleep.
- Global hotkey in **toggle** mode (default `Scroll Lock`, code `70`, configurable in `config.toml`).
- User feedback provided by a **`StatusNotifierItem` (`ksni`) tray icon** with 3 states (`Idle` green, `Recording` red, `Transcribing` blue) and a minimal menu (`Start/Stop`, `Language` only with `TinyASR`, `Quit`).
- No persistent audio files: temporary WAVs in `/tmp/` are removed right after each transcription and on shutdown (`SIGINT`/`SIGTERM`).
