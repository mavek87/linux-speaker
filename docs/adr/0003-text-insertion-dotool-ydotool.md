# ADR 0003: Inserimento testo via dotoolc/ydotool con auto-detection

- **Stato:** Accettata
- **Data:** 2026-12-31

## Contesto
Il testo trascritto deve essere inserito nell'applicazione attiva (editor, browser, terminale) su Wayland e X11 senza sporcare gli appunti dell'utente e senza dover distinguere `Ctrl+V` da `Ctrl+Shift+V` nei terminali.

## Decisione
- Isolare l'inserimento dietro il trait `TextInserter`.
- Supportare **`dotoolc type`** (scelta principale, verificata con accenti italiani `è à ò ù`, punteggiatura e `/`) e **`ydotool`** come alternativa compatibile.
- Usare `inserter_backend = "auto"` come default: rileva automaticamente `dotoolc` e, se assente, ripiega su `ydotool` (forzabile con `"dotool"` o `"ydotool"` in `config.toml`).
- Aggiungere uno spazio finale dopo ogni testo inserito per separare dettature consecutive.

## Alternative documentate
- *`wl-copy` + `Ctrl+V`:* istantaneo su testi lunghi ma sovrascrive la clipboard e richiede `Ctrl+Shift+V` nei terminali.
- *`wl-copy` + `Ctrl+V` con restore clipboard:* piu' complesso e resta il caso speciale del terminale.
