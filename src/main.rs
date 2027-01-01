//! linux-speaker: orchestratore principale.
//!
//! Collega lock singola istanza, listener hotkey (`evdev`), tray icon (`ksni`),
//! registrazione audio (`pw-record`), trascrizione (`TinyASR`/`tinylid` o
//! fallback `parakeet-cli`), inserimento testo (`dotoolc`/`ydotool`) e
//! shutdown pulito su `SIGINT`/`SIGTERM`.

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
    // Operazione lock-free async-signal-safe: il thread watcher inoltra l'evento sul canale.
    SIGNAL_QUIT_REQUESTED.store(true, Ordering::SeqCst);
}

/// Lock esclusivo su file per garantire una sola istanza attiva dell'applicazione.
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
            .map_err(|e| format!("impossibile aprire il file di lock {}: {e}", path.display()))?;

        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(format!(
                "un'altra istanza di linux-speaker è già attiva (lock occupato: {})",
                path.display()
            )),
            Err(TryLockError::Error(e)) => Err(format!(
                "errore durante l'acquisizione del lock {}: {e}",
                path.display()
            )),
        }
    }
}

/// Registra gli handler POSIX per `SIGINT` e `SIGTERM` e avvia un thread watcher leggero
/// che inoltra `AppEvent::QuitRequested` sul canale principale.
fn spawn_signal_watcher(
    tx: mpsc::Sender<AppEvent>,
    stop_flag: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<()>, String> {
    SIGNAL_QUIT_REQUESTED.store(false, Ordering::SeqCst);

    // SAFETY: `handle_termination_signal` esegue solo uno store atomico lock-free,
    // quindi rispetta i requisiti async-signal-safe di POSIX.
    unsafe {
        signal(SIGINT, handle_termination_signal);
        signal(SIGTERM, handle_termination_signal);
    }

    thread::Builder::new()
        .name("linux-speaker-signal".to_string())
        .spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                if SIGNAL_QUIT_REQUESTED.swap(false, Ordering::SeqCst) {
                    eprintln!("[main] segnale di terminazione ricevuto, avvio shutdown");
                    stop_flag.store(true, Ordering::Relaxed);
                    let _ = tx.send(AppEvent::QuitRequested);
                    return;
                }
                thread::sleep(SIGNAL_POLL_INTERVAL);
            }
        })
        .map_err(|e| format!("impossibile avviare il thread signal watcher: {e}"))
}

/// Rimuove il file WAV temporaneo in modalità best-effort.
fn remove_temp_wav(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        if err.kind() != ErrorKind::NotFound {
            eprintln!(
                "[main] rimozione WAV temporaneo {} fallita: {err}",
                path.display()
            );
        }
    }
}

fn session_wav_prefix(pid: u32) -> String {
    format!("linux-speaker-seg-{pid}-")
}

/// Rimuove eventuali file WAV temporanei di segmento residui di questo processo.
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

/// Costruisce il percorso del WAV temporaneo per un singolo segmento AutoFlush.
fn segment_wav_path(pid: u32, session_id: u64, seq: u64) -> PathBuf {
    std::env::temp_dir().join(format!("{}{session_id}-{seq}.wav", session_wav_prefix(pid)))
}

/// Scrive un segmento PCM16 su WAV temporaneo e lo accoda nella FIFO (non bloccante).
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
        eprintln!("[vad] scrittura segmento #{seq} fallita: {err}");
        return;
    }

    match seg_tx.try_send(wav_path.clone()) {
        Ok(()) => {
            let duration_ms = (samples.len() as u64 * 1000) / (sample_rate.max(1) as u64);
            eprintln!(
                "[vad] segmento #{seq} accodato ({duration_ms} ms -> {})",
                wav_path.display()
            );
        }
        Err(mpsc::TrySendError::Full(_)) => {
            eprintln!("[vad] coda FIFO piena, segmento #{seq} scartato per non bloccare PipeWire");
            remove_temp_wav(&wav_path);
        }
        Err(mpsc::TrySendError::Disconnected(_)) => {
            remove_temp_wav(&wav_path);
        }
    }
}

/// Loop del singolo worker STT FIFO: garantisce ordine rigoroso di trascrizione e rimozione WAV.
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
                        "[stt-fifo] segmento trascritto in {elapsed_ms} ms ({} caratteri)",
                        text.chars().count()
                    ),
                    None => eprintln!(
                        "[stt-fifo] segmento vuoto/punteggiatura isolata scartato ({elapsed_ms} ms)"
                    ),
                }
                Ok(sanitized)
            }
            Err(err) => {
                eprintln!("[stt-fifo] errore trascrizione dopo {elapsed_ms} ms: {err}");
                Err(err)
            }
        };

        if let Err(err) = event_tx.send(AppEvent::SegmentTranscribed(mapped)) {
            eprintln!("[stt-fifo] canale eventi chiuso, segmento scartato: {err}");
            return;
        }
    }

    if !abort_flag.load(Ordering::Relaxed) {
        let _ = event_tx.send(AppEvent::TranscriptionFinished(Ok(String::new())));
    }
}

