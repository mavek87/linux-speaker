# Task 18 - POC e benchmark sul campo di `TelegramMessenger/TinyASR` (`en-es-it-pt`)

## Obiettivo
Valutare sul campo `TelegramMessenger/TinyASR` (`dkaraush/tinyasr`, pack `en-es-it-pt.tzf.gz` da ~32,2 MB, Apache-2.0, CPU-only, 0 MB VRAM, ~45 MB RAM) **prima** di toccare il codice di `ubuntu-speaker`, confrontandolo direttamente con `parakeet-cli` su:
1. accuratezza su frasi reali italiane e miste IT+EN tecniche (`commit`, `push`, `Docker Compose`, `GitHub`, accenti `è/à/ò/ù`, punteggiatura e maiuscole);
2. latenza e fluidità dello streaming parola-per-parola su CPU (`mavek-pc`);
3. **valutazione KISS/SoC:** verificare se generalizzare `ubuntu-speaker` per supportare entrambi i backend (`parakeet-cli` + `TinyASR`) resta pulito dietro un trait piccolo, oppure se lo streaming parola-per-parola con `dotoolc` (che non supporta riscritture senza backspace) complica troppo l'architettura (in quel caso **segnalarlo subito all'utente prima di scrivere codice**).

> **ATTENZIONE: solo POC isolato e report.** Non modificare `src/`, `Cargo.toml` né `Cargo.lock` in questo task.

## Perimetro (file consentiti)
- **Output nel repo:** solo un breve report di benchmark e go/no-go in `docs/poc-tinyasr.md`.
- **File temporanei del POC:** solo in `/tmp/tinyasr-poc/` (clonazione `dkaraush/tinyasr`, download `en-es-it-pt.tzf.gz`, WAV di test).
- Non modificare `src/`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Checklist del POC
1. Ispezionare il repo `https://github.com/dkaraush/tinyasr` (API Rust / CLI, dipendenze, modalità batch vs streaming, stabilità dei token emessi senza backspace).
2. Scaricare il modello `en-es-it-pt.tzf.gz` (~32,2 MB) da `TelegramMessenger/TinyASR` su Hugging Face in `/tmp/tinyasr-poc/` (modello < 100 MB).
3. Eseguire benchmark comparativo sugli stessi 3-4 campioni audio reali (italiano normale, italiano+termini tecnici EN, frase breve, monologo ~20 s) confrontando:
   - `parakeet-cli` (`ggml-parakeet-tdt-0.6b-v3-q8_0.bin`)
   - `TinyASR` (`en-es-it-pt.tzf.gz`)
   Misurando: trascrizione prodotta (qualità/errori), latenza, RAM occupata, **0 MB VRAM** confermati.
4. Valutare l'impatto architetturale su `ubuntu-speaker`:
   - **Caso A (semplice):** `TinyASR` usato dietro il trait `Transcriber` esistente (o come `StreamingTranscriber` append-only su token stabili) -> proporre design minimale + task atomici.
   - **Caso B (troppo complesso):** se l'integrazione introduce dipendenze pesanti, FFI fragile o gestione complessa di revisioni/backspace con `dotoolc`, **segnalarlo esplicitamente** nel report e fermarsi per decidere con l'utente.
5. Scrivere `docs/poc-tinyasr.md` in italiano, senza trattini Unicode (solo ASCII `-`).
