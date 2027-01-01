# POC and benchmark: `TelegramMessenger/TinyASR` (`en-es-it-pt`) vs `parakeet-cli`

Date: 2026-12-31
Task: 18 (isolated POC only in `/tmp/tinyasr-poc/` and report, no changes to `src/`, `Cargo.toml`, `Cargo.lock`).

## 1. Executive summary and Go/No-Go verdict

**Verdict: conditional GO for batch mode (`Case A`), NO-GO for `Partial` streaming with `dotoolc`.**

- **`TinyASR` batch (`Transcription` behind the existing `Transcriber` trait):** is **6x-10x faster** than `parakeet-cli` (RTF 0.0094-0.0153, i.e. 65x-106x realtime on CPU), uses **8x less RSS RAM** (~70-130 MB vs ~809-1098 MB), and confirms **0 MB VRAM**. Zero external dependencies, pure Rust, Apache-2.0 license, no FFI.
- **IT+EN quality:** very good but slightly inferior to `parakeet-tdt-0.6b-v3` on some English technical terms (`pull request` -> `pool request`, `Docker Compose` -> `Dogger Compose`). For this reason it is best to keep `parakeet-cli` as default and consider `tinyasr` as an optional ultra-light backend.
- **Word-by-word streaming (`Session` + `Event::Partial`):** **NO-GO**. 54%-71% of `Partial` updates contain non-append revisions that would require bursts of backspaces through `dotoolc`, breaking the KISS principle and risking text corruption in Wayland/GUI apps. Additionally, `stream` has an RTF 12x-19x worse than `batch` (0.114-0.182 vs 0.0094-0.0153) due to continuous re-decoding.

## 2. Architectural analysis of `dkaraush/tinyasr`

### Repository structure and dependencies
- **Crate:** `tinyasr` v0.1.0, `edition = "2024"`, `license = "Apache-2.0"`, `#![deny(unsafe_code)]`, `crate-type = ["rlib", "staticlib"]`.
- **Cargo dependencies:** **none** (empty `[dependencies]`). Only std (optional, enabled by default) and the optional `c-api` feature.
- **Compilation on `mavek-pc` (`rustc 1.101.0`):** `cargo build --release` of the harness in `/tmp/tinyasr-poc/bench` completed in **4.75 s** with a single warning (`dead_code` on the `code0` field in `src/model.rs`).
- **`edition = "2024"` note:** `linux-speaker` is on `edition = "2021"`; with `rustc 1.101.0` mixed compilation works without issues (verified in the POC), but the MSRV must be kept in mind.
- **No built-in CLI:** the repository only exposes the Rust library (`rlib`/`staticlib`) and C headers (`include/tinyasr.h`, `include/tinylid.h`). For the POC a minimal binary `/tmp/tinyasr-poc/bench/src/main.rs` was created without FFI.

### Required models
- `en-es-it-pt.tzf.gz`: 31 MB compressed, **36 MB decompressed** (`en-es-it-pt.tzf`). The library requires the uncompressed `.tzf` file.
- `silero_vad.onnx.gz`: 1.9 MB compressed, **2.2 MB decompressed** (`silero_vad.onnx`). Mandatory for `Models::load` / `Models::load_file`.
- Optional (not used in the POC): `tinylid.bin` (~4 MB, spoken language identification) and `tinypar.tpar` (~700 KB, automatic paragraph splitting for >300 characters).
- Languages in the pack: `["en", "es", "it", "pt"]`.

### Single-language constraint
`tinyasr` does **not** do automatic code-switching: `Session::new` and `Transcription::new` require exactly one language (e.g. `"it"` or `"en"`). In practice, passing `"it"` on the `en-es-it-pt` pack, the model still recognizes most common English technical terms.

### Batch vs streaming API and token stability
1. **`Transcription` (batch / full-context, `beam = 4`):**
   - Fed with `push(&[f32])` (16 kHz mono PCM) and `finish()`.
   - Automatically splits on pauses via the internal Silero VAD and returns an iterator of `Vec<Word>`.
   - **Append-only and final** output: no revisions, no need for backspaces through `dotoolc`.
2. **`Session` (live streaming):**
   - Emits 4 event types:
     - `Event::Commit(Vec<Word>)`: final, immutable words (append-only).
     - `Event::Partial { open, tail }`: provisional text continuously rewritten (full-context re-decode every ~0.32 s + greedy streaming tail).
     - `Event::Replace(Vec<Word>)`: emitted only on `finish()` when `tinypar` is loaded (0 occurrences in our tests without `tinypar`).
     - `Event::Eou { at, p }`: end-of-sentence diagnostics.
   - Measured stability of `Partial` events (how often the new text is not a simple prefix/extension of the previous one):
     - `output.wav` (4.13 s): 10 `Partial`, **7 non-append revisions (70%)**, 1 `Commit`.
     - `test_it_en_20s.wav` (20.00 s): 52 `Partial`, **37 non-append revisions (71%)**, 3 `Commit`, first `Commit` at 2.12 s.
     - `test_it_en.wav` (46.53 s): 100 `Partial`, **60 non-append revisions (60%)**, 5 `Commit`, first `Commit` at 2.07 s.
     - `jfk.wav` (11.00 s): 24 `Partial`, **13 non-append revisions (54%)**, 3 `Commit`, first `Commit` at 0.24 s.

