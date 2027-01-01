//! linux-speaker: main orchestrator.
//!
//! Wires single-instance lock, hotkey listener (`evdev`), tray icon (`ksni`),
//! audio recording (`pw-record`), transcription (`TinyASR`/`tinylid` or
//! `parakeet-cli` fallback), text insertion (`dotoolc`/`ydotool`) and
//! clean shutdown on `SIGINT`/`SIGTERM`.

mod audio;
mod config;
mod hotkey;
mod inserter;
mod state;
#[cfg(feature = "tinyasr")]
mod tinyasr_backend;
mod transcribe;
mod tray;
mod vad;

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use audio::{AudioRecorder, StreamingAudioRecorder, StreamingStopHandle};
use config::{Config, DictationMode, InserterBackend, SttBackend};
use inserter::{DotoolTypeInserter, TextInserter, YdotoolTypeInserter};
use state::{AppEvent, AppState, StateMachine};
use transcribe::{ParakeetCliTranscriber, Transcriber};
use tray::TrayHandle;
use vad::VadSegmenter;

const LOCK_FILE_PATH: &str = "/tmp/linux-speaker.lock";
const SIGNAL_POLL_INTERVAL: Duration = Duration::from_millis(50);
const VAD_DEBUG_LOG_INTERVAL: Duration = Duration::from_millis(300);

const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;

static SIGNAL_QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

extern "C" fn handle_termination_signal(_sig: i32) {
    // Lock-free async-signal-safe operation: the watcher thread forwards the event on the channel.
    SIGNAL_QUIT_REQUESTED.store(true, Ordering::SeqCst);
}

/// Exclusive file lock to ensure a single active application instance.
struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    fn acquire(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("failed to open lock file {}: {e}", path.display()))?;

        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(format!(
                "another instance of linux-speaker is already running (lock busy: {})",
                path.display()
            )),
            Err(TryLockError::Error(e)) => Err(format!(
                "error while acquiring lock {}: {e}",
                path.display()
            )),
        }
    }
}

/// Registers POSIX handlers for `SIGINT` and `SIGTERM` and starts a lightweight watcher thread
/// that forwards `AppEvent::QuitRequested` on the main channel.
fn spawn_signal_watcher(
    tx: mpsc::Sender<AppEvent>,
    stop_flag: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<()>, String> {
    SIGNAL_QUIT_REQUESTED.store(false, Ordering::SeqCst);

    // SAFETY: `handle_termination_signal` only performs a lock-free atomic store,
    // so it meets POSIX async-signal-safe requirements.
    unsafe {
        signal(SIGINT, handle_termination_signal);
        signal(SIGTERM, handle_termination_signal);
    }

    thread::Builder::new()
        .name("linux-speaker-signal".to_string())
        .spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                if SIGNAL_QUIT_REQUESTED.swap(false, Ordering::SeqCst) {
                    eprintln!("[main] termination signal received, starting shutdown");
                    stop_flag.store(true, Ordering::Relaxed);
                    let _ = tx.send(AppEvent::QuitRequested);
                    return;
                }
                thread::sleep(SIGNAL_POLL_INTERVAL);
            }
        })
        .map_err(|e| format!("failed to start signal watcher thread: {e}"))
}

/// Removes the temporary WAV file in best-effort mode.
fn remove_temp_wav(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        if err.kind() != ErrorKind::NotFound {
            eprintln!(
                "[main] failed to remove temporary WAV {}: {err}",
                path.display()
            );
        }
    }
}

fn session_wav_prefix(pid: u32) -> String {
    format!("linux-speaker-seg-{pid}-")
}

/// Removes any leftover temporary segment WAV files from this process.
fn cleanup_session_wavs(pid: u32) {
    let prefix = session_wav_prefix(pid);
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(name_str) = name.to_str() {
            if name_str.starts_with(&prefix) && name_str.ends_with(".wav") {
                remove_temp_wav(&entry.path());
            }
        }
    }
}

/// Builds the temporary WAV path for a single AutoFlush segment.
fn segment_wav_path(pid: u32, session_id: u64, seq: u64) -> PathBuf {
    std::env::temp_dir().join(format!("{}{session_id}-{seq}.wav", session_wav_prefix(pid)))
}

