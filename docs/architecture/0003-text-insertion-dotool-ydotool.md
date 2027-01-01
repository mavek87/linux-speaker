# ADR 0003: Text insertion via dotoolc/ydotool with auto-detection

- **Status:** Accepted
- **Date:** 2026-12-31

## Context
Transcribed text must be inserted into the active application (editor, browser, terminal) on Wayland and X11 without touching the user's clipboard and without having to distinguish `Ctrl+V` from `Ctrl+Shift+V` in terminals.

## Decision
- Isolate insertion behind the `TextInserter` trait.
- Support **`dotoolc type`** (primary choice, verified with Italian accents `è à ò ù`, punctuation and `/`) and **`ydotool`** as a compatible alternative.
- Use `inserter_backend = "auto"` as the default: automatically detects `dotoolc` and falls back to `ydotool` if absent (forceable with `"dotool"` or `"ydotool"` in `config.toml`).
- Add a trailing space after each inserted text to separate consecutive dictations.

## Documented alternatives
- *`wl-copy` + `Ctrl+V`:* instant on long texts but overwrites the clipboard and requires `Ctrl+Shift+V` in terminals.
- *`wl-copy` + `Ctrl+V` with clipboard restore:* more complex, and the terminal special case remains.
