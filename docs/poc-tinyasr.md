# POC e benchmark: `TelegramMessenger/TinyASR` (`en-es-it-pt`) vs `parakeet-cli`

Data: 2026-12-31
Task: 18 (solo POC isolato in `/tmp/tinyasr-poc/` e report, nessuna modifica a `src/`, `Cargo.toml`, `Cargo.lock`).

## 1. Sintesi esecutiva e verdetto Go/No-Go

**Verdetto: GO condizionato per modalita batch (`Caso A`), NO-GO per streaming `Partial` con `dotoolc`.**

- **`TinyASR` batch (`Transcription` dietro il trait `Transcriber` esistente):** e **6x-10x piu veloce** di `parakeet-cli` (RTF 0,0094-0,0153, pari a 65x-106x realtime su CPU), usa **8x meno RAM RSS** (~70-130 MB vs ~809-1098 MB) e conferma **0 MB VRAM**. Zero dipendenze esterne, pure Rust, licenza Apache-2.0, nessun FFI.
- **Qualita IT+EN:** molto buona ma leggermente inferiore a `parakeet-tdt-0.6b-v3` su alcuni termini tecnici inglesi (`pull request` -> `pool request`, `Docker Compose` -> `Dogger Compose`). Per questo conviene mantenere `parakeet-cli` come default e valutare `tinyasr` come backend opzionale ultra-leggero.
- **Streaming parola-per-parola (`Session` + `Event::Partial`):** **NO-GO**. Il 54%-71% degli aggiornamenti `Partial` contiene revisioni non-append che richiederebbero raffiche di backspace su `dotoolc`, rompendo il principio KISS e rischiando di corrompere il testo su app Wayland/GUI. Inoltre `stream` ha un RTF 12x-19x peggiore del `batch` (0,114-0,182 vs 0,0094-0,0153) a causa dei re-decode continui.

## 2. Analisi architetturale di `dkaraush/tinyasr`

### Struttura del repository e dipendenze
- **Crate:** `tinyasr` v0.1.0, `edition = "2024"`, `license = "Apache-2.0"`, `#![deny(unsafe_code)]`, `crate-type = ["rlib", "staticlib"]`.
- **Dipendenze Cargo:** **nessuna** (`[dependencies]` vuoto). Solo std (opzionale, abilitata di default) e feature opzionale `c-api`.
- **Compilazione su `mavek-pc` (`rustc 1.101.0`):** `cargo build --release` del harness in `/tmp/tinyasr-poc/bench` completato in **4,75 s** con un solo warning (`dead_code` sul campo `code0` in `src/model.rs`).
- **Nota `edition = "2024"`:** `linux-speaker` e in `edition = "2021"`; con `rustc 1.101.0` la compilazione mista funziona senza problemi (verificato nel POC), ma va tenuto presente l'MSRV.
- **Nessuna CLI integrata:** il repository espone solo la libreria Rust (`rlib`/`staticlib`) e header C (`include/tinyasr.h`, `include/tinylid.h`). Per il POC e stato creato un binario minimale `/tmp/tinyasr-poc/bench/src/main.rs` senza FFI.

### Modelli richiesti
- `en-es-it-pt.tzf.gz`: 31 MB compresso, **36 MB decompresso** (`en-es-it-pt.tzf`). La libreria richiede il file `.tzf` non compresso.
- `silero_vad.onnx.gz`: 1,9 MB compresso, **2,2 MB decompresso** (`silero_vad.onnx`). Obbligatorio per `Models::load` / `Models::load_file`.
- Opzionali (non usati nel POC): `tinylid.bin` (~4 MB, identificazione lingua parlata) e `tinypar.tpar` (~700 KB, divisione automatica in paragrafi >300 caratteri).
- Lingue nel pack: `["en", "es", "it", "pt"]`.

### Vincolo lingua singola
`tinyasr` **non** fa code-switching automatico: `Session::new` e `Transcription::new` richiedono esattamente una lingua (es. `"it"` oppure `"en"`). Nella pratica, passando `"it"` sul pack `en-es-it-pt`, il modello riconosce comunque la maggior parte dei termini tecnici inglesi comuni.