/// Writes a PCM16 segment to a temporary WAV and enqueues it in the FIFO (non-blocking).
fn enqueue_segment(
    samples: &[i16],
    sample_rate: u32,
    pid: u32,
    session_id: u64,
    seq: u64,
    seg_tx: &mpsc::SyncSender<PathBuf>,
) {
    let wav_path = segment_wav_path(pid, session_id, seq);
    if let Err(err) = audio::write_wav_pcm16(&wav_path, samples, sample_rate) {
        eprintln!("[vad] failed to write segment #{seq}: {err}");
        return;
    }

    match seg_tx.try_send(wav_path.clone()) {
        Ok(()) => {
            let duration_ms = (samples.len() as u64 * 1000) / (sample_rate.max(1) as u64);
            eprintln!(
                "[vad] segment #{seq} queued ({duration_ms} ms -> {})",
                wav_path.display()
            );
        }
        Err(mpsc::TrySendError::Full(_)) => {
            eprintln!("[vad] FIFO queue full, segment #{seq} dropped to avoid blocking PipeWire");
            remove_temp_wav(&wav_path);
        }
        Err(mpsc::TrySendError::Disconnected(_)) => {
            remove_temp_wav(&wav_path);
        }
    }
}

/// Loop of the single FIFO STT worker: guarantees strict transcription order and WAV removal.
fn run_fifo_stt_worker(
    transcriber: Arc<dyn Transcriber>,
    seg_rx: mpsc::Receiver<PathBuf>,
    event_tx: mpsc::Sender<AppEvent>,
    abort_flag: Arc<AtomicBool>,
) {
    while let Ok(wav_path) = seg_rx.recv() {
        if abort_flag.load(Ordering::Relaxed) {
            remove_temp_wav(&wav_path);
            continue;
        }

        let started = Instant::now();
        let raw_result = transcriber.transcribe(&wav_path);
        let elapsed_ms = started.elapsed().as_millis();
        remove_temp_wav(&wav_path);

        let mapped = match raw_result {
            Ok(raw) => {
                let sanitized = transcribe::sanitize_segment_text(&raw);
                match &sanitized {
                    Some(text) => eprintln!(
                        "[stt-fifo] segment transcribed in {elapsed_ms} ms ({} chars)",
                        text.chars().count()
                    ),
                    None => eprintln!(
                        "[stt-fifo] empty/isolated-punctuation segment discarded ({elapsed_ms} ms)"
                    ),
                }
                Ok(sanitized)
            }
            Err(err) => {
                eprintln!("[stt-fifo] transcription error after {elapsed_ms} ms: {err}");
                Err(err)
            }
        };

        if let Err(err) = event_tx.send(AppEvent::SegmentTranscribed(mapped)) {
            eprintln!("[stt-fifo] event channel closed, segment discarded: {err}");
            return;
        }
    }

    if !abort_flag.load(Ordering::Relaxed) {
        let _ = event_tx.send(AppEvent::TranscriptionFinished(Ok(String::new())));
    }
}

/// Handles the transcribed text of a single AutoFlush segment.
fn handle_segment_transcribed(result: Result<Option<String>, String>, inserter: &dyn TextInserter) {
    match result {
        Ok(Some(text)) => {
            eprintln!(
                "[main] inserting segment ({} chars)",
                text.chars().count()
            );
            if let Err(err) = inserter.insert(&text) {
                eprintln!("[main] segment insertion failed: {err}");
            }
        }
        Ok(None) => {}
        Err(err) => {
            eprintln!("[main] segment transcription failed: {err}");
        }
    }
}

/// Active session in `AutoFlush` mode (capture/VAD thread + single FIFO STT worker).
struct AutoFlushSession {
    abort_flag: Arc<AtomicBool>,
    audio_stop: StreamingStopHandle,
    capture_handle: Option<thread::JoinHandle<()>>,
    worker_handle: Option<thread::JoinHandle<()>>,
}