/// Gestisce il testo trascritto di un singolo segmento AutoFlush.
fn handle_segment_transcribed(result: Result<Option<String>, String>, inserter: &dyn TextInserter) {
    match result {
        Ok(Some(text)) => {
            eprintln!(
                "[main] inserimento segmento ({} caratteri)",
                text.chars().count()
            );
            if let Err(err) = inserter.insert(&text) {
                eprintln!("[main] inserimento segmento fallito: {err}");
            }
        }
        Ok(None) => {}
        Err(err) => {
            eprintln!("[main] trascrizione segmento fallita: {err}");
        }
    }
}

/// Sessione attiva in modalità `AutoFlush` (thread capture/VAD + singolo worker STT FIFO).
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
            .ok_or_else(|| "impossibile ottenere handle di arresto pw-record".to_string())?;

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
                format!("impossibile avviare il worker STT FIFO: {e}")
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
                            eprintln!("[vad] errore lettura stream audio: {err}");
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
                    eprintln!("[vad] arresto recorder streaming fallito: {err}");
                }
            }) {
            Ok(handle) => handle,
            Err(e) => {
                abort_flag.store(true, Ordering::SeqCst);
                let _ = audio_stop.stop();
                let _ = worker_handle.join();
                return Err(format!("impossibile avviare il thread capture/VAD: {e}"));
            }
        };

        Ok(Self {
            abort_flag,
            audio_stop,
            capture_handle: Some(capture_handle),
            worker_handle: Some(worker_handle),
        })
    }

    /// Richiede chiusura ordinata: ferma `pw-record`, lascia svuotare la coda al worker STT.
    fn request_stop(&self) {
        if let Err(err) = self.audio_stop.stop() {
            eprintln!("[main] invio SIGINT a pw-record streaming fallito: {err}");
        }
    }

    /// Interruzione immediata (shutdown/Ctrl+C): scarta la coda e attende i thread.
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

/// Applica una transizione della `StateMachine`, aggiorna la tray icon e logga su stderr.
fn transition(
    sm: &mut StateMachine,
    tray: &Option<TrayHandle>,
    event: AppEvent,
    reason: &str,
) -> AppState {
    let next = sm.handle(event);
    sync_tray_state(tray, next);
    if reason.is_empty() {
        eprintln!("[main] stato -> {next:?}");
    } else {
        eprintln!("[main] stato -> {next:?} ({reason})");
    }
    next
}

/// Aggiorna la tray icon se presente.
fn sync_tray_state(tray: &Option<TrayHandle>, state: AppState) {
    if let Some(handle) = tray {
        handle.update_state(state);
    }
}

/// Gestisce l'esito della trascrizione: inserisce il testo se non vuoto e rimuove il WAV.
fn handle_transcription_result(
    result: Result<String, String>,
    inserter: &dyn TextInserter,
    wav_path: &Path,
) {
    match result {
        Ok(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                eprintln!("[main] trascrizione completata ma vuota, nessun testo inserito");
            } else {
                eprintln!("[main] inserimento testo ({} caratteri)", trimmed.chars().count());
                if let Err(err) = inserter.insert(trimmed) {
                    eprintln!("[main] inserimento testo fallito: {err}");
                }
            }
        }
        Err(err) => {
            eprintln!("[main] trascrizione fallita: {err}");
        }
    }

    remove_temp_wav(wav_path);
}

/// Avvia un thread worker dedicato per la trascrizione del WAV.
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
                    "[stt] trascrizione completata in {elapsed_ms} ms ({} caratteri)",
                    text.trim().chars().count()
                ),
                Err(err) => eprintln!("[stt] errore trascrizione dopo {elapsed_ms} ms: {err}"),
            }
            if let Err(err) = worker_tx.send(AppEvent::TranscriptionFinished(result)) {
                eprintln!("[stt] canale eventi chiuso, risultato trascrizione scartato: {err}");
            }
        });

    if let Err(err) = spawn_result {
        let msg = format!("impossibile avviare il worker di trascrizione: {err}");
        eprintln!("[main] {msg}");
        let _ = tx.send(AppEvent::TranscriptionFinished(Err(msg)));
    }
}

