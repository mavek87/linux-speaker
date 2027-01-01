# ADR 0001: Native Rust architecture with a 0 MB VRAM constraint

- **Status:** Accepted
- **Date:** 2026-12-31

## Context
`linux-speaker` is a Linux mini-app for local voice dictation (Wayland/X11 + PipeWire, tested on Ubuntu GNOME) that must coexist on the same system with local GPU workloads (`llama.cpp` / `llama-router` on 6 GB VRAM) without causing memory conflicts or OOM.

## Decision
- Develop the application as a minimal native **Rust** binary (`linux-speaker`), with low RAM usage, instant startup, and zero external runtimes (no JVM, no Python venv).
- Keep STT inference strictly on **CPU** (**0 MB VRAM** at all times, both idle and during transcription).
- Limit the user interface to a **tray icon** and a **global hotkey**, with no complex configuration UI.

## Rejected alternatives
- *Extend VoskDemo (Java/JavaFX):* ~250 MB of JVM always in RAM and a larger codebase.
- *Python prototype:* more fragile venv/GTK/AppIndicator dependencies.
