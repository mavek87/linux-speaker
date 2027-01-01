# Task 12 - Modulo puro `src/vad.rs` (RMS adattivo, isteresi, taglio smart)

## Obiettivo
Implementare il modulo puro `src/vad.rs` per il rilevamento pause (VAD basato su RMS) e lo slicing dei segmenti audio con pre-roll, post-roll e taglio smart su `max_segment_ms` (vedi [design-auto-flush.md](../docs/design-auto-flush.md), sezione 5).

## Perimetro (file consentiti)
- **File nuovo:** `src/vad.rs`
- **Modifica minima consentita:** aggiungere la sola riga `mod vad;` in `src/main.rs` (nessun'altra modifica a `src/main.rs`).
- Non modificare `src/config.rs`, `src/audio.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 11** completato (riusa `crate::config::VadConfig` senza duplicare la struct).

## Requisiti
1. **Zero I/O, zero thread, zero dipendenze Cargo:** logica 100% pura e deterministica su `&[i16]`.
2. **Funzione pura `compute_rms(samples: &[i16]) -> f32`:**
   - ritorna `0.0` su slice vuota;
   - normalizza ciascun campione dividendo per `32768.0` e calcola `sqrt(sum_sq / len)`.
3. **Struct `VadDebugInfo` e `VadSegmenter`:**
   - `VadSegmenter::new(config: VadConfig, sample_rate: u32) -> Self`
   - `pub fn frame_samples(&self) -> usize` (`(sample_rate * frame_ms / 1000) as usize`)
   - `pub fn push_frame(&mut self, frame: &[i16]) -> Option<Vec<i16>>`
   - `pub fn finish(&mut self) -> Option<Vec<i16>>`
   - `pub fn debug_snapshot(&self) -> VadDebugInfo` (espone ultimo `rms`, `noise_floor`, `start_threshold`, `stop_threshold`, stato corrente).
4. **Logica adattiva + isteresi:**
   - `noise_floor` inizializzato al primo frame (clamped a `<= min_speech_rms`) e aggiornato con EMA `noise_floor = (1.0 - alpha) * noise_floor + alpha * rms` solo in stato `Silence`.
   - Se `adaptive_vad == true`: `start_th = (noise_floor * start_snr_ratio).max(min_speech_rms)` e `stop_th = (noise_floor * stop_snr_ratio).max(min_speech_rms * 0.6)`.
   - Se `adaptive_vad == false`: `start_th = min_speech_rms`, `stop_th = min_speech_rms * 0.6`.
5. **Pre-roll, post-roll, durata minima e taglio smart su `max_segment_ms`:**
   - In `Silence` mantiene un ring buffer (`VecDeque<Vec<i16>>`) degli ultimi `pre_roll_frames`.
   - Quando scatta `silence_flush_ms`: se `speech_frames >= min_speech_frames` emette il segmento troncando la coda di silenzio oltre `post_roll_frames`; altrimenti scarta (tosse/click).
   - Quando la lunghezza raggiunge `max_segment_frames`: cerca l'indice con RMS minimo negli ultimi `smart_cut_window_frames`; se lascia almeno `min_speech_frames` nel primo blocco, emette `..=cut_idx` e conserva il residuo come inizio del segmento successivo.
   - `finish()` emette l'eventuale segmento residuo valido (troncando coda > `post_roll_frames`), altrimenti `None`.

## TDD e verifica
1. Scrivi prima i test unitari in `src/vad.rs` (`vad::tests`) usando segnali sintetici in memoria (`Vec<i16>` silenzio, rumore costante, onde quadre/sinusoidali):
   - `compute_rms` su slice vuota, silenzio, ampiezza nota;
   - solo silenzio -> nessun segmento;
   - rumore breve (< `min_speech_ms`, es. 200 ms) -> scartato;
   - parlato (1 s) + pausa (1 s) -> emette 1 segmento che include `pre_roll` e tronca la coda a `post_roll`;
   - micro-pausa interna (300 ms < 900 ms) -> non spezza il segmento;
   - rumore di fondo costante (es. RMS ~0.015) -> `noise_floor` converge e non scatta fino a voce più forte;
   - `adaptive_vad = false` usa soglia fissa;
   - monologo continuo oltre `max_segment_ms` con valle di energia negli ultimi 2 s -> taglio smart sulla valle e residuo conservato nel segmento successivo;
   - `finish()` su parlato attivo vs silenzio vs parlato troppo breve.
2. Esegui:
   ```bash
   cargo check
   cargo test vad::tests
   ```
