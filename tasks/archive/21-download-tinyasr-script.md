# Task 21 - Script download modelli `TinyASR` (`scripts/download-tinyasr-models.sh`)

## Obiettivo
Creare uno script Bash semplice e idempotente per scaricare e decomprimere i modelli `TinyASR` (~34 MB compressi -> ~38 MB decompressi) nella directory XDG standard `~/.local/share/ubuntu-speaker/models/`.

## Perimetro (file consentiti)
- **Nuovo file:** `scripts/download-tinyasr-models.sh` (`chmod +x`)
- **Aggiornamento doc minimo:** aggiungere 3-4 righe nella sezione modelli di `README.md`.
- Non modificare `src/`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Script `scripts/download-tinyasr-models.sh` (`set -euo pipefail`):**
   - Directory destinazione: `${XDG_DATA_HOME:-$HOME/.local/share}/ubuntu-speaker/models` (creata con `mkdir -p`).
   - File da scaricare da `https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/`:
     - `en-es-it-pt.tzf.gz` -> decompresso in `en-es-it-pt.tzf`
     - `silero_vad.onnx.gz` -> decompresso in `silero_vad.onnx`
   - Idempotenza: se il file decompresso esiste già ed è non vuoto (salvo `--force`), salta il download con messaggio chiaro.
   - Scarica in file temporaneo `.part` e sposta atomicamente solo a decompressione riuscita (niente file corrotti se interrotto).
   - Supporta `--force` e `--help`.
   - Usa `curl -fL` e `gzip -dc` (dipendenze standard Ubuntu/Debian).
   - Stampa alla fine i percorsi pronti e le 2 righe di esempio per attivare `stt_backend = "tinyasr"` in `~/.config/ubuntu-speaker/config.toml`.
2. **Stile:** italiano, niente trattini Unicode (solo ASCII `-`).

## Verifica
```bash
bash -n scripts/download-tinyasr-models.sh
./scripts/download-tinyasr-models.sh --help
cargo check
```
(Non è necessario scaricare file nella `HOME` reale durante il test se non richiesto; opzionalmente verificare la logica in `mktemp -d`.)
