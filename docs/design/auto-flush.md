# Design - Auto-flush on pauses (VAD / RMS)

Design document produced by Task 10 (`grill-me` closed with the user).
Guiding principles: **KISS, YAGNI, DRY, SoC**, **0 MB VRAM**, **0 MB RAM at idle**, **zero new Cargo dependencies**, full TDD testability with synthetic audio.

## 1. Goal
Allow `linux-speaker` to transcribe and insert text into the active field **while the user speaks**, auto-flushing on natural pauses (~0.9 s), while maintaining:
- full backwards compatibility with the current `Batch` mode as a configurable fallback;
- on-demand `parakeet-cli` on CPU (`-ng -t 8 -np`, 0 MB VRAM, 0 MB RAM at idle);
- all parameters easily editable from an external file (`~/.config/linux-speaker/config.toml`) for tuning without recompiling.

## 2. Summary of decisions (`grill-me`)

| # | Area | Decision |
|---|---|---|
| 1 | Operating mode | `AutoFlush` as default + `Batch` kept as fallback in `Config` |
| 2 | STT engine | On-demand `parakeet-cli` (no `libparakeet.so` at this stage) |
| 3 | Continuous audio capture | `pw-record --raw --rate=16000 --channels=1 --format=s16 -` on `stdout` + 44-byte WAV encoder in pure Rust |
| 4 | Flush pause | Default `900 ms`, configurable from an external file (`config.toml`) |
| 5 | Voice activity detection (VAD) | RMS on `20 ms` frames with adaptive `noise_floor` (EMA) + hysteresis (dual threshold), with config overrides |
| 6 | Segment limits and padding | `min_speech_ms = 400`, `pre_roll_ms = 300`, `post_roll_ms = 250`, `max_segment_ms = 20000` with **smart cut** at the minimum-energy point in the last ~2 s |
| 7 | Concurrency and tray | Bounded FIFO queue + single STT worker; tray stays `Recording` while the microphone is open, switches to `Transcribing` on stop until the queue drains, then `Idle` |
| 8 | Punctuation and spaces | Light sanitization (`trim`, internal whitespace collapsed to 1, discard segments with no alphanumeric characters); capitalization left to Parakeet |
| 9 | Config and diagnostics | Pure zero-dep parser for `~/.config/linux-speaker/config.toml` + `vad_debug` flag to log RMS/thresholds to stderr during tuning |

## 3. External configuration (`config.toml`)

Path: `$XDG_CONFIG_HOME/linux-speaker/config.toml` (fallback `$HOME/.config/linux-speaker/config.toml`).
If the file does not exist, the app starts with `Config::default()`. If a line is malformed or out of range, it prints a clear warning to `stderr` and keeps the default value for that field.