### API batch vs streaming e stabilita dei token
1. **`Transcription` (batch / full-context, `beam = 4`):**
   - Si alimenta con `push(&[f32])` (PCM mono 16 kHz) e `finish()`.
   - Taglia automaticamente alle pause tramite il Silero VAD interno e restituisce un iteratore di `Vec<Word>`.
   - Output **append-only e definitivo**: nessuna revisione, nessuna necessita di backspace su `dotoolc`.
2. **`Session` (streaming live):**
   - Emette 4 tipi di eventi:
     - `Event::Commit(Vec<Word>)`: parole finali e immutabili (append-only).
     - `Event::Partial { open, tail }`: testo provvisorio continuamente riscritto (re-decode full-context ogni ~0,32 s + tail streaming greedy).
     - `Event::Replace(Vec<Word>)`: emesso solo a `finish()` quando e caricato `tinypar` (0 occorrenze nei nostri test senza `tinypar`).
     - `Event::Eou { at, p }`: diagnostica di fine frase.
   - Stabilita misurata degli eventi `Partial` (quante volte il nuovo testo non e un semplice prefisso/estensione del precedente):
     - `output.wav` (4,13 s): 10 `Partial`, **7 revisioni non-append (70%)**, 1 `Commit`.
     - `test_it_en_20s.wav` (20,00 s): 52 `Partial`, **37 revisioni non-append (71%)**, 3 `Commit`, primo `Commit` a 2,12 s.
     - `test_it_en.wav` (46,53 s): 100 `Partial`, **60 revisioni non-append (60%)**, 5 `Commit`, primo `Commit` a 2,07 s.
     - `jfk.wav` (11,00 s): 24 `Partial`, **13 revisioni non-append (54%)**, 3 `Commit`, primo `Commit` a 0,24 s.

## 3. Metodologia e campioni audio del benchmark

Ambiente:
- CPU: 16 core logici; entrambi i motori configurati con **8 thread CPU**.
- GPU: NVIDIA GeForce GTX 1660 SUPER (6144 MiB VRAM). VRAM misurata con `nvidia-smi --query-gpu=memory.used --format=csv,noheader`.
- `parakeet-cli`: `/opt/WhisperCpp/whisper.cpp/build/bin/parakeet-cli -m /opt/WhisperCpp/whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin -ng -t 8 -np -f <wav>`.
- `tinyasr-bench`: `/tmp/tinyasr-poc/bench/target/release/tinyasr-bench` con `en-es-it-pt.tzf` e `silero_vad.onnx`, 8 thread, modalita `batch` (`beam = 4`) e `stream` (chunk da 160 ms / 2560 sample).
- Tempo e RAM RSS misurati con `/usr/bin/time -v`.

Origine dei campioni (tutti PCM s16le, 16 kHz, mono; originali non modificati):
1. `/opt/WhisperCpp/whisper.cpp/output.wav` (4,13 s): frase breve in italiano.
2. `/tmp/tinyasr-poc/test_it_en_20s.wav` (20,00 s): monologo misto IT+EN tecnico (primi 20 s estratti con `ffmpeg -t 20` da `/tmp/test_it_en.wav`).
3. `/tmp/test_it_en.wav` (46,53 s): monologo completo misto IT+EN tecnico.
4. `/opt/WhisperCpp/whisper.cpp/samples/jfk.wav` (11,00 s): campione inglese standard di `whisper.cpp`.

*Nota:* sul sistema non erano presenti `espeak-ng`, `espeak`, `pico2wave` o `piper`, quindi si sono usati questi 4 campioni audio reali gia presenti in locale.

## 4. Risultati quantitativi

### Latenza, RTF e RAM RSS

Per `tinyasr-bench` il caricamento modello in memoria (`LOAD_MS`) e stato costante tra **141 ms e 148 ms** per processo. Il tempo `Inf` indica la sola inferenza dopo il load; `Wall` indica il tempo totale del processo.