impl AutoFlushSession {
    fn start(
        cfg: &Config,
        session_id: u64,
        transcriber: Arc<dyn Transcriber>,
        event_tx: mpsc::Sender<AppEvent>,
    ) -> Result<Self, String> {
        let mut recorder = StreamingAudioRecorder::start(cfg.sample_rate)?;
        let audio_stop = recorder
            .stop_handle()
            .ok_or_else(|| "failed to get pw-record stop handle".to_string())?;

        let (seg_tx, seg_rx) = mpsc::sync_channel::<PathBuf>(cfg.vad.max_queue_segments);
        let abort_flag = Arc::new(AtomicBool::new(false));

        let worker_abort = Arc::clone(&abort_flag);
        let worker_tx = event_tx.clone();
        let worker_handle = thread::Builder::new()
            .name("linux-speaker-stt-fifo".to_string())
            .spawn(move || {
                run_fifo_stt_worker(transcriber, seg_rx, worker_tx, worker_abort);
            })
            .map_err(|e| {
                let _ = recorder.stop();
                format!("failed to start FIFO STT worker: {e}")
            })?;

        let vad_cfg = cfg.vad.clone();
        let sample_rate = cfg.sample_rate;
        let vad_debug = cfg.vad.vad_debug;
        let capture_abort = Arc::clone(&abort_flag);
        let pid = std::process::id();

        let capture_handle = match thread::Builder::new()
            .name("linux-speaker-vad".to_string())
            .spawn(move || {
                let mut vad = VadSegmenter::new(vad_cfg, sample_rate);
                let frame_len = vad.frame_samples().max(1);
                let mut frame_buf = vec![0i16; frame_len];
                let mut seq: u64 = 0;
                let mut last_debug = Instant::now();

                loop {
                    match recorder.read_frame(&mut frame_buf) {
                        Ok(true) => {
                            if capture_abort.load(Ordering::Relaxed) {
                                break;
                            }
                            if let Some(segment) = vad.push_frame(&frame_buf) {
                                seq += 1;
                                enqueue_segment(
                                    &segment,
                                    sample_rate,
                                    pid,
                                    session_id,
                                    seq,
                                    &seg_tx,
                                );
                            }
                            if vad_debug && last_debug.elapsed() >= VAD_DEBUG_LOG_INTERVAL {
                                let snap = vad.debug_snapshot();
                                eprintln!(
                                    "[vad-debug] state={:?} rms={:.4} noise={:.4} start={:.4} stop={:.4}",
                                    snap.state,
                                    snap.rms,
                                    snap.noise_floor,
                                    snap.start_threshold,
                                    snap.stop_threshold
                                );
                                last_debug = Instant::now();
                            }
                        }
                        Ok(false) => break,
                        Err(err) => {
                            eprintln!("[vad] error reading audio stream: {err}");
                            break;
                        }
                    }
                }

                if !capture_abort.load(Ordering::Relaxed) {
                    if let Some(tail) = vad.finish() {
                        seq += 1;
                        enqueue_segment(&tail, sample_rate, pid, session_id, seq, &seg_tx);
                    }
                }

                drop(seg_tx);
                if let Err(err) = recorder.stop() {
                    eprintln!("[vad] failed to stop streaming recorder: {err}");
                }
            }) {
            Ok(handle) => handle,
            Err(e) => {
                abort_flag.store(true, Ordering::SeqCst);
                let _ = audio_stop.stop();
                let _ = worker_handle.join();
                return Err(format!("failed to start capture/VAD thread: {e}"));
            }
        };

        Ok(Self {
            abort_flag,
            audio_stop,
            capture_handle: Some(capture_handle),
            worker_handle: Some(worker_handle),
        })
    }

    /// Requests orderly close: stops `pw-record`, lets the STT worker drain the queue.
    fn request_stop(&self) {
        if let Err(err) = self.audio_stop.stop() {
            eprintln!("[main] failed to send SIGINT to streaming pw-record: {err}");
        }
    }

    /// Immediate abort (shutdown/Ctrl+C): discards the queue and joins the threads.
    fn abort(&mut self) {
        self.abort_flag.store(true, Ordering::SeqCst);
        let _ = self.audio_stop.stop();
        self.join_all();
    }

