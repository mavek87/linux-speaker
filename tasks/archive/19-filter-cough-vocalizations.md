# Task 19 - Filtro tosse / vocalizzazioni spurie in `src/transcribe.rs`

## Obiettivo
Evitare che un colpo di tosse o uno schiarimento di gola a soglia bassa (`min_speech_rms = 0.006`) venga trascritto e digitato come vocalizzazione spuria (es. `"Aaa"`, `"Ahah"`, `"Haha"`, `"Ehm"`, `"Uh"`), senza compromettere le parole reali pronunciate a voce bassa.

## Perimetro (file consentiti)
- **Solo:** `src/transcribe.rs`
- Non modificare `src/vad.rs`, `src/config.rs`, `src/main.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. Aggiungere un helper puro `is_spurious_vocalization(text: &str) -> bool` in `src/transcribe.rs`:
   - normalizza il testo rimuovendo punteggiatura esterna/interna e convertendo in minuscolo;
   - ritorna `true` SOLO quando l'intero segmento consiste di una singola vocalizzazione/onomatopea spuria (o ripetizione della stessa vocalizzazione), in particolare:
     - ripetizioni di una sola vocale o suono di tosse/risata: es. `"a"`, `"aa"`, `"aaa"`, `"ah"`, `"ahh"`, `"ahah"`, `"ahahah"`, `"ha"`, `"haha"`, `"hahaha"`, `"eh"`, `"ehm"`, `"uh"`, `"uhm"`, `"hm"`, `"hmm"`, `"mm"`, `"mmm"`, `"oh"`, `"uff"`;
   - **NON** deve mai scartare parole reali italiane o inglesi brevi come `"ok"`, `"si"`, `"sì"`, `"no"`, `"va"`, `"bene"`, `"ciao"`, `"e"`, `"o"`, `"a"` seguito da parole reali, numeri (`"42"`), o frasi che contengono `"ehm"` insieme ad altre parole (es. `"Ehm allora andiamo"` deve restare `Some(...)`).
2. Integrare `is_spurious_vocalization` dentro `sanitize_segment_text(raw: &str) -> Option<String>`: se `is_spurious_vocalization(&s)` è `true`, ritorna `None`.
3. Mantenere intatti `Transcriber`, `ParakeetCliTranscriber`, `clean_transcript` e tutti i test esistenti.

## TDD e verifica
1. Scrivi prima i test unitari in `src/transcribe.rs` (`transcribe::tests`):
   - vocalizzazioni spurie isolate (`"Aaa"`, `"AAA!"`, `"Ahah."`, `"Hahaha"`, `"Ehm..."`, `"Uh"`, `"Hmm"`) -> `None`;
   - parole brevi reali (`"ok"`, `"sì"`, `"no"`, `"42"`, `"ciao"`) -> `Some(...)`;
   - frasi reali che iniziano con `"Ehm"` o `"Ah"` (`"Ehm, alcune cose rimangono"`, `"Ah ok va bene"`) -> `Some(...)`.
2. Esegui:
   ```bash
   cargo check
   cargo test transcribe::tests
   ```
