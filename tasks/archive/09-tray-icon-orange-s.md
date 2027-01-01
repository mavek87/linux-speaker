# Task 09 - Icona tray arancione con `S` bianca

## Obiettivo
Sostituire l'attuale cerchio monocromatico della tray icon in `src/tray.rs` con un'icona quadrata arrotondata (o cerchio pieno) a **sfondo arancione con una `S` bianca centrata**, mantenendo una distinzione visiva chiara tra i 3 stati (`Idle`, `Recording`, `Transcribing`).

## Perimetro (file consentiti)
- **Solo:** `src/tray.rs`
- Non modificare `src/main.rs`, `src/state.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Aspetto base (`Idle`):** sfondo arancione (`(0xF5, 0x7C, 0x00)` o simile ben leggibile su pannelli GNOME chiari e scuri) con una **`S` bianca centrata** chiara e spessa anche a 32x32 px (e leggibile quando scalata dal pannello).
2. **Distinzione stati:** i 3 stati devono restare chiaramente distinguibili a colpo d'occhio:
   - `Idle`: arancione + `S` bianca
   - `Recording`: rosso + `S` bianca (oppure sfondo arancione + pallino rosso di stato ad alto contrasto; scegli una sola opzione pulita e documentala nel commento)
   - `Transcribing`: ambra/giallo scuro o blu/grigio scuro + `S` bianca (oppure pallino distinto)
3. **Zero dipendenze extra:** genera i pixel ARGB32 (network byte order) in memoria con logica pura (es. bitmap/SDF della `S` o griglia di pixel scalata con anti-aliasing leggero).
4. **KISS / DRY / SoC:** riusa `icon_color_for_state` (o la stessa funzione pura parametrica di rendering) senza duplicare cicli per stato.

## TDD e verifica
1. Aggiorna/aggiungi test unitari in `src/tray.rs` (`tray::tests`):
   - verifica dimensioni `32x32` e lunghezza buffer `32 * 32 * 4`;
   - verifica che i 3 stati producano icone distinte (colori o byte array diversi);
   - verifica che nell'icona `Idle` esistano sia pixel arancioni di sfondo sia pixel bianchi centrati della `S` (opachi).
2. Esegui:
   ```bash
   cargo check
   cargo test tray::tests
   ```
3. Non modificare `DECISIONS.md` né la kanban: riporta solo cosa hai scelto per distinguere gli stati e l'esito dei test (la verifica visiva su GNOME verrà fatta in Review).
