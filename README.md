# linux-speaker

Mini-app nativa in **Rust** per Linux (Wayland/X11 + PipeWire, testata su Ubuntu GNOME) dedicata alla dettatura vocale locale multilingua (**IT / EN / ES / PT**) con **0 MB di VRAM**.

Di default usa **`TinyASR`** (`dkaraush/tinyasr`, Rust puro CPU) + **`tinylid`** (rilevamento automatico della lingua per segmento) dentro la pipeline **`AutoFlush`** sulle pause. Mantiene **`parakeet-cli`** e la modalita' **`Batch`** come fallback configurabili.

## Stato attuale
- **Build e test:** `cargo check` (0 warning), `cargo check --no-default-features` (0 warning), `cargo test` (113/113 verdi), `cargo build --release` OK.
- **Inserimento:** `dotoolc` / `ydotool` con auto-detection (`inserter_backend = "auto"`).
- **Tray:** `ksni` `StatusNotifierItem` (verde = pronta, rosso = registrazione, blu = trascrizione) + sottomenu `Lingua` (solo su `TinyASR`).
- **Hotkey:** `Scroll Lock` (codice `70`) con riconnessione automatica dopo sleep della tastiera.

## Caratteristiche principali
- **Hotkey globale dinamica** (`evdev`, default `Scroll Lock`, codice `70`): nessuna configurazione statica `/dev/input/eventX`.
- **Tray icon `StatusNotifierItem` (`ksni`)** con `S` bianca e 3 stati: **verde** (pronta), **rosso** (registrazione), **blu** (trascrizione).
- **Auto-flush sulle pause (`AutoFlush`, default):** trascrive e inserisce il testo mentre continui a parlare tramite `pw-record --raw`, VAD RMS adattivo con isteresi e coda FIFO ordinata.
- **Inserimento universale:** `dotoolc type` / `ydotool` con auto-detection (funziona su editor, browser e terminali senza sporcare la clipboard).
- **Filtro vocalizzazioni spurie:** scarta suoni isolati da tosse/risate/esitazioni (`"Aaa"`, `"Ahah"`, `"Ehm"`, `"Uh"`).
- **Zero file audio accumulati:** i WAV temporanei in `/tmp/` vengono rimossi subito dopo ogni trascrizione e allo shutdown.

## Prerequisiti di sistema
- Rust (`rustc` + `cargo`, testato con `1.101.0`)
- `pipewire` (`pw-record`)
- `dotool` con demone `dotoold` attivo (oppure `ydotool`)
- Utente nel gruppo `input` (`groups | grep input`)
- Su GNOME: estensione `ubuntu-appindicators` per la tray icon

## Installazione rapida (default `TinyASR`)
```bash
# 1. Scarica i modelli TinyASR (~38 MB compressi -> ~/.local/share/linux-speaker/models/)
./scripts/download-tinyasr-models.sh

# 2. Compila in release e installa binario, icona SVG e launcher desktop in ~/.local/
./scripts/install.sh --build

# 3. Avvia
linux-speaker
```
Per rimuovere binario, icona e launcher (lasciando intatta la config):
```bash
./scripts/install.sh --uninstall
```

## Configurazione (`~/.config/linux-speaker/config.toml`)
Tutti i campi sono opzionali; se il file manca vengono usati i default. Esempio:
```toml
stt_backend = "tinyasr"     # "tinyasr" (default) | "parakeet"
tinyasr_lang = "auto"       # "auto" (default, tinylid) | "it" | "en" | "es" | "pt"
inserter_backend = "auto"   # "auto" (default: dotoolc -> ydotool) | "dotool" | "ydotool"
mode = "auto_flush"         # "auto_flush" (default) | "batch"

# Tuning VAD (valori consigliati su mavek-pc)
min_speech_rms = 0.006
silence_flush_ms = 1000
pre_roll_ms = 450
post_roll_ms = 450
vad_debug = false
```

## Fallback `parakeet-cli` (opzionale)
Compila `parakeet-cli` da `whisper.cpp v1.9.6` (solo CPU) e scarica `ggml-parakeet-tdt-0.6b-v3-q8_0.bin` (~638 MB), poi imposta `stt_backend = "parakeet"` in `config.toml`.
Per compilare senza `tinyasr`:
```bash
cargo build --release --no-default-features
```

## Test
```bash
cargo check
cargo check --no-default-features
cargo test
```

## Documentazione
- [docs/adr/](docs/adr/) - Decisioni architetturali (ADR)
- [docs/design-auto-flush.md](docs/design-auto-flush.md) - Design pipeline `AutoFlush` / VAD
- [docs/poc-tinyasr.md](docs/poc-tinyasr.md) - POC e benchmark comparativo `TinyASR` vs `parakeet-cli`
- [AGENTS.md](AGENTS.md) - Regole specifiche del repository per agenti AI
