# Design - Auto-flush sulle pause (VAD / RMS)

Documento di design prodotto dal Task 10 (`grill-me` chiuso con l'utente).
Principi guida: **KISS, YAGNI, DRY, SoC**, **0 MB VRAM**, **0 MB RAM da fermo**, **zero nuove dipendenze Cargo**, testabilità completa in TDD con audio sintetico.

## 1. Obiettivo
Permettere a `linux-speaker` di trascrivere e inserire il testo nel campo attivo **mentre l'utente parla**, facendo auto-flush sulle pause naturali (~0,9 s), mantenendo:
- piena retrocompatibilità con la modalità `Batch` attuale come fallback configurabile;
- `parakeet-cli` on-demand su CPU (`-ng -t 8 -np`, 0 MB VRAM, 0 MB RAM da fermo);
- tutti i parametri facilmente modificabili da file esterno (`~/.config/linux-speaker/config.toml`) per fare tuning senza ricompilare.

## 2. Riepilogo delle decisioni (`grill-me`)

| # | Area | Decisione |
|---|---|---|
| 1 | Modalità operativa | `AutoFlush` come default + `Batch` mantenuto come fallback in `Config` |
| 2 | Motore STT | `parakeet-cli` on-demand (niente `libparakeet.so` in questa fase) |
| 3 | Cattura audio continua | `pw-record --raw --rate=16000 --channels=1 --format=s16 -` su `stdout` + encoder WAV 44 byte in Rust puro |
| 4 | Pausa di flush | Default `900 ms`, configurabile da file esterno (`config.toml`) |
| 5 | Rilevamento voce (VAD) | RMS su frame da `20 ms` con `noise_floor` adattivo (EMA) + isteresi (doppia soglia), con override da config |
| 6 | Limiti segmenti e padding | `min_speech_ms = 400`, `pre_roll_ms = 300`, `post_roll_ms = 250`, `max_segment_ms = 20000` con **taglio smart** sul punto di minima energia negli ultimi ~2 s |
| 7 | Concorrenza e tray | Coda FIFO bounded + singolo worker STT; tray resta `Recording` finché il microfono è aperto, passa a `Transcribing` allo stop finché svuota la coda, poi `Idle` |
| 8 | Punteggiatura e spazi | Sanitizzazione leggera (`trim`, spazi interni collassati a 1, scarto segmenti senza caratteri alfanumerici); maiuscole lasciate a Parakeet |
| 9 | Config e diagnostica | Parser puro zero-dep per `~/.config/linux-speaker/config.toml` + flag `vad_debug` per loggare RMS/soglie su stderr durante il tuning |

## 3. Configurazione esterna (`config.toml`)

Percorso: `$XDG_CONFIG_HOME/linux-speaker/config.toml` (fallback `$HOME/.config/linux-speaker/config.toml`).
Se il file non esiste, l'app parte con `Config::default()`. Se una riga è malformata o fuori range, stampa un avviso chiaro su `stderr` e mantiene il valore di default per quel campo.

### Struct proposte in `src/config.rs`
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationMode {
    AutoFlush,
    Batch,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VadConfig {
    /// Durata del singolo frame PCM analizzato (ms). Default: 20.
    pub frame_ms: u32,
    /// Silenzio continuo necessario per il flush del segmento (ms). Default: 900.
    pub silence_flush_ms: u32,
    /// Durata minima di voce attiva per accettare un segmento (ms). Default: 400.
    pub min_speech_ms: u32,
    /// Durata massima di un segmento prima del taglio forzato (ms). Default: 20000.
    pub max_segment_ms: u32,
    /// Finestra finale entro cui cercare il minimo di energia al taglio forzato (ms). Default: 2000.
    pub smart_cut_window_ms: u32,
    /// Audio conservato prima del trigger vocale per non tagliare la prima consonante (ms). Default: 300.
    pub pre_roll_ms: u32,
    /// Coda di silenzio conservata dopo la fine voce per non troncare l'ultima sillaba (ms). Default: 250.
    pub post_roll_ms: u32,
    /// Soglia RMS minima assoluta (0.0..=1.0) per considerare un frame come voce. Default: 0.012.
    pub min_speech_rms: f32,
    /// Abilita stima adattiva del rumore di fondo. Default: true.
    pub adaptive_vad: bool,
    /// Fattore EMA (0.0..=1.0) per aggiornare noise_floor in silenzio. Default: 0.05.
    pub noise_floor_alpha: f32,
    /// Moltiplicatore su noise_floor per aprire la voce (isteresi alta). Default: 2.5.
    pub start_snr_ratio: f32,
    /// Moltiplicatore su noise_floor per mantenere la voce aperta (isteresi bassa). Default: 1.6.
    pub stop_snr_ratio: f32,
    /// Capacità massima della coda FIFO tra cattura e worker STT. Default: 8.
    pub max_queue_segments: usize,
    /// Se true, stampa periodicamente su stderr RMS, noise_floor e stato VAD per il tuning. Default: false.
    pub vad_debug: bool,
}
```

### Formato file `config.toml` (parser flat zero-dipendenze)
Sintassi supportata: righe vuote, commenti `# ...`, coppie `chiave = valore` (con stringhe opzionalmente tra virgolette `"`). Nessuna sezione annidata obbligatoria (eventuali intestazioni `[vad]` vengono ignorate in modo tollerante).

```toml
# ~/.config/linux-speaker/config.toml (tutti i campi sono opzionali)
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

### Regole di validazione in `config.rs`
- `frame_ms`: compreso in `10..=100` (deve dividere in modo pulito `sample_rate`, default `20 ms` = `320` campioni a `16000 Hz`).
- `stop_snr_ratio <= start_snr_ratio` (se violato, ripristina i default e logga avviso).
- `min_speech_ms < max_segment_ms`.
- `smart_cut_window_ms <= max_segment_ms / 2`.
- `min_speech_rms` in `0.0001..=0.5`, `noise_floor_alpha` in `0.001..=0.5`.
- `max_queue_segments >= 1`.

## 4. Architettura e flusso dati (SoC)

```text
                       [Modalità AutoFlush]
  pw-record --raw --rate=16000 --channels=1 --format=s16 -
                             | (stdout PCM i16 LE, frame da 20 ms)
                             v
            +----------------------------------+
            | Thread Capture + VadSegmenter    |
            | (src/audio.rs + src/vad.rs)      |
            +----------------------------------+
                             | segmento pronto (Vec<i16>)
                             | -> write_wav_pcm16(/tmp/linux-speaker-seg-<seq>.wav)
                             v
            +----------------------------------+
            | Coda FIFO bounded (sync_channel) |  (ordine garantito)
            +----------------------------------+
                             |
                             v
            +----------------------------------+
            | Singolo Worker STT               |
            | ParakeetCliTranscriber           |
            | -> sanitize_segment_text()       |
            | -> rimuove file WAV del segmento |
            +----------------------------------+
                             | AppEvent::SegmentTranscribed(Result<Option<String>, String>)
                             | (oppure AppEvent::SessionDrained a fine coda)
                             v
            +----------------------------------+
            | Main Event Loop (src/main.rs)    |
            | -> DotoolTypeInserter::insert()  |
            | -> aggiorna StateMachine + Tray  |
            +----------------------------------+
```

### Ciclo di vita di una sessione Auto-flush
1. **`Idle` + `ToggleRequested` (`Scroll Lock`):**
   - Avvia `StreamingAudioRecorder` + thread Capture/VAD + singolo worker STT sulla coda FIFO della sessione.
   - Stato -> `Recording`, tray -> `Recording`.
2. **Durante `Recording`:**
   - Ogni volta che `VadSegmenter` chiude un segmento, il thread Capture scrive `/tmp/linux-speaker-seg-<session>-<seq>.wav` e lo invia nella coda FIFO.
   - Se la coda è piena (`TrySendError::Full`), il segmento più recente attende o viene segnalato su `stderr` (scelta KISS: `send()` bloccante solo se serve backpressure moderata; meglio `try_send` con drop + warning solo in caso estremo di 8 segmenti arretrati, cioè > 1 minuto di parlato non ancora trascritto, così il thread audio non accumula ritardi su PipeWire).
   - Il worker STT trascrive un segmento alla volta in ordine rigoroso FIFO, applica `sanitize_segment_text`, rimuove il WAV temporaneo del segmento e invia il testo al loop principale.
   - Il loop principale chiama `inserter.insert(&text)`. La tray resta **`Recording`**.
3. **`Recording` + `ToggleRequested` (2a pressione `Scroll Lock`):**
   - Segnala lo stop al thread Capture (`StreamingAudioRecorder` riceve `SIGINT`, chiude lo stream).
   - Il thread Capture invoca `vad.finish()`: se c'è un segmento residuo valido (`speech_ms >= min_speech_ms`), lo scrive e lo accoda nella FIFO, poi chiude il `Sender` della FIFO.
   - Stato -> `Transcribing`, tray -> `Transcribing`.
   - Il worker STT finisce di drenare gli eventuali segmenti rimasti in coda e, quando il canale FIFO si chiude (`RecvError`), invia `AppEvent::TranscriptionFinished(Ok(String::new()))` (o evento dedicato `SessionDrained`).
   - Il loop principale riporta stato e tray a **`Idle`**.
4. **`QuitRequested` (`Ctrl+C`, `SIGTERM`, menu `Esci`):**
   - Interrompe subito cattura e worker, pulisce eventuali file `/tmp/linux-speaker-seg-*.wav` residui della sessione corrente ed esce pulitamente.

### Retrocompatibilità modalità `Batch`
Quando `cfg.mode == DictationMode::Batch`, `src/main.rs` usa esattamente il percorso attuale (`AudioRecorder` + `spawn_transcription_worker`), invariato.

## 5. Specifica del modulo puro `src/vad.rs`

Nessun I/O, nessun thread, nessuna chiamata OS: solo matematica e macchina a stati su slice `&[i16]`.

### 5.1 Calcolo RMS
```rust
pub fn compute_rms(samples: &[i16]) -> f32
```
- Se `samples.is_empty()` ritorna `0.0`.
- Normalizza ciascun campione `s as f32 / 32768.0`, calcola `sqrt(sum_sq / samples.len() as f32)`.

### 5.2 Stima `noise_floor` e soglie con isteresi
- All'inizio `noise_floor` viene inizializzato con il primo frame (clamped a `<= min_speech_rms` per evitare che parlare subito nel millisecondo 0 alzi artificialmente il rumore di fondo).
- In stato `Silence`, ogni frame aggiorna `noise_floor = (1.0 - alpha) * noise_floor + alpha * rms`.
- Soglie effettive:
  - Se `adaptive_vad == true`:
    - `start_th = (noise_floor * start_snr_ratio).max(min_speech_rms)`
    - `stop_th = (noise_floor * stop_snr_ratio).max(min_speech_rms * 0.6)`
  - Se `adaptive_vad == false`:
    - `start_th = min_speech_rms`
    - `stop_th = min_speech_rms * 0.6`

### 5.3 Macchina a stati `VadSegmenter`
API pubblica:
```rust
pub struct VadSegmenter { ... }

impl VadSegmenter {
    pub fn new(config: VadConfig, sample_rate: u32) -> Self;
    /// Alimenta un frame PCM (lunghezza attesa: frame_samples).
    /// Ritorna Some(Vec<i16>) quando un segmento è pronto per la trascrizione.
    pub fn push_frame(&mut self, frame: &[i16]) -> Option<Vec<i16>>;
    /// Chiude la sessione e restituisce l'eventuale segmento residuo valido.
    pub fn finish(&mut self) -> Option<Vec<i16>>;
    /// Telemetria leggera per vad_debug.
    pub fn debug_snapshot(&self) -> VadDebugInfo;
}
```

Stati interni:
1. **`Silence`:**
   - Mantiene un ring buffer circolare degli ultimi `pre_roll_frames` frame (`VecDeque<Vec<i16>>`).
   - Aggiorna `noise_floor`.
   - Se `rms >= start_th`:
     - Passa a `Speaking`.
     - Svuota il `pre_roll` nel buffer del segmento corrente (`segment_frames`) e accoda il frame corrente.
     - `speech_frames = 1`, `trailing_silence_frames = 0`.
2. **`Speaking`:**
   - Accoda il frame in `segment_frames` e registra il suo `rms` in `segment_rms`.
   - Se `rms < stop_th`:
     - Passa a `TrailingSilence` (`trailing_silence_frames = 1`).
   - Altrimenti:
     - `speech_frames += 1`.
   - Controllo limite massimo (`segment_frames.len() >= max_segment_frames`):
     - Esegue **taglio smart**: cerca l'indice `cut_idx` con RMS minimo dentro la finestra finale `[len - smart_cut_window_frames .. len]`.
     - Se `cut_idx` lascia almeno `min_speech_frames` nel primo pezzo, emette `segment_frames[..=cut_idx]` (appiattito in `Vec<i16>`) e mantiene `segment_frames[cut_idx + 1..]` come inizio del nuovo segmento (ricalcolando `speech_frames` sul residuo).
     - Altrimenti emette l'intero buffer e torna a `Silence`.
3. **`TrailingSilence`:**
   - Accoda il frame in `segment_frames` e `segment_rms`.
   - Se `rms >= start_th`:
     - La voce è ripresa -> torna a `Speaking`, azzera `trailing_silence_frames`, `speech_frames += 1`.
   - Altrimenti:
     - `trailing_silence_frames += 1`.
     - Se `trailing_silence_frames >= silence_flush_frames`:
       - Se `speech_frames >= min_speech_frames`:
         - Rimuove i frame di silenzio in eccesso oltre `post_roll_frames` (mantiene solo `min(trailing_silence_frames, post_roll_frames)` frame dopo l'ultimo frame vocale).
         - Emette il segmento (`Vec<i16>`), resetta il buffer e torna a `Silence`.
       - Altrimenti (rumore breve / tosse):
         - Scarta il buffer e torna a `Silence`.
     - Controlla comunque `max_segment_frames` come in `Speaking`.
4. **`finish()`:**
   - Se in `Speaking` o `TrailingSilence` e `speech_frames >= min_speech_frames`:
     - Tronca eventuale silenzio finale oltre `post_roll_frames` ed emette il segmento.
   - Altrimenti ritorna `None`.

## 6. Cattura audio streaming ed encoder WAV (`src/audio.rs`)

- **Logica pura (DRY e testabile):**
  - `pub fn build_pw_record_raw_args(sample_rate: u32) -> Vec<String>`:
    `["--raw", "--rate=16000", "--channels=1", "--format=s16", "-"]`.
  - `pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8>`:
    costruisce header RIFF/WAVE canonico da 44 byte (PCM format `1`, `1` canale, `16` bit/sample, byte rate `sample_rate * 2`) + campioni `i16` in little-endian.
  - `pub fn write_wav_pcm16(path: &Path, samples: &[i16], sample_rate: u32) -> Result<(), String>`.
- **Wrapper sottile OS:**
  - `StreamingAudioRecorder`: avvia `pw-record` con `stdout(Stdio::piped())`, `stderr(Stdio::inherit())`.
  - Metodo `read_frame(&mut self, buf: &mut [i16]) -> Result<bool, String>`: legge esattamente `buf.len() * 2` byte da `stdout` (`read_exact`), convertendo i byte LE in `i16`. Ritorna `Ok(false)` su EOF pulito (`UnexpectedEof` a fine stream).
  - `stop()` / `Drop`: invia `SIGINT` (riuso di `send_sigint`) e fa `wait()` sul processo figlio.

## 7. Sanitizzazione testo segmenti (`src/transcribe.rs`)

Funzione pura `pub fn sanitize_segment_text(raw: &str) -> Option<String>`:
1. Applica `clean_transcript(raw)`.
2. Sostituisce sequenze di whitespace (spazi, `\n`, `\t`, `\r`) con un singolo spazio `' '` e fa `trim()`.
3. Se la stringa risultante è vuota o non contiene alcun carattere alfanumerico (`!s.chars().any(|c| c.is_alphanumeric())`), ritorna `None` (evita di digitare `.` o `,` isolati).
4. Altrimenti ritorna `Some(s)`. Non modifica maiuscole o punteggiatura interna.

## 8. Strategia TDD (audio sintetico in memoria)

Tutti i test unitari girano con `cargo test` senza microfono, PipeWire, `/dev/input`, `parakeet-cli` o `dotoolc`:
- **`config::tests`:** default `AutoFlush` + `VadConfig`, parsing TOML valido completo e parziale, commenti e righe vuote, chiavi sconosciute ignorate con fallback, valori fuori range corretti al default, file mancante -> default senza errore.
- **`vad::tests`:**
  - `compute_rms` su silenzio (0.0), onda quadra/sinusoidale nota, slice vuota.
  - Segnale silenzio -> nessun segmento emesso.
  - Rumore breve (< `min_speech_ms`, es. 200 ms) -> scartato.
  - Parlato (1 s) + pausa (1 s) -> emette 1 segmento con `pre_roll` incluso all'inizio e coda troncata a `post_roll` alla fine.
  - Micro-pausa breve (300 ms < 900 ms) nel mezzo di una frase -> NON spezza il segmento.
  - Adattamento al rumore di fondo costante (es. RMS 0.015): il `noise_floor` converge e non scatta finché non arriva voce più forte (`> 2.5x`).
  - Modalità `adaptive_vad = false`: usa soglia fissa `min_speech_rms`.
  - Monologo continuo oltre `max_segment_ms` con una micro-valle di energia negli ultimi 2 s -> il taglio smart spezza esattamente sulla valle e preserva il residuo nel segmento successivo.
  - `finish()` con parlato in corso -> emette il segmento residuo; `finish()` su silenzio o parlato troppo breve -> `None`.
- **`audio::tests`:** `build_pw_record_raw_args`, verifica header WAV 44 byte (`RIFF`, `WAVE`, `fmt `, `data`, lunghezza chunk, sample rate, campioni LE) di `encode_wav_pcm16`, round-trip `write_wav_pcm16` + `validate_wav`.
- **`transcribe::tests`:** `sanitize_segment_text` su spazi doppi/newline, solo punteggiatura (`"."`, `"..."`, `","`), solo whitespace, frasi normali con accenti IT e termini EN (`Docker`, `GitHub`).
- **`state::tests` e `main::tests`:** transizioni in modalità `AutoFlush` (segmento trascritto durante `Recording` mantiene stato `Recording`; stop drena in `Transcribing` -> `Idle`), ordine FIFO con `FakeTranscriber` e `FakeInserter`.

## 9. Scomposizione in task atomici (proposta per la Kanban)

I file toccati sono disgiunti nei task 11, 13 e 14, permettendo esecuzione in parallelo prima del merge in Task 15.

| ID | Titolo | File toccati | Dipende da | Worker suggerito | Verifica |
|---|---|---|---|---|---|
| **11** | Config `AutoFlush`/`VadConfig` + parser `config.toml` zero-dep | `src/config.rs` | - | **Qwen4 locale** *(o DeepSeek V4.1 Flash)* | `cargo check && cargo test config::tests` |
| **12** | Modulo puro `src/vad.rs` (RMS adattivo, isteresi, pre/post-roll, taglio smart) | `src/vad.rs` (+ `mod vad;` o testato via lib/main) | 11 | **Gemini Helium** | `cargo check && cargo test vad::tests` |
| **13** | Streaming PCM `pw-record --raw` + encoder WAV 44 byte | `src/audio.rs` | - | **DeepSeek V4.1 Flash** | `cargo check && cargo test audio::tests` |
| **14** | Sanitizzazione testo segmenti (`sanitize_segment_text`) | `src/transcribe.rs` | - | **Qwen4 locale** | `cargo check && cargo test transcribe::tests` |
| **15** | Integrazione pipeline `AutoFlush` (coda FIFO, worker STT, tray, shutdown) | `src/state.rs`, `src/main.rs` | 11, 12, 13, 14 | **Gemini Neon** | `cargo check && cargo test` |
| **16** | Smoke test reale su `mavek-pc` + tuning `config.toml` + doc | `DECISIONS.md`, `ROADMAP.md` | 15 | **DeepSeek V4.1 Flash** *(con test utente)* | Prova reale dettatura continua + `0 MB VRAM` |

> **Nota per Task 12 in parallelo:** per compilare `src/vad.rs` senza toccare `src/main.rs` prima del Task 15, l'orchestrator può aggiungere una singola riga `mod vad;` in `src/main.rs` all'apertura del Task 12 oppure affidare la dichiarazione del modulo al Task 12 segnalandolo esplicitamente nella scheda del task.
