# Task 15 - Integrazione pipeline `AutoFlush` (coda FIFO, worker STT, tray, shutdown)

## Obiettivo
Integrare in `src/state.rs` e `src/main.rs` la pipeline completa `AutoFlush` progettata in [design-auto-flush.md](../docs/design-auto-flush.md) (sezione 4), caricando la configurazione da `~/.config/ubuntu-speaker/config.toml` e preservando integralmente la modalità `Batch` come fallback.

## Perimetro (file consentiti)
- **Solo:** `src/state.rs` e `src/main.rs`
- Non modificare `src/config.rs`, `src/vad.rs`, `src/audio.rs`, `src/transcribe.rs`, `src/inserter.rs`, `src/tray.rs`, `src/hotkey.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 11**, **Task 12**, **Task 13** e **Task 14** completati.

## Requisiti
1. **Caricamento config all'avvio:** `main.rs` carica `Config` tramite `config::load_config(config::default_config_path().as_deref())` e logga modalità attiva e parametri principali su `stderr`.
2. **Estensione `src/state.rs`:**
   - Aggiungere evento `AppEvent::SegmentTranscribed(Result<Option<String>, String>)` (o equivalente pulito) gestito sia in `Recording` sia in `Transcribing` **senza cambiare stato** (in `Recording` la tray resta `Recording`; in `Transcribing` la tray resta `Transcribing` finché arriva `TranscriptionFinished` / fine coda).
   - Mantenere invariati tutti i comportamenti e test esistenti della `StateMachine`.
3. **Sessione `AutoFlush` in `src/main.rs`:**
   - Alla 1a pressione di `Scroll Lock` (`Idle -> Recording`):
     - crea una coda FIFO bounded `mpsc::sync_channel::<PathBuf>(cfg.vad.max_queue_segments)`;
     - avvia un **singolo worker STT** che consuma i `PathBuf` in ordine rigoroso FIFO, esegue `transcriber.transcribe(&wav)`, applica `sanitize_segment_text`, rimuove il WAV temporaneo del segmento, invia `AppEvent::SegmentTranscribed(...)` sul canale principale e, alla chiusura della coda FIFO, invia `AppEvent::TranscriptionFinished(Ok(String::new()))`;
     - avvia il **thread Capture/VAD** con `StreamingAudioRecorder` + `VadSegmenter`, che legge frame da `vad.frame_samples()`, logga telemetria se `cfg.vad.vad_debug == true` (throttled, es. ogni 250-500 ms per non spammare), salva i segmenti in `/tmp/ubuntu-speaker-seg-<pid>-<session>-<seq>.wav` con `write_wav_pcm16` e li accoda con `try_send` (se coda piena logga avviso e rimuove il WAV scartato per non bloccare PipeWire).
   - Alla 2a pressione di `Scroll Lock` (`Recording -> Transcribing`):
     - segnala lo stop al thread Capture (chiusura `StreamingAudioRecorder`), il thread invoca `vad.finish()`, accoda l'eventuale ultimo segmento valido e chiude il `Sender` FIFO;
     - la tray passa a `Transcribing` finché il worker STT termina lo svuotamento della coda e invia `TranscriptionFinished`, riportando lo stato e la tray a `Idle`.
   - **Inserimento ordinato:** su ogni `AppEvent::SegmentTranscribed(Ok(Some(text)))`, il loop principale chiama `inserter.insert(&text)`.
4. **Retrocompatibilità `Batch`:** se `cfg.mode == DictationMode::Batch`, esegue il flusso batch originale con `AudioRecorder`.
5. **Shutdown pulito (`QuitRequested` / `SIGINT` / `SIGTERM`):** interrompe subito cattura e worker, attende join puliti e rimuove eventuali `/tmp/ubuntu-speaker-seg-*.wav` residui della sessione.

## TDD e verifica
1. Aggiorna/aggiungi test unitari in `src/state.rs` (`state::tests`) e `src/main.rs` (`main::tests`):
   - `SegmentTranscribed` durante `Recording` mantiene stato `Recording`; durante `Transcribing` mantiene `Transcribing`;
   - test della pipeline FIFO con `FakeTranscriber` e `FakeInserter` che verifica ordine rigoroso di inserimento, rimozione dei WAV temporanei e scarto di segmenti vuoti/punteggiatura.
2. Esegui:
   ```bash
   cargo check
   cargo test
   ```
