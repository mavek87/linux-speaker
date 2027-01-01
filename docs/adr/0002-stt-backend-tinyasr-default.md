# ADR 0002: Backend STT TinyASR di default con fallback parakeet-cli

- **Stato:** Accettata
- **Data:** 2026-12-31

## Contesto
L'MVP iniziale utilizzava `parakeet-cli` su CPU (`-ng -t 8 -np`, modello `ggml-parakeet-tdt-0.6b-v3-q8_0.bin`, ~638 MB): 0 MB VRAM, ~0,51 s su frase breve (0,30 s load + 0,20 s inferenza), ~2,93 s su monologo di 46,5 s.
Successivamente il POC in [poc-tinyasr.md](../poc-tinyasr.md) ha confrontato `dkaraush/tinyasr` (Rust puro, Apache-2.0, pack `en-es-it-pt.tzf` ~36 MB + `silero_vad.onnx` ~2,2 MB) con `parakeet-cli`.

## Decisione
- Isolare ogni motore STT dietro il trait `Transcriber` (`transcribe(wav_path) -> Result<String, String>`).
- Adottare **`TinyASR`** come backend di default (feature Cargo `tinyasr` attiva di default, disattivabile con `--no-default-features`) con **`tinylid`** per il rilevamento automatico della lingua per segmento (`tinyasr_lang = "auto"` di default, oppure `it`/`en`/`es`/`pt` fissi).
- Usare la modalita' **batch sui segmenti `AutoFlush`** invece dello streaming `Event::Partial` (che riscriveva il testo nel 54%-71% dei casi e avrebbe richiesto backspace fragili su `dotoolc`).
- Mantenere **`parakeet-cli`** come fallback selezionabile via `stt_backend = "parakeet"` in `~/.config/linux-speaker/config.toml`.
- Applicare un filtro conservativo (`is_spurious_vocalization` in `src/transcribe.rs`) per scartare vocalizzazioni isolate da tosse/risate/esitazioni (`"Aaa"`, `"Ahah"`, `"Ehm"`, `"Uh"`) senza perdere parole brevi reali.

## Esito misurato su `mavek-pc`
- `TinyASR`: ~40-300 ms di inferenza per segmento, ~70-120 MB RAM, **0 MB VRAM**.
- `parakeet-cli`: ~500-1200 ms per segmento, 0 MB RAM da fermo, **0 MB VRAM**.

## Alternative valutate
- *`whisper-server` + `ggml-large-v3-turbo-q5_0.bin` (GPU):* ~570-825 MB VRAM occupati e server persistente da gestire.
- *`libparakeet.so` (modello caldo in RAM):* ~700-900 MB RAM e binding C/FFI da mantenere contro ABI di `whisper.cpp`.
- *`faster-whisper` (Python):* dipendenza Python/cuDNN e latenza superiore a `whisper.cpp`.
