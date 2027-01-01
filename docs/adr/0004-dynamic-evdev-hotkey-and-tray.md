# ADR 0004: Discovery dinamica tastiere evdev e tray icon minimale

- **Stato:** Accettata
- **Data:** 2026-12-31

## Contesto
I percorsi `/dev/input/eventX` cambiano al boot, all'hotplug e dopo lo sleep delle tastiere wireless. Inoltre vanno ignorati i device virtuali generati da `dotool`/`ydotool`/`uinput`.

## Decisione
- **Mai** salvare o hardcodare `/dev/input/eventX`: eseguire discovery dinamica da `/dev/input` + `/sys/class/input/*/device/{name,capabilities/key}`, escludendo device virtuali (`ydotool`, `dotool`, `uinput`, `virtual`).
- Gestire la riconnessione automatica in caso di errore/sleep del device tastiera.
- Hotkey globale in modalita' **toggle** (default `Scroll Lock`, codice `70`, configurabile in `config.toml`).
- Feedback utente affidato a una **tray icon `StatusNotifierItem` (`ksni`)** con 3 stati (`Idle` verde, `Recording` rosso, `Transcribing` blu) e menu essenziale (`Avvia/Ferma`, `Lingua` solo con `TinyASR`, `Esci`).
- Nessun file audio persistente: i WAV temporanei in `/tmp/` vengono rimossi subito dopo ogni trascrizione e allo shutdown (`SIGINT`/`SIGTERM`).