    fn join_all(&mut self) {
        if let Some(handle) = self.capture_handle.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Applies a `StateMachine` transition, updates the tray icon and logs to stderr.
fn transition(
    sm: &mut StateMachine,
    tray: &Option<TrayHandle>,
    event: AppEvent,
    reason: &str,
) -> AppState {
    let next = sm.handle(event);
    sync_tray_state(tray, next);
    if reason.is_empty() {
        eprintln!("[main] state -> {next:?}");
    } else {
        eprintln!("[main] state -> {next:?} ({reason})");
    }
    next
}

/// Updates the tray icon if present.
fn sync_tray_state(tray: &Option<TrayHandle>, state: AppState) {
    if let Some(handle) = tray {
        handle.update_state(state);
    }
}

/// Handles the transcription result: inserts the text if non-empty and removes the WAV.
fn handle_transcription_result(
    result: Result<String, String>,
    inserter: &dyn TextInserter,
    wav_path: &Path,
) {
    match result {
        Ok(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                eprintln!("[main] transcription completed but empty, no text inserted");
            } else {
                eprintln!("[main] inserting text ({} chars)", trimmed.chars().count());
                if let Err(err) = inserter.insert(trimmed) {
                    eprintln!("[main] text insertion failed: {err}");
                }
            }
        }
        Err(err) => {
            eprintln!("[main] transcription failed: {err}");
        }
    }

    remove_temp_wav(wav_path);
}

/// Starts a dedicated worker thread for transcribing the WAV.
fn spawn_transcription_worker(
    transcriber: Arc<dyn Transcriber>,
    wav_path: PathBuf,
    tx: mpsc::Sender<AppEvent>,
) {
    let worker_tx = tx.clone();
    let spawn_result = thread::Builder::new()
        .name("linux-speaker-stt".to_string())
        .spawn(move || {
            let started = Instant::now();
            let result = transcriber.transcribe(&wav_path);
            let elapsed_ms = started.elapsed().as_millis();
            match &result {
                Ok(text) => eprintln!(
                    "[stt] transcription completed in {elapsed_ms} ms ({} chars)",
                    text.trim().chars().count()
                ),
                Err(err) => eprintln!("[stt] transcription error after {elapsed_ms} ms: {err}"),
            }
            if let Err(err) = worker_tx.send(AppEvent::TranscriptionFinished(result)) {
                eprintln!("[stt] event channel closed, transcription result discarded: {err}");
            }
        });

    if let Err(err) = spawn_result {
        let msg = format!("failed to start transcription worker: {err}");
        eprintln!("[main] {msg}");
        let _ = tx.send(AppEvent::TranscriptionFinished(Err(msg)));
    }
}

/// Builds the transcription backend selected by `Config`.
fn build_transcriber(cfg: &Config) -> Result<Arc<dyn Transcriber>, String> {
    match cfg.stt_backend {
        SttBackend::Parakeet => Ok(Arc::new(ParakeetCliTranscriber {
            bin_path: cfg.parakeet_bin.clone(),
            model_path: cfg.model_path.clone(),
            threads: cfg.threads,
        })),
        SttBackend::TinyAsr => {
            #[cfg(feature = "tinyasr")]
            {
                let backend = tinyasr_backend::TinyAsrTranscriber::new(
                    &cfg.tinyasr_model_path,
                    &cfg.tinyasr_vad_path,
                    Some(&cfg.tinyasr_lid_path),
                    cfg.tinyasr_lang.clone(),
                )?;
                Ok(Arc::new(backend))
            }
            #[cfg(not(feature = "tinyasr"))]
            {
                Err(
                    "backend stt_backend = \"tinyasr\" requested but binary was compiled without the 'tinyasr' feature; rebuild with `cargo build --release`"
                        .to_string(),
                )
            }
        }
    }
}

/// Builds the text insertion backend (`dotool`, `ydotool` or auto-detection in `PATH`).
fn build_inserter(cfg: &Config) -> Result<(Box<dyn TextInserter>, &'static str), String> {
    let kind = match cfg.inserter_backend {
        InserterBackend::Dotool => "dotool",
        InserterBackend::Ydotool => "ydotool",
        InserterBackend::Auto => inserter::detect_inserter_kind(
            &cfg.dotool_client_bin,
            &cfg.ydotool_client_bin,
        )
        .ok_or_else(|| {
            format!(
                "no insertion tool found in PATH (looked for '{}' and '{}'); install dotool or ydotool, or set inserter_backend in config.toml",
                cfg.dotool_client_bin.display(),
                cfg.ydotool_client_bin.display()
            )
        })?,
    };

    let inserter: Box<dyn TextInserter> = match kind {
        "dotool" => Box::new(DotoolTypeInserter {
            dotool_client_bin: cfg.dotool_client_bin.clone(),
        }),
        "ydotool" => Box::new(YdotoolTypeInserter {
            ydotool_client_bin: cfg.ydotool_client_bin.clone(),
        }),
        other => return Err(format!("unknown inserter: {other}")),
    };
    Ok((inserter, kind))
}

struct AppContext<'a> {
    cfg: &'a mut config::Config,
    config_path: Option<&'a Path>,
    transcriber: &'a Arc<dyn Transcriber>,
    inserter: &'a dyn TextInserter,
    tx: &'a mpsc::Sender<AppEvent>,
    tray_handle: &'a Option<tray::TrayHandle>,
    sm: &'a mut StateMachine,
    recorder: &'a mut AudioRecorder,
    active_session: &'a mut Option<AutoFlushSession>,
    session_counter: &'a mut u64,
    current_lang: &'a mut String,
}

