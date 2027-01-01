# Task 07 - Orchestrazione finale in `src/main.rs`

- **Modello consigliato:** Gemini Neon
- **Dipende da:** Task 01, 02, 03, 04, 05, 06

## Obiettivo
Collegare tutti i moduli in `src/main.rs`, gestire i thread, il canale `mpsc::channel::<AppEvent>()`, i segnali `SIGINT`/`SIGTERM` e lo shutdown pulito.

## File da modificare
- `src/main.rs`
- (eventuali piccoli aggiustamenti di visibilità nei moduli collegati)

## Specifiche
1. Acquisisce un lock esclusivo su `/tmp/ubuntu-speaker.lock` (se un'altra istanza è già attiva, logga un messaggio chiaro ed esce senza avviare hotkey/tray).
2. Carica `Config::default()`.
3. Crea il canale `mpsc::channel::<AppEvent>()`.
4. Avvia il listener hotkey (`hotkey.rs`) e la tray icon (`tray.rs`).
5. Event loop principale:
   - riceve `AppEvent` in modo bloccante (`rx.recv()`);
   - aggiorna `AppState` e la tray icon ad ogni transizione;
   - in `Recording -> Transcribing` lancia un thread worker che chiama `ParakeetCliTranscriber::transcribe`, invia `TranscriptionFinished` al canale principale;
   - in `TranscriptionFinished(Ok(text))` trimma e chiama `DotoolTypeInserter::insert(&text)`, rimuove il WAV temporaneo e torna a `Idle`;
   - su `QuitRequested` o segnale `SIGINT`/`SIGTERM`, imposta `stop_flag`, ferma `pw-record` se attivo, rimuove WAV temporaneo ed esce con codice `0`.
5. Esegui `cargo test` e `cargo build --release`.

## Criteri di accettazione
- `cargo test` passa tutti i test.
- `cargo build --release` genera `target/release/ubuntu-speaker` senza errori.
- Nessun warning grave, nessun `panic!` nei path normali di errore.
