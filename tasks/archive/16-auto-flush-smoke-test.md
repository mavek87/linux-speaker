# Task 16 - Smoke test `AutoFlush` su `mavek-pc` + tuning `config.toml` + doc

## Obiettivo
Verificare sul campo su `mavek-pc` (Ubuntu GNOME Wayland + PipeWire + `dotoold`) il funzionamento end-to-end della modalità `AutoFlush`, tarare eventualmente i default in `~/.config/ubuntu-speaker/config.toml` insieme all'utente e aggiornare la documentazione di progetto.

## Perimetro (file consentiti)
- **Solo:** `DECISIONS.md` e `ROADMAP.md` (eventuali fix al codice emersi dai test vanno segnalati all'orchestrator come task separati, senza modificare `src/` in questo task).
- Non modificare `AGENTS-KANBAN.md`.

## Dipendenze
- Richiede **Task 15** completato e tutti i test unitari verdi (`cargo test`).

## Checklist di verifica su `mavek-pc`
1. **Build release e test:**
   ```bash
   cargo test
   cargo build --release
   ```
2. **Dettatura continua in `AutoFlush` (test utente reale):**
   - Avvia `./target/release/ubuntu-speaker` (opzionalmente con `vad_debug = true` in `~/.config/ubuntu-speaker/config.toml` per osservare `rms` e `noise_floor` reali del microfono).
   - Premi `Scroll Lock`, pronuncia 3 frasi con pausa naturale (~1 s) tra una e l'altra: verifica che ogni frase compaia nel campo attivo nell'ordine giusto mentre il microfono resta aperto e la tray resta in `Recording`.
   - Premi `Scroll Lock` per fermare: verifica transizione `Transcribing -> Idle` e inserimento dell'eventuale ultima frase.
3. **Casi limite:**
   - Colpo di tosse / rumore breve (< 400 ms): nessun testo spurio inserito.
   - Monologo lungo senza pause (> 20 s): verifica taglio smart senza blocco.
   - Fallback `mode = "batch"` in `~/.config/ubuntu-speaker/config.toml`: verifica che la modalità batch continui a funzionare come nell'MVP.
4. **Risorse e pulizia:**
   - `nvidia-smi` durante trascrizione: conferma **0 MB VRAM** usati da `ubuntu-speaker` / `parakeet-cli`.
   - `Ctrl+C` durante `Recording`: nessun `pw-record` orfano e nessun `/tmp/ubuntu-speaker-seg-*.wav` residuo.
5. **Documentazione:**
   - Aggiungi una sezione in `DECISIONS.md` con l'esito dello smoke test `AutoFlush` e gli eventuali parametri consigliati emersi dal tuning.
   - Spunta la voce `Auto-flush sulle pause` in `ROADMAP.md`.
   - Rispetta lo stile del repo: italiano, niente trattini Unicode (usa solo ASCII `-`).