fn handle_toggle(ctx: &mut AppContext<'_>) {
    match ctx.sm.state {
        AppState::Idle => match ctx.cfg.mode {
            DictationMode::AutoFlush => {
                *ctx.session_counter += 1;
                let id = *ctx.session_counter;
                match AutoFlushSession::start(ctx.cfg, id, Arc::clone(ctx.transcriber), ctx.tx.clone())
                {
                    Ok(session) => {
                        *ctx.active_session = Some(session);
                        transition(
                            ctx.sm,
                            ctx.tray_handle,
                            AppEvent::ToggleRequested,
                            &format!("AutoFlush session #{id} started"),
                        );
                    }
                    Err(err) => eprintln!("[main] failed to start AutoFlush session: {err}"),
                }
            }
            DictationMode::Batch => match ctx.recorder.start() {
                Ok(()) => {
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::ToggleRequested,
                        "batch recording started",
                    );
                }
                Err(err) => eprintln!("[main] failed to start recording: {err}"),
            },
        },
        AppState::Recording => {
            if let Some(session) = ctx.active_session.as_ref() {
                session.request_stop();
                transition(
                    ctx.sm,
                    ctx.tray_handle,
                    AppEvent::ToggleRequested,
                    "closing AutoFlush capture, draining FIFO queue",
                );
                return;
            }
            match ctx.recorder.stop() {
                Ok(wav_path) => {
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::ToggleRequested,
                        &format!("starting transcription of {}", wav_path.display()),
                    );
                    spawn_transcription_worker(
                        Arc::clone(ctx.transcriber),
                        wav_path,
                        ctx.tx.clone(),
                    );
                }
                Err(err) => {
                    eprintln!("[main] failed to stop recording/validate WAV: {err}");
                    remove_temp_wav(&ctx.cfg.audio_tmp_path);
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::SessionAborted,
                        "recovering after recording error",
                    );
                }
            }
        }
        AppState::Transcribing => {
            let _ = ctx.sm.handle(AppEvent::ToggleRequested);
            eprintln!("[main] toggle ignored while transcribing");
        }
    }
}

fn handle_segment_event(ctx: &mut AppContext<'_>, result: Result<Option<String>, String>) {
    if matches!(ctx.sm.state, AppState::Recording | AppState::Transcribing) {
        let _ = ctx.sm.handle(AppEvent::SegmentTranscribed(Ok(None)));
        handle_segment_transcribed(result, ctx.inserter);
    } else {
        eprintln!(
            "[main] SegmentTranscribed ignored in state {:?}",
            ctx.sm.state
        );
    }
}

fn handle_transcription_finished(ctx: &mut AppContext<'_>, result: Result<String, String>) {
    if ctx.active_session.is_some() {
        let aborted = ctx.sm.state == AppState::Recording;
        if let Some(mut session) = ctx.active_session.take() {
            session.join_all();
        }
        if aborted {
            eprintln!("[main] AutoFlush stream ended unexpectedly during Recording");
            transition(
                ctx.sm,
                ctx.tray_handle,
                AppEvent::SessionAborted,
                "recovering after unexpected end of AutoFlush stream",
            );
        } else {
            transition(
                ctx.sm,
                ctx.tray_handle,
                AppEvent::TranscriptionFinished(Ok(String::new())),
                "AutoFlush queue drained",
            );
        }
        return;
    }

    if ctx.sm.state != AppState::Transcribing {
        eprintln!(
            "[main] TranscriptionFinished ignored in state {:?}",
            ctx.sm.state
        );
        return;
    }
    handle_transcription_result(result, ctx.inserter, &ctx.cfg.audio_tmp_path);
    transition(
        ctx.sm,
        ctx.tray_handle,
        AppEvent::TranscriptionFinished(Ok(String::new())),
        "",
    );
}

fn handle_language_selected(ctx: &mut AppContext<'_>, lang: String) {
    match ctx.transcriber.set_language(&lang) {
        Ok(()) => {
            *ctx.current_lang = lang.clone();
            eprintln!("[main] language updated to '{lang}'");
            if let Err(err) = config::save_tinyasr_lang(ctx.config_path, &lang) {
                eprintln!("[main] failed to save tinyasr_lang: {err}");
            }
            if let Some(handle) = ctx.tray_handle {
                handle.update_language(&lang);
            }
        }
        Err(err) => {
            eprintln!("[main] language switch to '{lang}' failed: {err}");
            if let Some(handle) = ctx.tray_handle {
                handle.update_language(ctx.current_lang);
            }
        }
    }
}