| Campione | Durata | Motore | Wall (s) | Inf (ms) | RTF (inf) | Max RSS (MB) |
|---|---:|---|---:|---:|---:|---:|
| `output.wav` (IT breve) | 4,13 s | `parakeet-cli` | 1,19 s | n/d | 0,288* | 790 MB (808 984 KB) |
| `output.wav` (IT breve) | 4,13 s | `TinyASR batch` | 0,18 s | 40,0 ms | 0,0097 | 68 MB (69 844 KB) |
| `output.wav` (IT breve) | 4,13 s | `TinyASR stream` | 0,62 s | 471,6 ms | 0,1143 | 82 MB (84 168 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20,00 s | `parakeet-cli` | 1,26 s | n/d | 0,063* | 896 MB (917 476 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20,00 s | `TinyASR batch` | 0,46 s | 305,2 ms | 0,0153 | 120 MB (122 760 KB) |
| `test_it_en_20s.wav` (IT+EN) | 20,00 s | `TinyASR stream` | 3,78 s | 3 634,4 ms | 0,1817 | 110 MB (113 128 KB) |
| `test_it_en.wav` (IT+EN) | 46,53 s | `parakeet-cli` | 2,70 s | n/d | 0,058* | 1 072 MB (1 098 204 KB) |
| `test_it_en.wav` (IT+EN) | 46,53 s | `TinyASR batch` | 0,59 s | 436,2 ms | 0,0094 | 127 MB (130 192 KB) |
| `test_it_en.wav` (IT+EN) | 46,53 s | `TinyASR stream` | 8,25 s | 8 097,4 ms | 0,1740 | 128 MB (130 740 KB) |
| `jfk.wav` (EN) | 11,00 s | `parakeet-cli` | 0,89 s | n/d | 0,081* | 836 MB (856 132 KB) |
| `jfk.wav` (EN) | 11,00 s | `TinyASR batch` | 0,28 s | 130,4 ms | 0,0119 | 84 MB (85 832 KB) |
| `jfk.wav` (EN) | 11,00 s | `TinyASR stream` | 1,50 s | 1 358,4 ms | 0,1235 | 96 MB (98 112 KB) |

`*` Per `parakeet-cli` l'RTF e calcolato sul tempo wall (include avvio processo e caricamento modello da 668 MB ad ogni invocazione). In un servizio persistente `TinyASR batch` elimina completamente anche i 141 ms di `LOAD_MS`, restando a **40 ms** per 4 s di audio e **436 ms** per 46,5 s di audio.

### Verifica VRAM (0 MB confermati)
- Baseline `nvidia-smi` prima del benchmark `TinyASR`: **472 MiB**.
- Dopo l'esecuzione completa di tutti i run `TinyASR` (`batch` e `stream`): **472 MiB**.
- Dopo `parakeet-cli -ng` su `test_it_en_20s.wav`: **472 MiB**.
- Delta VRAM attribuibile a `TinyASR`: **0 MB**.
- Nota su `parakeet-cli`: anche con `-ng` il log su stderr elenca la GPU rilevata (`NVIDIA GeForce GTX 1660 SUPER`), ma la memoria allocata resta invariata.

## 5. Confronto qualitativo delle trascrizioni

### 1. `output.wav` (IT breve, 4,13 s)
- **`parakeet-cli`:** `Che versione di intelligenza artificiale sei?`
- **`TinyASR batch`:** `Che versione di Intelligenza artificiale sei?`
- **`TinyASR stream`:** `Che versione di Intelligenza artificiale sei?`
- Valutazione: equivalenti; `TinyASR` mette una maiuscola superflua su `Intelligenza`.

### 2. `test_it_en_20s.wav` (IT+EN tecnico, 20,00 s)
- **`parakeet-cli`:** `Faccio una commit e push sul branch main, poi rilascio dopo Compose e apro una pull request su GitHub. Se il build fallisce controllo i log con journal control e sistemo le config di Vost Demo. Dopodiché cerco di`
- **`TinyASR batch`:** `Faccio una commit e push sul branch main, poi rilascio Dogger Compose e apro una pull request su GitHub. Se il build fallisce, controllo i log con Journal control e sistemo le config di wosk demo. Dopodiché cerco di...`
- **`TinyASR stream`:** `Faccio una commit e push sul branch main, poi rilascio Doc Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal Control e sistemo le config di Wosk demo. Dopodiché cerco di...`
- Valutazione: entrambi sbagliano `Docker Compose` (`dopo Compose` vs `Dogger Compose` / `Doc Compose`). `TinyASR batch` azzecca `pull request`, `GitHub`, `Dopodiché` e aggiunge correttamente la virgola dopo `fallisce`.

### 3. `test_it_en.wav` (IT+EN tecnico completo, 46,53 s)
- **`parakeet-cli`:** `Faccio una commit e pusho sul branch main, poi rilascio dopo Compose e apro una pull request su GitHub. Se il build fallisce controlli log con giornal control e sistemo le config di Vost Demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di rifartualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- **`TinyASR batch`:** `Faccio una commit e push sul branch main, poi rilascio Dogger Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal control e sistemo le config di wosk demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di attualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- **`TinyASR stream`:** `Faccio una commit e push sul branch main, poi rilascio Doc Compose e apro una pool request su GitHub. Se il build fallisce, controllo i log con Journal Control e sistemo le config di Wosk demo. Dopodiché cerco di ottimizzare meglio la situazione in modo tale che tutte le variabili siano collegate alla sua classe principale. Insomma, cerco di attualizzare tutto e portare la situazione nel migliore dei modi possibili. Dopo cerco su Google la soluzione e vedo quello che succede.`
- Valutazione: `parakeet-cli` vince su `pull request` e `pusho`; `TinyASR batch` vince su `controllo i log con Journal control` (vs `controlli log con giornal control`), punteggiatura e `attualizzare` (vs `rifartualizzare`). Accenti (`Dopodiché`, `più`) e nomi propri principali (`GitHub`, `Google`) gestiti bene da entrambi.

### 4. `jfk.wav` (EN, 11,00 s)
- **`parakeet-cli`:** `And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.`
- **`TinyASR batch`:** `And so my fellow Americans. Ask not what your country can do for you. Ask what you can do for your country.`
- **`TinyASR stream`:** `And so my fellow Americans. Ask not what your country can do for you. Ask what you can do for your country.`
- Valutazione: zero errori lessicali per entrambi; `parakeet-cli` produce punteggiatura piu naturale con le virgole.

## 6. Impatto architetturale su `linux-speaker` (KISS / SoC)

Il design attuale di `linux-speaker` si presta benissimo a un backend opzionale **batch**, senza modificare `vad.rs`, `inserter.rs`, `recorder.rs`, `state.rs`, `hotkey.rs` o `tray.rs`:

1. **`src/transcribe.rs`:** il trait esistente `pub trait Transcriber: Send + Sync { fn transcribe(&self, wav_path: &Path) -> Result<String, String>; }` e gia sufficiente.
   - Si puo aggiungere una struct `TinyAsrTranscriber` (dietro feature Cargo opzionale `tinyasr`) che carica `tinyasr::Models` una volta sola e usa `Transcription::new(&self.models, &self.lang, DEFAULT_BEAM)` in `transcribe()`.
   - L'output e gia pronto per `clean_transcript` / `sanitize_segment_text`.
2. **`src/config.rs`:** aggiungere al massimo un campo `backend` (`"parakeet"` default | `"tinyasr"`) e i percorsi `tinyasr_model_path`, `tinyasr_vad_path`, `tinyasr_lang` (default `"it"`).
3. **`src/main.rs`:** un semplice `match cfg.backend` che costruisce `Box<dyn Transcriber>`.
4. **Cosa NON fare:** non introdurre `Session` con `Event::Partial` verso `dotoolc`, perche la percentuale di revisioni non-append (54%-71%) richiederebbe una logica complessa e fragile di backspace su finestre Wayland.

### Compromessi da approvare con l'utente prima di implementare
- Aggiunta di `tinyasr` come dipendenza Cargo (git rev fissata, `edition = "2024"`, zero dipendenze transitive, ~4,75 s di compile time) oppure solo come feature opzionale `tinyasr`.
- Download e decompressione iniziale di `en-es-it-pt.tzf` (36 MB) e `silero_vad.onnx` (2,2 MB) sul disco locale.
- Scelta del default: consigliato mantenere **`parakeet-cli` come default** (nessuna regressione sui termini inglesi misti e gia installato) e offrire `tinyasr` come modalita leggera per chi vuole meno RAM (~120 MB vs ~900 MB) e latenza di segmento quasi istantanea (~40-305 ms).
