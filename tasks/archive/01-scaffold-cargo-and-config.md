# Task 01 - Scaffold Cargo, `config.rs` e `state.rs`

- **Modello consigliato:** Qwen4 locale (o DeepSeek V4.1 Flash)
- **Dipende da:** nessuno

## Obiettivo
Creare lo scheletro Cargo del progetto `ubuntu-speaker` e i moduli puri `config.rs` e `state.rs` (zero integrazione OS/hardware).

## File da creare
- `Cargo.toml`
- `src/config.rs`
- `src/state.rs`
- `src/main.rs` (minimale, dichiara i moduli e stampa avvio)

## Specifiche
1. `Cargo.toml`:
   - `name = "ubuntu-speaker"`, `edition = "2021"` (o `2024` se compatibile con i crate scelti).
   - Dipendenze minime iniziali: solo `log`, `env_logger` (o nessuna se si preferisce `eprintln!`). I crate `evdev` e `ksni` possono essere aggiunti dai rispettivi task `05` e `06`.
2. `src/config.rs`:
   - `pub struct Config` con `Default`:
     - `hotkey_code: u16` (`70`, `KEY_SCROLLLOCK`)
     - `parakeet_bin: PathBuf` (`/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli`)
     - `model_path: PathBuf` (`/opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin`)
     - `threads: u32` (`8`)
     - `audio_tmp_path: PathBuf` (`/tmp/ubuntu-speaker.wav`)
     - `sample_rate: u32` (`16000`)
     - `dotool_client_bin: PathBuf` (`dotoolc`)
3. `src/state.rs`:
   - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum AppState { Idle, Recording, Transcribing }`
   - `#[derive(Debug, Clone)] pub enum AppEvent { ToggleRequested, TranscriptionFinished(Result<String, String>), QuitRequested }`
   - Una piccola struct o funzione di transizione pura per testare le regole della macchina a stati (`Idle -> Recording -> Transcribing -> Idle`, e `ToggleRequested` ignorato in `Transcribing`).

## Criteri di accettazione
- `cargo check` e `cargo test` passano senza errori.
- Test unitari coprono `Config::default()` e tutte le transizioni di `AppState`.
