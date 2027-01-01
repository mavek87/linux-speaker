# Task 14 - Sanitizzazione testo segmenti (`sanitize_segment_text`)

## Obiettivo
Aggiungere in `src/transcribe.rs` una funzione pura `sanitize_segment_text` per pulire i segmenti brevi prodotti in modalità `AutoFlush`, evitando spazi doppi o punteggiatura isolata spuria senza alterare maiuscole o nomi propri (vedi [design-auto-flush.md](../docs/design-auto-flush.md), sezione 7).

## Perimetro (file consentiti)
- **Solo:** `src/transcribe.rs`
- Non modificare `src/main.rs`, `src/inserter.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. Mantenere invariati il trait `Transcriber`, `ParakeetCliTranscriber` e `clean_transcript`.
2. Aggiungere `pub fn sanitize_segment_text(raw: &str) -> Option<String>`:
   - riusa `clean_transcript(raw)` (DRY);
   - collassa qualsiasi sequenza di whitespace (`split_whitespace().collect::<Vec<_>>().join(" ")`) in un singolo spazio;
   - se il risultato è vuoto oppure non contiene almeno un carattere alfanumerico (`!s.chars().any(|c| c.is_alphanumeric())`), ritorna `None`;
   - altrimenti ritorna `Some(s)` preservando esattamente maiuscole, accenti italiani e punteggiatura interna.

## TDD e verifica
1. Scrivi prima i test unitari in `src/transcribe.rs` (`transcribe::tests`) mantenendo i test esistenti:
   - testo normale con spazi doppi, tab e newline -> singolo spazio, maiuscole invariate;
   - accenti italiani e termini tecnici (`Perché Docker, GitHub e città!`) preservati;
   - output vuoto o solo whitespace -> `None`;
   - sola punteggiatura (`"."`, `"..."`, `","`, `"- ? !"`) -> `None`;
   - numero o parola breve alfanumerica (`"ok"`, `"42"`) -> `Some(...)`.
2. Esegui:
   ```bash
   cargo check
   cargo test transcribe::tests
   ```