fn handle_mode_selected(ctx: &mut AppContext<'_>, mode_str: String) {
    let parsed = match mode_str.to_ascii_lowercase().as_str() {
        "auto_flush" | "autoflush" => Some((DictationMode::AutoFlush, "auto_flush")),
        "batch" => Some((DictationMode::Batch, "batch")),
        _ => None,
    };
    let Some((mode, norm)) = parsed else {
        let current = match ctx.cfg.mode {
            DictationMode::AutoFlush => "auto_flush",
            DictationMode::Batch => "batch",
        };
        eprintln!("[main] unknown dictation mode '{mode_str}', restoring '{current}'");
        if let Some(handle) = ctx.tray_handle {
            handle.update_mode(current);
        }
        return;
    };

    ctx.cfg.mode = mode;
    eprintln!("[main] dictation mode updated to '{norm}' (applies on next recording)");
    if let Err(err) = config::save_config_raw(ctx.config_path, "mode", &format!("\"{norm}\"")) {
        eprintln!("[main] failed to save mode: {err}");
    }
    if let Some(handle) = ctx.tray_handle {
        handle.update_mode(norm);
    }
}

fn handle_silence_flush_selected(ctx: &mut AppContext<'_>, ms: u32) {
    if ms == 0 {
        eprintln!("[main] invalid silence_flush_ms 0, restoring tray value");
        if let Some(handle) = ctx.tray_handle {
            handle.update_silence_flush_ms(ctx.cfg.vad.silence_flush_ms);
        }
        return;
    }

    ctx.cfg.vad.silence_flush_ms = ms;
    eprintln!("[main] silence_flush_ms updated to {ms} ms (applies on next recording)");
    if let Err(err) = config::save_config_raw(ctx.config_path, "silence_flush_ms", &ms.to_string())
    {
        eprintln!("[main] failed to save silence_flush_ms: {err}");
    }
    if let Some(handle) = ctx.tray_handle {
        handle.update_silence_flush_ms(ms);
    }
}

fn handle_min_speech_rms_selected(ctx: &mut AppContext<'_>, rms: f32) {
    if !(0.0001..=0.5).contains(&rms) {
        eprintln!("[main] invalid min_speech_rms {rms:.3}, restoring tray value");
        if let Some(handle) = ctx.tray_handle {
            handle.update_min_speech_rms(ctx.cfg.vad.min_speech_rms);
        }
        return;
    }

    ctx.cfg.vad.min_speech_rms = rms;
    eprintln!("[main] min_speech_rms updated to {rms:.3} (applies on next recording)");
    if let Err(err) = config::save_config_raw(ctx.config_path, "min_speech_rms", &format!("{rms:.3}"))
    {
        eprintln!("[main] failed to save min_speech_rms: {err}");
    }
    if let Some(handle) = ctx.tray_handle {
        handle.update_min_speech_rms(rms);
    }
}

