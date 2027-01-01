# Task 05 - Modulo `hotkey.rs` (discovery `/dev/input` + `evdev`)

- **Modello consigliato:** Gemini Helium
- **Dipende da:** Task 01

## Obiettivo
Implementare il rilevamento dinamico delle tastiere fisiche Linux e il listener globale multi-tastiera in `src/hotkey.rs`.

## File da creare/modificare
- `Cargo.toml` (aggiunta crate `evdev`)
- `src/hotkey.rs`

## Specifiche
- **Non hardcodare mai `/dev/input/eventX`.**
- Scansione dinamica di `/dev/input/event*`:
  - legge `/sys/class/input/<eventN>/device/name`;
  - esclude (case-insensitive) i device il cui nome contiene `ydotool`, `dotool`, `uinput` o `virtual`;
  - verifica con `evdev::Device` che il device supporti `KEY_A`, `KEY_ENTER` e `KEY_SPACE` (o `hotkey_code`);
  - apre **tutte** le tastiere fisiche leggibili trovate.
- Listener su thread dedicato (o `poll()` / `fetch_events()` non bloccante):
  - invia `AppEvent::ToggleRequested` sul canale `mpsc::Sender<AppEvent>` **solo** per `event_type == KEY`, `code == hotkey_code` e `value == 1` (press);
  - ignora `value == 0` (release) e `value == 2` (autorepeat);
  - gestisce uno `stop_flag: Arc<AtomicBool>` per uscire pulitamente allo shutdown.
- Estrarre e testare la funzione pura `is_excluded_device_name(name: &str) -> bool`.

## Criteri di accettazione
- `cargo check` e `cargo test` passano.
- Test unitari verificano l'esclusione di `dotool keyboard`, `dotool relative pointer`, `ydotool`, `virtual` e l'inclusione di `Logitech K800`, `AT Translated Set 2 keyboard`.
- Non apre `/dev/input` durante `cargo test`.