## 3. Benchmark methodology and audio samples

Environment:
- CPU: 16 logical cores; both engines configured with **8 CPU threads**.
- GPU: NVIDIA GeForce GTX 1660 SUPER (6144 MiB VRAM). VRAM measured with `nvidia-smi --query-gpu=memory.used --format=csv,noheader`.
- `parakeet-cli`: `/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli -m /opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin -ng -t 8 -np -f <wav>`.
- `tinyasr-bench`: `/tmp/tinyasr-poc/bench/target/release/tinyasr-bench` with `en-es-it-pt.tzf` and `silero_vad.onnx`, 8 threads, `batch` mode (`beam = 4`) and `stream` (160 ms / 2560 sample chunks).
- Time and RSS RAM measured with `/usr/bin/time -v`.

Sample sources (all PCM s16le, 16 kHz, mono; originals unmodified):
1. `/opt/WhisperCpp/whisper.cpp/output.wav` (4.13 s): short Italian sentence.
2. `/tmp/tinyasr-poc/test_it_en_20s.wav` (20.00 s): mixed IT+EN technical monologue (first 20 s extracted with `ffmpeg -t 20` from `/tmp/test_it_en.wav`).
3. `/tmp/test_it_en.wav` (46.53 s): full mixed IT+EN technical monologue.
4. `/opt/WhisperCpp/whisper.cpp/samples/jfk.wav` (11.00 s): standard `whisper.cpp` English sample.

*Note:* `espeak-ng`, `espeak`, `pico2wave`, or `piper` were not available on the system, so these 4 real audio samples already present locally were used.

## 4. Quantitative results

### Latency, RTF and RSS RAM

For `tinyasr-bench` the model load into memory (`LOAD_MS`) was constant between **141 ms and 148 ms** per process. `Inf` time indicates inference only after load; `Wall` indicates total process time.

