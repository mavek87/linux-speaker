# ADR 0002: TinyASR as the default STT backend with parakeet-cli fallback

- **Status:** Accepted
- **Date:** 2026-12-31

## Context
The initial MVP used `parakeet-cli` on CPU (`-ng -t 8 -np`, model `ggml-parakeet-tdt-0.6b-v3-q8_0.bin`, ~638 MB): 0 MB VRAM, ~0.51 s on a short sentence (0.30 s load + 0.20 s inference), ~2.93 s on a 46.5 s monologue.
The POC in [poc-tinyasr.md](../poc-tinyasr.md) later compared `dkaraush/tinyasr` (pure Rust, Apache-2.0, `en-es-it-pt.tzf` pack ~36 MB + `silero_vad.onnx` ~2.2 MB) with `parakeet-cli`.

## Decision
- Isolate each STT engine behind the `Transcriber` trait (`transcribe(wav_path) -> Result<String, String>`).
- Adopt **`TinyASR`** as the default backend (Cargo feature `tinyasr` enabled by default, disableable with `--no-default-features`) with **`tinylid`** for automatic per-segment language detection (`tinyasr_lang = "auto"` by default, or fixed `it`/`en`/`es`/`pt`).
- Use **batch mode on `AutoFlush` segments** instead of `Event::Partial` streaming (which rewrote text in 54%-71% of cases and would have required fragile backspaces through `dotoolc`).
- Keep **`parakeet-cli`** as a fallback selectable via `stt_backend = "parakeet"` in `~/.config/linux-speaker/config.toml`.
- Apply a conservative filter (`is_spurious_vocalization` in `src/transcribe.rs`) to discard isolated cough/laugh/hesitation vocalizations (`"Aaa"`, `"Ahah"`, `"Ehm"`, `"Uh"`) without losing real short words.

## Measured results on `mavek-pc`
- `TinyASR`: ~40-300 ms inference per segment, ~70-120 MB RAM, **0 MB VRAM**.
- `parakeet-cli`: ~500-1200 ms per segment, 0 MB RAM at idle, **0 MB VRAM**.

## Evaluated alternatives
- *`whisper-server` + `ggml-large-v3-turbo-q5_0.bin` (GPU):* ~570-825 MB VRAM occupied and a persistent server to manage.
- *`libparakeet.so` (warm model in RAM):* ~700-900 MB RAM and C/FFI bindings to maintain against `whisper.cpp` ABI.
- *`faster-whisper` (Python):* Python/cuDNN dependency and higher latency than `whisper.cpp`.