### Proposed structs in `src/config.rs`
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationMode {
    AutoFlush,
    Batch,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VadConfig {
    /// Duration of a single analyzed PCM frame (ms). Default: 20.
    pub frame_ms: u32,
    /// Continuous silence required to flush the segment (ms). Default: 900.
    pub silence_flush_ms: u32,
    /// Minimum active voice duration to accept a segment (ms). Default: 400.
    pub min_speech_ms: u32,
    /// Maximum duration of a segment before forced cut (ms). Default: 20000.
    pub max_segment_ms: u32,
    /// Final window within which to look for the minimum energy at forced cut (ms). Default: 2000.
    pub smart_cut_window_ms: u32,
    /// Audio kept before the voice trigger to avoid cutting the first consonant (ms). Default: 300.
    pub pre_roll_ms: u32,
    /// Silence tail kept after voice ends to avoid truncating the last syllable (ms). Default: 250.
    pub post_roll_ms: u32,
    /// Absolute minimum RMS threshold (0.0..=1.0) to consider a frame as voice. Default: 0.012.
    pub min_speech_rms: f32,
    /// Enables adaptive background noise estimation. Default: true.
    pub adaptive_vad: bool,
    /// EMA factor (0.0..=1.0) to update noise_floor during silence. Default: 0.05.
    pub noise_floor_alpha: f32,
    /// Multiplier on noise_floor to open voice (high hysteresis). Default: 2.5.
    pub start_snr_ratio: f32,
    /// Multiplier on noise_floor to keep voice open (low hysteresis). Default: 1.6.
    pub stop_snr_ratio: f32,
    /// Maximum capacity of the FIFO queue between capture and STT worker. Default: 8.
    pub max_queue_segments: usize,
    /// If true, periodically prints RMS, noise_floor and VAD state to stderr for tuning. Default: false.
    pub vad_debug: bool,
}
```

### `config.toml` file format (flat zero-dependency parser)
Supported syntax: blank lines, `# ...` comments, `key = value` pairs (with strings optionally quoted with `"`). No mandatory nested sections (any `[vad]` headers are tolerated and ignored).

```toml
# ~/.config/linux-speaker/config.toml (all fields are optional)
mode = "auto_flush"          # "auto_flush" | "batch"
silence_flush_ms = 900
min_speech_ms = 400
max_segment_ms = 20000
smart_cut_window_ms = 2000
pre_roll_ms = 300
post_roll_ms = 250
min_speech_rms = 0.012
adaptive_vad = true
noise_floor_alpha = 0.05
start_snr_ratio = 2.5
stop_snr_ratio = 1.6
max_queue_segments = 8
vad_debug = false
```

### Validation rules in `config.rs`
- `frame_ms`: in `10..=100` (must divide `sample_rate` cleanly, default `20 ms` = `320` samples at `16000 Hz`).
- `stop_snr_ratio <= start_snr_ratio` (if violated, restore defaults and log a warning).
- `min_speech_ms < max_segment_ms`.
- `smart_cut_window_ms <= max_segment_ms / 2`.
- `min_speech_rms` in `0.0001..=0.5`, `noise_floor_alpha` in `0.001..=0.5`.
- `max_queue_segments >= 1`.

## 4. Architecture and data flow (SoC)

```text
                       [AutoFlush mode]
  pw-record --raw --rate=16000 --channels=1 --format=s16 -
                             | (PCM i16 LE stdout, 20 ms frames)
                             v
            +----------------------------------+
            | Capture Thread + VadSegmenter    |
            | (src/audio.rs + src/vad.rs)      |
            +----------------------------------+
                             | ready segment (Vec<i16>)
                             | -> write_wav_pcm16(/tmp/linux-speaker-seg-<seq>.wav)
                             v
            +----------------------------------+
            | Bounded FIFO queue (sync_channel) |  (order guaranteed)
            +----------------------------------+
                             |
                             v
            +----------------------------------+
            | Single STT Worker                |
            | ParakeetCliTranscriber           |
            | -> sanitize_segment_text()       |
            | -> removes segment WAV file      |
            +----------------------------------+
                             | AppEvent::SegmentTranscribed(Result<Option<String>, String>)
                             | (or AppEvent::SessionDrained at end of queue)
                             v
            +----------------------------------+
            | Main Event Loop (src/main.rs)    |
            | -> DotoolTypeInserter::insert()  |
            | -> updates StateMachine + Tray   |
            +----------------------------------+
```

### Auto-flush session lifecycle
1. **`Idle` + `ToggleRequested` (`Scroll Lock`):**
   - Starts `StreamingAudioRecorder` + Capture/VAD thread + single STT worker on the session FIFO queue.
   - State -> `Recording`, tray -> `Recording`.
2. **During `Recording`:**
   - Whenever `VadSegmenter` closes a segment, the Capture thread writes `/tmp/linux-speaker-seg-<session>-<seq>.wav` and sends it to the FIFO queue.
   - If the queue is full (`TrySendError::Full`), the most recent segment waits or is reported on `stderr` (KISS choice: blocking `send()` only if moderate backpressure is needed; better `try_send` with drop + warning only in the extreme case of 8 segments queued, i.e. > 1 minute of speech not yet transcribed, so the audio thread does not accumulate latency on PipeWire).
   - The STT worker transcribes one segment at a time in strict FIFO order, applies `sanitize_segment_text`, removes the segment's temporary WAV, and sends the text to the main loop.
   - The main loop calls `inserter.insert(&text)`. The tray stays **`Recording`**.
3. **`Recording` + `ToggleRequested` (2nd `Scroll Lock` press):**
   - Signals stop to the Capture thread (`StreamingAudioRecorder` receives `SIGINT`, closes the stream).
   - The Capture thread calls `vad.finish()`: if there is a valid residual segment (`speech_ms >= min_speech_ms`), it writes and enqueues it in the FIFO, then closes the FIFO `Sender`.
   - State -> `Transcribing`, tray -> `Transcribing`.
   - The STT worker finishes draining any remaining queued segments and, when the FIFO channel closes (`RecvError`), sends `AppEvent::TranscriptionFinished(Ok(String::new()))` (or a dedicated `SessionDrained` event).
   - The main loop sets state and tray back to **`Idle`**.
4. **`QuitRequested` (`Ctrl+C`, `SIGTERM`, `Quit` menu):**
   - Immediately interrupts capture and worker, cleans up any residual `/tmp/linux-speaker-seg-*.wav` files from the current session, and exits cleanly.

### `Batch` mode backwards compatibility
When `cfg.mode == DictationMode::Batch`, `src/main.rs` uses exactly the current path (`AudioRecorder` + `spawn_transcription_worker`), unchanged.

## 5. Specification of the pure `src/vad.rs` module

No I/O, no threads, no OS calls: only math and a state machine over `&[i16]` slices.

### 5.1 RMS calculation
```rust
pub fn compute_rms(samples: &[i16]) -> f32
```
- If `samples.is_empty()` return `0.0`.
- Normalize each sample as `s as f32 / 32768.0`, compute `sqrt(sum_sq / samples.len() as f32)`.

### 5.2 `noise_floor` estimation and hysteresis thresholds
- Initially, `noise_floor` is initialized from the first frame (clamped to `<= min_speech_rms` to prevent speaking right at millisecond 0 from artificially raising the background noise).
- In the `Silence` state, each frame updates `noise_floor = (1.0 - alpha) * noise_floor + alpha * rms`.
- Effective thresholds:
  - If `adaptive_vad == true`:
    - `start_th = (noise_floor * start_snr_ratio).max(min_speech_rms)`
    - `stop_th = (noise_floor * stop_snr_ratio).max(min_speech_rms * 0.6)`
  - If `adaptive_vad == false`:
    - `start_th = min_speech_rms`
    - `stop_th = min_speech_rms * 0.6`

### 5.3 `VadSegmenter` state machine
Public API:
```rust
pub struct VadSegmenter { ... }

impl VadSegmenter {
    pub fn new(config: VadConfig, sample_rate: u32) -> Self;
    /// Feeds a PCM frame (expected length: frame_samples).
    /// Returns Some(Vec<i16>) when a segment is ready for transcription.
    pub fn push_frame(&mut self, frame: &[i16]) -> Option<Vec<i16>>;
    /// Closes the session and returns any valid residual segment.
    pub fn finish(&mut self) -> Option<Vec<i16>>;
    /// Lightweight telemetry for vad_debug.
    pub fn debug_snapshot(&self) -> VadDebugInfo;
}
```

Internal states:
1. **`Silence`:**
   - Keeps a circular ring buffer of the last `pre_roll_frames` frames (`VecDeque<Vec<i16>>`).
   - Updates `noise_floor`.
   - If `rms >= start_th`:
     - Transitions to `Speaking`.
     - Flushes `pre_roll` into the current segment buffer (`segment_frames`) and appends the current frame.
     - `speech_frames = 1`, `trailing_silence_frames = 0`.
2. **`Speaking`:**
   - Appends the frame to `segment_frames` and records its `rms` in `segment_rms`.
   - If `rms < stop_th`:
     - Transitions to `TrailingSilence` (`trailing_silence_frames = 1`).
   - Otherwise:
     - `speech_frames += 1`.
   - Maximum limit check (`segment_frames.len() >= max_segment_frames`):
     - Performs **smart cut**: finds the index `cut_idx` with minimum RMS within the final window `[len - smart_cut_window_frames .. len]`.
     - If `cut_idx` leaves at least `min_speech_frames` in the first piece, emits `segment_frames[..=cut_idx]` (flattened into `Vec<i16>`) and keeps `segment_frames[cut_idx + 1..]` as the start of the new segment (recomputing `speech_frames` on the remainder).
     - Otherwise emits the whole buffer and returns to `Silence`.
3. **`TrailingSilence`:**
   - Appends the frame to `segment_frames` and `segment_rms`.
   - If `rms >= start_th`:
     - Voice resumed -> back to `Speaking`, resets `trailing_silence_frames`, `speech_frames += 1`.
   - Otherwise:
     - `trailing_silence_frames += 1`.
     - If `trailing_silence_frames >= silence_flush_frames`:
       - If `speech_frames >= min_speech_frames`:
         - Removes excess silence frames beyond `post_roll_frames` (keeps only `min(trailing_silence_frames, post_roll_frames)` frames after the last voice frame).
         - Emits the segment (`Vec<i16>`), resets the buffer, and returns to `Silence`.
       - Otherwise (short noise / cough):
         - Discards the buffer and returns to `Silence`.
     - Still checks `max_segment_frames` as in `Speaking`.
4. **`finish()`:**
   - If in `Speaking` or `TrailingSilence` and `speech_frames >= min_speech_frames`:
     - Truncates any trailing silence beyond `post_roll_frames` and emits the segment.
   - Otherwise returns `None`.

## 6. Streaming audio capture and WAV encoder (`src/audio.rs`)

- **Pure logic (DRY and testable):**
  - `pub fn build_pw_record_raw_args(sample_rate: u32) -> Vec<String>`:
    `["--raw", "--rate=16000", "--channels=1", "--format=s16", "-"]`.
  - `pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8>`:
    builds a canonical 44-byte RIFF/WAVE header (PCM format `1`, `1` channel, `16` bits/sample, byte rate `sample_rate * 2`) + little-endian `i16` samples.
  - `pub fn write_wav_pcm16(path: &Path, samples: &[i16], sample_rate: u32) -> Result<(), String>`.
- **Thin OS wrapper:**
  - `StreamingAudioRecorder`: starts `pw-record` with `stdout(Stdio::piped())`, `stderr(Stdio::inherit())`.
  - Method `read_frame(&mut self, buf: &mut [i16]) -> Result<bool, String>`: reads exactly `buf.len() * 2` bytes from `stdout` (`read_exact`), converting LE bytes to `i16`. Returns `Ok(false)` on clean EOF (`UnexpectedEof` at end of stream).
  - `stop()` / `Drop`: sends `SIGINT` (reusing `send_sigint`) and calls `wait()` on the child process.

## 7. Segment text sanitization (`src/transcribe.rs`)

Pure function `pub fn sanitize_segment_text(raw: &str) -> Option<String>`:
1. Applies `clean_transcript(raw)`.
2. Replaces whitespace sequences (spaces, `\n`, `\t`, `\r`) with a single `' '` space and calls `trim()`.
3. If the resulting string is empty or contains no alphanumeric character (`!s.chars().any(|c| c.is_alphanumeric())`), returns `None` (avoids typing isolated `.` or `,`).
4. Otherwise returns `Some(s)`. Never alters capitalization or internal punctuation.

## 8. TDD strategy (synthetic in-memory audio)

All unit tests run with `cargo test` without microphone, PipeWire, `/dev/input`, `parakeet-cli`, or `dotoolc`:
- **`config::tests`:** `AutoFlush` + `VadConfig` defaults, full and partial valid TOML parsing, comments and blank lines, unknown keys ignored with fallback, out-of-range values corrected to default, missing file -> defaults without error.
- **`vad::tests`:**
  - `compute_rms` on silence (0.0), known square/sine wave, empty slice.
  - Silence signal -> no segment emitted.
  - Short noise (< `min_speech_ms`, e.g. 200 ms) -> discarded.
  - Speech (1 s) + pause (1 s) -> emits 1 segment with `pre_roll` included at the start and tail truncated to `post_roll` at the end.
  - Short micro-pause (300 ms < 900 ms) in the middle of a sentence -> does NOT split the segment.
  - Adaptation to constant background noise (e.g. RMS 0.015): `noise_floor` converges and does not trigger until louder voice arrives (`> 2.5x`).
  - `adaptive_vad = false` mode: uses fixed `min_speech_rms` threshold.
  - Continuous monologue beyond `max_segment_ms` with a micro-valley of energy in the last 2 s -> smart cut splits exactly at the valley and preserves the remainder in the next segment.
  - `finish()` with ongoing speech -> emits the residual segment; `finish()` on silence or too-short speech -> `None`.
- **`audio::tests`:** `build_pw_record_raw_args`, verification of the 44-byte WAV header (`RIFF`, `WAVE`, `fmt `, `data`, chunk length, sample rate, LE samples) from `encode_wav_pcm16`, `write_wav_pcm16` + `validate_wav` round-trip.
- **`transcribe::tests`:** `sanitize_segment_text` on double spaces/newlines, punctuation only (`"."`, `"..."`, `","`), whitespace only, normal sentences with IT accents and EN terms (`Docker`, `GitHub`).
- **`state::tests` and `main::tests`:** transitions in `AutoFlush` mode (segment transcribed during `Recording` keeps `Recording` state; stop drains into `Transcribing` -> `Idle`), FIFO ordering with `FakeTranscriber` and `FakeInserter`.

## 9. Breakdown into atomic tasks (Kanban proposal)

The files touched are disjoint in tasks 11, 13 and 14, allowing parallel execution before merging in Task 15.

| ID | Title | Files touched | Depends on | Suggested worker | Verification |
|---|---|---|---|---|---|
| **11** | `AutoFlush`/`VadConfig` config + zero-dep `config.toml` parser | `src/config.rs` | - | **Local Qwen4** *(or DeepSeek V4.1 Flash)* | `cargo check && cargo test config::tests` |
| **12** | Pure module `src/vad.rs` (adaptive RMS, hysteresis, pre/post-roll, smart cut) | `src/vad.rs` (+ `mod vad;` or tested via lib/main) | 11 | **Gemini Helium** | `cargo check && cargo test vad::tests` |
| **13** | Streaming PCM `pw-record --raw` + 44-byte WAV encoder | `src/audio.rs` | - | **DeepSeek V4.1 Flash** | `cargo check && cargo test audio::tests` |
| **14** | Segment text sanitization (`sanitize_segment_text`) | `src/transcribe.rs` | - | **Local Qwen4** | `cargo check && cargo test transcribe::tests` |
| **15** | `AutoFlush` pipeline integration (FIFO queue, STT worker, tray, shutdown) | `src/state.rs`, `src/main.rs` | 11, 12, 13, 14 | **Gemini Neon** | `cargo check && cargo test` |
| **16** | Real smoke test on `mavek-pc` + `config.toml` tuning + docs | `docs/architecture/` | 15 | **DeepSeek V4.1 Flash** *(with user testing)* | Real continuous dictation test + `0 MB VRAM` |

> **Note for Task 12 in parallel:** to compile `src/vad.rs` without touching `src/main.rs` before Task 15, the orchestrator can add a single `mod vad;` line to `src/main.rs` when opening Task 12, or delegate the module declaration to Task 12 and state it explicitly in the task card.