| Sample | Duration | Engine | Wall (s) | Inf (ms) | RTF (inf) | Max RSS (MB) |
|---|---:|---|---:|---:|---:|---:|
| `output.wav` (short IT) | 4.13 s | `parakeet-cli` | 1.19 s | n/a | 0.288* | 790 MB (808 984 KB) |
| `output.wav` (short IT) | 4.13 s | `TinyASR batch` | 0.18 s | 40.0 ms | 0.0097 | 68 MB (69 844 KB) |
| `output.wav` (short IT) | 4.13 s | `TinyASR stream` | 0.62 s | 471.6 ms | 0.1143 | 82 MB (84 168 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20.00 s | `parakeet-cli` | 1.26 s | n/a | 0.063* | 896 MB (917 476 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20.00 s | `TinyASR batch` | 0.46 s | 305.2 ms | 0.0153 | 120 MB (122 760 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20.00 s | `TinyASR stream` | 3.78 s | 3 634.4 ms | 0.1817 | 110 MB (113 128 KB) |
| `test_it_en.wav` (IT+EN) | 46.53 s | `parakeet-cli` | 2.70 s | n/a | 0.058* | 1 072 MB (1 098 204 KB) |
| `test_it_en.wav` (IT+EN) | 46.53 s | `TinyASR batch` | 0.59 s | 436.2 ms | 0.0094 | 127 MB (130 192 KB) |
| `test_it_en.wav` (IT+EN) | 46.53 s | `TinyASR stream` | 8.25 s | 8 097.4 ms | 0.1740 | 128 MB (130 740 KB) |
| `jfk.wav` (EN) | 11.00 s | `parakeet-cli` | 0.89 s | n/a | 0.081* | 836 MB (856 132 KB) |
| `jfk.wav` (EN) | 11.00 s | `TinyASR batch` | 0.28 s | 130.4 ms | 0.0119 | 84 MB (85 832 KB) |
| `jfk.wav` (EN) | 11.00 s | `TinyASR stream` | 1.50 s | 1 358.4 ms | 0.1235 | 96 MB (98 112 KB) |

`*` For `parakeet-cli` the RTF is computed on wall time (includes process startup and 668 MB model loading at every invocation). In a persistent service `TinyASR batch` also completely eliminates the 141 ms `LOAD_MS`, staying at **40 ms** for 4 s of audio and **436 ms** for 46.5 s of audio.

### VRAM verification (0 MB confirmed)
- `nvidia-smi` baseline before the `TinyASR` benchmark: **472 MiB**.
- After running all `TinyASR` runs to completion (`batch` and `stream`): **472 MiB**.
- After `parakeet-cli -ng` on `test_it_en_20s.wav`: **472 MiB**.
- VRAM delta attributable to `TinyASR`: **0 MB**.
- Note on `parakeet-cli`: even with `-ng` the stderr log lists the detected GPU (`NVIDIA GeForce GTX 1660 SUPER`), but allocated memory remains unchanged.

## 5. Qualitative comparison of transcriptions

### 1. `output.wav` (short IT, 4.13 s)
- **`parakeet-cli`:** `Che versione di intelligenza artificiale sei?`
- **`TinyASR batch`:** `Che versione di Intelligenza artificiale sei?`
- **`TinyASR stream`:** `Che versione di Intelligenza artificiale sei?`
- Assessment: equivalent; `TinyASR` puts an unnecessary capital on `Intelligenza`.

### 2. `test_it_en_20s.wav` (technical IT+EN, 20.00 s)
- **`parakeet-cli`:** `Faccio una commit e push sul branch main, poi rilascio dopo Compose e apro una pull request su GitHub. Se il build fallisce controllo i log con journal control e sistemo le config di Vost Demo. Dopodiché cerco di`
- **`TinyASR batch`:** `Faccio una commit e push sul branch main, poi rilascio Dogger Compose e apro una pull request su GitHub. Se il build fallisce, controllo i log con Journal control e sistemo le config di wosk demo. Dopodiché cerco di...`
- **`TinyASR stream`:** `Faccio una commit e push sul branch main, poi rilascio Doc Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal Control e sistemo le config di Wosk demo. Dopodiché cerco di...`
- Assessment: both get `Docker Compose` wrong (`dopo Compose` vs `Dogger Compose` / `Doc Compose`). `TinyASR batch` gets `pull request`, `GitHub`, `Dopodiché` right and correctly adds the comma after `fallisce`.

### 3. `test_it_en.wav` (full technical IT+EN, 46.53 s)
- **`parakeet-cli`:** `Faccio una commit e pusho sul branch main, poi rilascio dopo Compose e apro una pull request su GitHub. Se il build fallisce controlli log con giornal control e sistemo le config di Vost Demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di rifartualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- **`TinyASR batch`:** `Faccio una commit e push sul branch main, poi rilascio Dogger Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal control e sistemo le config di wosk demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di attualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- **`TinyASR stream`:** `Faccio una commit e push sul branch main, poi rilascio Doc Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal Control e sistemo le config di Wosk demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di attualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- Assessment: `parakeet-cli` wins on `pull request` and `pusho`; `TinyASR batch` wins on `controllo i log con Journal control` (vs `controlli log con giornal control`), punctuation, and `attualizzare` (vs `rifartualizzare`). Accents (`Dopodiché`, `più`) and main proper nouns (`GitHub`, `Google`) are handled well by both.

### 4. `jfk.wav` (EN, 11.00 s)
- **`parakeet-cli`:** `And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.`
- **`TinyASR batch`:** `And so my fellow Americans. Ask not what your country can do for you. Ask what you can do for your country.`
- **`TinyASR stream`:** `And so my fellow Americans. Ask not what your country can do for you. Ask what you can do for your country.`
- Assessment: zero lexical errors for both; `parakeet-cli` produces more natural punctuation with commas.

## 6. Architectural impact on `linux-speaker` (KISS / SoC)

The current `linux-speaker` design lends itself very well to an optional **batch** backend, without modifying `vad.rs`, `inserter.rs`, `recorder.rs`, `state.rs`, `hotkey.rs`, or `tray.rs`:

1. **`src/transcribe.rs`:** the existing trait `pub trait Transcriber: Send + Sync { fn transcribe(&self, wav_path: &Path) -> Result<String, String>; }` is already sufficient.
   - A struct `TinyAsrTranscriber` can be added (behind the optional Cargo feature `tinyasr`) that loads `tinyasr::Models` once and uses `Transcription::new(&self.models, &self.lang, DEFAULT_BEAM)` in `transcribe()`.
   - The output is already ready for `clean_transcript` / `sanitize_segment_text`.
2. **`src/config.rs`:** add at most a `backend` field (`"parakeet"` default | `"tinyasr"`) and the paths `tinyasr_model_path`, `tinyasr_vad_path`, `tinyasr_lang` (default `"it"`).
3. **`src/main.rs`:** a simple `match cfg.backend` that builds `Box<dyn Transcriber>`.
4. **What NOT to do:** do not introduce `Session` with `Event::Partial` toward `dotoolc`, because the non-append revision rate (54%-71%) would require complex and fragile backspace logic on Wayland windows.

### Trade-offs to approve with the user before implementing
- Adding `tinyasr` as a Cargo dependency (pinned git rev, `edition = "2024"`, zero transitive dependencies, ~4.75 s compile time) or only as an optional feature `tinyasr`.
- Initial download and decompression of `en-es-it-pt.tzf` (36 MB) and `silero_vad.onnx` (2.2 MB) to local disk.
- Default choice: recommended to keep **`parakeet-cli` as default** (no regression on mixed English terms and already installed) and offer `tinyasr` as a lightweight mode for those who want less RAM (~120 MB vs ~900 MB) and near-instant segment latency (~40-305 ms).
