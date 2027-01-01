# Task 10 - Auto-flush sulle pause (VAD / RMS): grill-me e design

## Obiettivo
Progettare l'evoluzione a priorità 1 della [ROADMAP.md](../ROADMAP.md): trascrivere e inserire il testo **mentre l'utente parla**, facendo auto-flush sulle pause naturali senza rompere la modalità batch attuale né aumentare la VRAM (**0 MB VRAM**).

> **ATTENZIONE: nessuno sviluppo in questo task.** Prima di scrivere una sola riga di codice, il modello designato deve eseguire un'intervista **`grill-me`** approfondita con l'utente e produrre un documento di design condiviso.

## Perimetro (file consentiti)
- In questo task **non** modificare file in `src/`, `Cargo.toml` né `Cargo.lock`.
- Output atteso: proposta di design (es. nuovo file `docs/design-auto-flush.md` o sezione concordata) + scomposizione in task atomici da proporre all'orchestrator per [AGENTS-KANBAN.md](../AGENTS-KANBAN.md).

## Punti obbligatori per la fase `grill-me`
1. **Cattura audio continua:** continuare con `pw-record` leggendo un file che cresce vs leggere PCM grezzo da `stdout` (`-`) in streaming? Quali rischi di buffering/race?
2. **Rilevamento pause (VAD):** semplice soglia RMS/energia con finestra mobile + durata minima silenzio (es. 0,8-1,0 s) o altro approccio leggero? Come calibrarla al microfono/rumore di fondo dell'utente?
3. **Soglia minima e massima dei segmenti:** durata minima per non trascrivere colpi di tosse/respiri (es. 0,4-0,5 s) e durata massima forzata se l'utente parla senza pause?
4. **Taglio del WAV / overlap:** come evitare di tagliare a metà la prima o l'ultima sillaba (padding pre/post segmento)? Serve un piccolo pre-roll in memoria?
5. **Ordine di inserimento e concorrenza:** coda FIFO dei segmenti verso un singolo worker `parakeet-cli`, oppure serializzazione rigida? Come gestire lo stato `Recording` / `Transcribing` nella tray mentre l'utente continua a parlare?
6. **Latenza `parakeet-cli`:** bastano i ~0,30 s di load per segmento on-demand o serve già valutare `libparakeet.so` caldo in RAM?
7. **Punteggiatura e spazi tra segmenti:** come evitare spazi doppi, maiuscole errate a metà frase o frammenti strani di Parakeet quando un segmento è breve?
8. **Fallback / switch modalità:** mantenere la modalità toggle batch attuale come fallback configurabile o sostituirla?
9. **Testabilità (TDD):** come testare la logica pura (RMS, state machine del VAD, slicing buffer, sanitizzazione congiunzioni tra segmenti) con audio sintetico in memoria senza microfono reale?

## Criteri di chiusura
- Tutte le decisioni principali chiuse via `grill-me` con l'utente.
- Documento di design scritto in modo chiaro, minimale (**KISS, YAGNI, DRY, SoC**) e senza trattini Unicode.
- Lista di task atomici pronti (con file disgiunti e stima fascia modello) consegnata all'orchestrator per aggiornare la kanban.
