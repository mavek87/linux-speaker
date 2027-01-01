# Task 06 - Modulo `tray.rs` (icona `ksni` 3 stati)

- **Modello consigliato:** Gemini Helium
- **Dipende da:** Task 01

## Obiettivo
Implementare la tray icon `StatusNotifierItem` / `AppIndicator` in `src/tray.rs` usando il crate `ksni`, compatibile con Ubuntu/GNOME Wayland.

## File da creare/modificare
- `Cargo.toml` (aggiunta crate `ksni`)
- `src/tray.rs`

## Specifiche
- 3 stati visivi tramite `AppState`:
  - `Idle`: tooltip `ubuntu-speaker - In attesa` (icona grigia/neutra)
  - `Recording`: tooltip `ubuntu-speaker - Registrazione in corso` (icona rossa)
  - `Transcribing`: tooltip `ubuntu-speaker - Trascrizione...` (icona gialla/ambra)
- Per evitare dipendenze da file icona esterni, generare 3 piccole icone ARGB32 in memoria (es. cerchio colorato 32x32) oppure usare icone freedesktop standard con fallback.
- Menu minimo:
  - `Avvia registrazione` (se `Idle`) / `Ferma registrazione` (se `Recording`) / disabilitato (se `Transcribing`) -> invia `AppEvent::ToggleRequested`
  - Separatore
  - `Esci` -> invia `AppEvent::QuitRequested`
- Esporre un handle per aggiornare lo stato visualizzato dalla main loop (`update_state(AppState)`).

## Criteri di accettazione
- `cargo check` e `cargo test` passano.
- Nessun `unwrap()` / `panic!` se il servizio D-Bus della tray tarda qualche millisecondo ad apparire.