/// Costruisce il backend di trascrizione selezionato da `Config`.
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
                    "backend stt_backend = \"tinyasr\" richiesto ma binario compilato senza feature 'tinyasr'; ricompila con `cargo build --release`"
                        .to_string(),
                )
            }
        }
    }
}

/// Costruisce il backend di inserimento testo (`dotool`, `ydotool` o auto-detection nel `PATH`).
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
                "nessun tool di inserimento trovato nel PATH (cercati '{}' e '{}'); installa dotool oppure ydotool o imposta inserter_backend in config.toml",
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
        other => return Err(format!("inserter sconosciuto: {other}")),
    };
    Ok((inserter, kind))
}

struct AppContext<'a> {
    cfg: &'a config::Config,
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
                            &format!("sessione AutoFlush #{id} avviata"),
                        );
                    }
                    Err(err) => eprintln!("[main] avvio sessione AutoFlush fallito: {err}"),
                }
            }
            DictationMode::Batch => match ctx.recorder.start() {
                Ok(()) => {
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::ToggleRequested,
                        "registrazione batch avviata",
                    );
                }
                Err(err) => eprintln!("[main] avvio registrazione fallito: {err}"),
            },
        },
        AppState::Recording => {
            if let Some(session) = ctx.active_session.as_ref() {
                session.request_stop();
                transition(
                    ctx.sm,
                    ctx.tray_handle,
                    AppEvent::ToggleRequested,
                    "chiusura capture AutoFlush, svuotamento coda FIFO",
                );
                return;
            }
            match ctx.recorder.stop() {
                Ok(wav_path) => {
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::ToggleRequested,
                        &format!("avvio trascrizione di {}", wav_path.display()),
                    );
                    spawn_transcription_worker(
                        Arc::clone(ctx.transcriber),
                        wav_path,
                        ctx.tx.clone(),
                    );
                }
                Err(err) => {
                    eprintln!("[main] arresto registrazione/validazione WAV fallito: {err}");
                    remove_temp_wav(&ctx.cfg.audio_tmp_path);
                    transition(
                        ctx.sm,
                        ctx.tray_handle,
                        AppEvent::SessionAborted,
                        "ripristino dopo errore registrazione",
                    );
                }
            }
        }
        AppState::Transcribing => {
            let _ = ctx.sm.handle(AppEvent::ToggleRequested);
            eprintln!("[main] toggle ignorato durante la trascrizione");
        }
    }
}

fn handle_segment_event(ctx: &mut AppContext<'_>, result: Result<Option<String>, String>) {
    if matches!(ctx.sm.state, AppState::Recording | AppState::Transcribing) {
        let _ = ctx.sm.handle(AppEvent::SegmentTranscribed(Ok(None)));
        handle_segment_transcribed(result, ctx.inserter);
    } else {
        eprintln!(
            "[main] SegmentTranscribed ignorato nello stato {:?}",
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
            eprintln!("[main] stream AutoFlush terminato inattesamente durante Recording");
            transition(
                ctx.sm,
                ctx.tray_handle,
                AppEvent::SessionAborted,
                "ripristino dopo fine inattesa stream AutoFlush",
            );
        } else {
            transition(
                ctx.sm,
                ctx.tray_handle,
                AppEvent::TranscriptionFinished(Ok(String::new())),
                "coda AutoFlush svuotata",
            );
        }
        return;
    }

    if ctx.sm.state != AppState::Transcribing {
        eprintln!(
            "[main] TranscriptionFinished ignorato nello stato {:?}",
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
            eprintln!("[main] lingua aggiornata a '{lang}'");
            if let Err(err) = config::save_tinyasr_lang(ctx.config_path, &lang) {
                eprintln!("[main] salvataggio tinyasr_lang fallito: {err}");
            }
            if let Some(handle) = ctx.tray_handle {
                handle.update_language(&lang);
            }
        }
        Err(err) => {
            eprintln!("[main] cambio lingua '{lang}' fallito: {err}");
            if let Some(handle) = ctx.tray_handle {
                handle.update_language(ctx.current_lang);
            }
        }
    }
}