fn run() -> Result<(), String> {
    let _lock = InstanceLock::acquire(Path::new(LOCK_FILE_PATH))?;

    let config_path = config::default_config_path();
    let mut cfg = config::load_config(config_path.as_deref());
    let transcriber = build_transcriber(&cfg)?;
    let (inserter, inserter_name) = build_inserter(&cfg)?;
    eprintln!(
        "[main] linux-speaker started: backend={:?}, inserter={inserter_name}, mode={:?}, hotkey evdev={}, threads={}, silence_flush_ms={}",
        cfg.stt_backend, cfg.mode, cfg.hotkey_code, cfg.threads, cfg.vad.silence_flush_ms
    );

    let (tx, rx) = mpsc::channel::<AppEvent>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let signal_handle = spawn_signal_watcher(tx.clone(), Arc::clone(&stop_flag))?;

    let hotkey_handle =
        match hotkey::spawn_hotkey_listener(cfg.hotkey_code, tx.clone(), Arc::clone(&stop_flag)) {
            Ok(handle) => Some(handle),
            Err(err) => {
                eprintln!("[main] warning: hotkey listener not active: {err}");
                None
            }
        };

    let mut current_lang = cfg.tinyasr_lang.clone();
    let lang_menu_enabled = cfg!(feature = "tinyasr") && cfg.stt_backend == SttBackend::TinyAsr;
    let tray_handle = match tray::spawn_tray_with_settings(
        tx.clone(),
        tray::TraySettings {
            initial_lang: current_lang.clone(),
            lang_menu_enabled,
            initial_mode: match cfg.mode {
                DictationMode::AutoFlush => "auto_flush".to_string(),
                DictationMode::Batch => "batch".to_string(),
            },
            initial_silence_flush_ms: cfg.vad.silence_flush_ms,
            initial_min_speech_rms: cfg.vad.min_speech_rms,
        },
    ) {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("[main] warning: tray icon not active: {err}");
            None
        }
    };

    if hotkey_handle.is_none() && tray_handle.is_none() {
        stop_flag.store(true, Ordering::Relaxed);
        let _ = signal_handle.join();
        return Err(
            "failed to start either the hotkey listener or the tray icon; exiting".to_string(),
        );
    }

    let mut sm = StateMachine::new();
    let mut recorder = AudioRecorder::new(cfg.audio_tmp_path.clone(), cfg.sample_rate);
    let mut active_session: Option<AutoFlushSession> = None;
    let mut session_counter: u64 = 0;

    sync_tray_state(&tray_handle, sm.state);

    {
        let mut ctx = AppContext {
            cfg: &mut cfg,
            config_path: config_path.as_deref(),
            transcriber: &transcriber,
            inserter: &*inserter,
            tx: &tx,
            tray_handle: &tray_handle,
            sm: &mut sm,
            recorder: &mut recorder,
            active_session: &mut active_session,
            session_counter: &mut session_counter,
            current_lang: &mut current_lang,
        };

        while let Ok(event) = rx.recv() {
            match event {
                AppEvent::ToggleRequested => handle_toggle(&mut ctx),
                AppEvent::SegmentTranscribed(result) => handle_segment_event(&mut ctx, result),
                AppEvent::TranscriptionFinished(result) => {
                    handle_transcription_finished(&mut ctx, result)
                }
                AppEvent::SessionAborted => {
                    let _ = ctx.sm.handle(AppEvent::SessionAborted);
                }
                AppEvent::LanguageSelected(lang) => handle_language_selected(&mut ctx, lang),
                AppEvent::ModeSelected(mode) => handle_mode_selected(&mut ctx, mode),
                AppEvent::SilenceFlushSelected(ms) => handle_silence_flush_selected(&mut ctx, ms),
                AppEvent::MinSpeechRmsSelected(rms) => {
                    handle_min_speech_rms_selected(&mut ctx, rms)
                }
                AppEvent::QuitRequested => {
                    eprintln!("[main] quit requested (current state: {:?})", ctx.sm.state);
                    let _ = ctx.sm.handle(AppEvent::QuitRequested);
                    break;
                }
            }
        }
    }

    // Clean shutdown: stops threads, any active pw-record, leftover WAV and tray icon.
    stop_flag.store(true, Ordering::Relaxed);
    if let Some(mut session) = active_session.take() {
        session.abort();
    }
    drop(recorder);
    remove_temp_wav(&cfg.audio_tmp_path);
    cleanup_session_wavs(std::process::id());

    if let Some(tray) = tray_handle {
        tray.shutdown();
    }
    if let Some(handle) = hotkey_handle {
        let _ = handle.join();
    }
    let _ = signal_handle.join();

    eprintln!("[main] linux-speaker exited cleanly");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[main] error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeInserter {
        inserted: Mutex<Vec<String>>,
    }

    impl FakeInserter {
        fn new() -> Self {
            Self {
                inserted: Mutex::new(Vec::new()),
            }
        }
    }

    impl TextInserter for FakeInserter {
        fn insert(&self, text: &str) -> Result<(), String> {
            self.inserted
                .lock()
                .map_err(|_| "mutex poisoned".to_string())?
                .push(text.to_string());
            Ok(())
        }
    }

    fn unique_tmp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "linux-speaker-main-test-{}-{name}",
            std::process::id()
        ))
    }

    #[test]
    fn instance_lock_blocca_seconda_istanza_e_rilascia_al_drop() {
        let path = unique_tmp_path("single.lock");
        let _ = fs::remove_file(&path);

        let lock1 = InstanceLock::acquire(&path).expect("first acquisition should succeed");
        let err = InstanceLock::acquire(&path)
            .err()
            .expect("second acquisition should fail");
        assert!(err.contains("already running"));

        drop(lock1);

        let lock2 = InstanceLock::acquire(&path).expect("acquisition after drop should succeed");
        drop(lock2);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn handle_transcription_result_inserisce_testo_trimmato_e_rimuove_wav() {
        let wav = unique_tmp_path("ok.wav");
        fs::write(&wav, b"wav-dummy").expect("create test wav");
        let inserter = FakeInserter::new();

        handle_transcription_result(Ok("  ciao mondo  \n".to_string()), &inserter, &wav);

        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert_eq!(items.as_slice(), &["ciao mondo"]);
        assert!(!wav.exists());
    }

    #[test]
    fn handle_transcription_result_vuoto_non_inserisce_ma_rimuove_wav() {
        let wav = unique_tmp_path("empty.wav");
        fs::write(&wav, b"wav-dummy").expect("create test wav");
        let inserter = FakeInserter::new();

        handle_transcription_result(Ok("   \n\t ".to_string()), &inserter, &wav);

        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert!(items.is_empty());
        assert!(!wav.exists());
    }

    #[test]
    fn handle_transcription_result_errore_non_inserisce_ma_rimuove_wav() {
        let wav = unique_tmp_path("err.wav");
        fs::write(&wav, b"wav-dummy").expect("create test wav");
        let inserter = FakeInserter::new();

        handle_transcription_result(Err("parakeet failed".to_string()), &inserter, &wav);

        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert!(items.is_empty());
        assert!(!wav.exists());
    }

    struct FakeTranscriber {
        responses: Mutex<std::collections::VecDeque<Result<String, String>>>,
    }

    impl FakeTranscriber {
        fn new(items: Vec<Result<String, String>>) -> Self {
            Self {
                responses: Mutex::new(items.into()),
            }
        }
    }

    impl Transcriber for FakeTranscriber {
        fn transcribe(&self, _wav_path: &Path) -> Result<String, String> {
            self.responses
                .lock()
                .map_err(|_| "mutex poisoned".to_string())?
                .pop_front()
                .unwrap_or_else(|| Ok(String::new()))
        }
    }

    #[test]
    fn fifo_stt_worker_rispetta_ordine_sanitizza_e_rimuove_wav() {
        let wav1 = unique_tmp_path("fifo-1.wav");
        let wav2 = unique_tmp_path("fifo-2.wav");
        let wav3 = unique_tmp_path("fifo-3.wav");
        for w in [&wav1, &wav2, &wav3] {
            fs::write(w, b"wav-dummy").expect("create test wav");
        }

        let transcriber: Arc<dyn Transcriber> = Arc::new(FakeTranscriber::new(vec![
            Ok("  Prima   frase.  ".to_string()),
            Ok(" ... ".to_string()),
            Ok("Seconda frase!".to_string()),
        ]));

        let (seg_tx, seg_rx) = mpsc::sync_channel::<PathBuf>(4);
        let (event_tx, event_rx) = mpsc::channel::<AppEvent>();
        let abort_flag = Arc::new(AtomicBool::new(false));

        seg_tx.send(wav1.clone()).expect("send wav1");
        seg_tx.send(wav2.clone()).expect("send wav2");
        seg_tx.send(wav3.clone()).expect("send wav3");
        drop(seg_tx);

        run_fifo_stt_worker(transcriber, seg_rx, event_tx, abort_flag);

        let inserter = FakeInserter::new();
        let mut drained = false;
        while let Ok(ev) = event_rx.try_recv() {
            match ev {
                AppEvent::SegmentTranscribed(res) => handle_segment_transcribed(res, &inserter),
                AppEvent::TranscriptionFinished(_) => drained = true,
                _ => {}
            }
        }

        assert!(drained, "expected TranscriptionFinished event at end of queue");
        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert_eq!(items.as_slice(), &["Prima frase.", "Seconda frase!"]);
        assert!(!wav1.exists());
        assert!(!wav2.exists());
        assert!(!wav3.exists());
    }

    #[test]
    fn fifo_stt_worker_abort_scarta_coda_e_rimuove_wav() {
        let wav = unique_tmp_path("fifo-abort.wav");
        fs::write(&wav, b"wav-dummy").expect("create test wav");

        let transcriber: Arc<dyn Transcriber> = Arc::new(FakeTranscriber::new(vec![
            Ok("should not be transcribed".to_string()),
        ]));

        let (seg_tx, seg_rx) = mpsc::sync_channel::<PathBuf>(2);
        let (event_tx, event_rx) = mpsc::channel::<AppEvent>();
        let abort_flag = Arc::new(AtomicBool::new(true));

        seg_tx.send(wav.clone()).expect("send wav");
        drop(seg_tx);

        run_fifo_stt_worker(transcriber, seg_rx, event_tx, abort_flag);

        assert!(event_rx.try_recv().is_err());
        assert!(!wav.exists());
    }
}