fn run() -> Result<(), String> {
    let _lock = InstanceLock::acquire(Path::new(LOCK_FILE_PATH))?;

    let config_path = config::default_config_path();
    let cfg = config::load_config(config_path.as_deref());
    let transcriber = build_transcriber(&cfg)?;
    let (inserter, inserter_name) = build_inserter(&cfg)?;
    eprintln!(
        "[main] linux-speaker avviato: backend={:?}, inserter={inserter_name}, mode={:?}, hotkey evdev={}, threads={}, silence_flush_ms={}",
        cfg.stt_backend, cfg.mode, cfg.hotkey_code, cfg.threads, cfg.vad.silence_flush_ms
    );

    let (tx, rx) = mpsc::channel::<AppEvent>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let signal_handle = spawn_signal_watcher(tx.clone(), Arc::clone(&stop_flag))?;

    let hotkey_handle =
        match hotkey::spawn_hotkey_listener(cfg.hotkey_code, tx.clone(), Arc::clone(&stop_flag)) {
            Ok(handle) => Some(handle),
            Err(err) => {
                eprintln!("[main] avviso hotkey listener non attivo: {err}");
                None
            }
        };

    let mut current_lang = cfg.tinyasr_lang.clone();
    let lang_menu_enabled = cfg!(feature = "tinyasr") && cfg.stt_backend == SttBackend::TinyAsr;
    let tray_handle = match tray::spawn_tray(tx.clone(), current_lang.clone(), lang_menu_enabled) {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("[main] avviso tray icon non attiva: {err}");
            None
        }
    };

    if hotkey_handle.is_none() && tray_handle.is_none() {
        stop_flag.store(true, Ordering::Relaxed);
        let _ = signal_handle.join();
        return Err(
            "impossibile avviare sia il listener hotkey sia la tray icon; uscita".to_string(),
        );
    }

    let mut sm = StateMachine::new();
    let mut recorder = AudioRecorder::new(cfg.audio_tmp_path.clone(), cfg.sample_rate);
    let mut active_session: Option<AutoFlushSession> = None;
    let mut session_counter: u64 = 0;

    sync_tray_state(&tray_handle, sm.state);

    {
        let mut ctx = AppContext {
            cfg: &cfg,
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
                AppEvent::QuitRequested => {
                    eprintln!("[main] chiusura richiesta (stato corrente: {:?})", ctx.sm.state);
                    let _ = ctx.sm.handle(AppEvent::QuitRequested);
                    break;
                }
            }
        }
    }

    // Shutdown pulito: ferma i thread, eventuale pw-record attivo, WAV residuo e tray icon.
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

    eprintln!("[main] linux-speaker terminato pulitamente");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[main] errore: {err}");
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

        let lock1 = InstanceLock::acquire(&path).expect("prima acquisizione deve riuscire");
        let err = InstanceLock::acquire(&path)
            .err()
            .expect("seconda acquisizione deve fallire");
        assert!(err.contains("già attiva"));

        drop(lock1);

        let lock2 = InstanceLock::acquire(&path).expect("acquisizione dopo drop deve riuscire");
        drop(lock2);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn handle_transcription_result_inserisce_testo_trimmato_e_rimuove_wav() {
        let wav = unique_tmp_path("ok.wav");
        fs::write(&wav, b"wav-dummy").expect("creazione wav test");
        let inserter = FakeInserter::new();

        handle_transcription_result(Ok("  ciao mondo  \n".to_string()), &inserter, &wav);

        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert_eq!(items.as_slice(), &["ciao mondo"]);
        assert!(!wav.exists());
    }

    #[test]
    fn handle_transcription_result_vuoto_non_inserisce_ma_rimuove_wav() {
        let wav = unique_tmp_path("empty.wav");
        fs::write(&wav, b"wav-dummy").expect("creazione wav test");
        let inserter = FakeInserter::new();

        handle_transcription_result(Ok("   \n\t ".to_string()), &inserter, &wav);

        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert!(items.is_empty());
        assert!(!wav.exists());
    }

    #[test]
    fn handle_transcription_result_errore_non_inserisce_ma_rimuove_wav() {
        let wav = unique_tmp_path("err.wav");
        fs::write(&wav, b"wav-dummy").expect("creazione wav test");
        let inserter = FakeInserter::new();

        handle_transcription_result(Err("parakeet fallito".to_string()), &inserter, &wav);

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
            fs::write(w, b"wav-dummy").expect("creazione wav test");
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

        assert!(drained, "atteso evento TranscriptionFinished a fine coda");
        let items = inserter.inserted.lock().expect("lock fake inserter");
        assert_eq!(items.as_slice(), &["Prima frase.", "Seconda frase!"]);
        assert!(!wav1.exists());
        assert!(!wav2.exists());
        assert!(!wav3.exists());
    }

    #[test]
    fn fifo_stt_worker_abort_scarta_coda_e_rimuove_wav() {
        let wav = unique_tmp_path("fifo-abort.wav");
        fs::write(&wav, b"wav-dummy").expect("creazione wav test");

        let transcriber: Arc<dyn Transcriber> = Arc::new(FakeTranscriber::new(vec![
            Ok("non dovrebbe essere trascritto".to_string()),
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
