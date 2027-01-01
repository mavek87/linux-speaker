# ADR 0001: Architettura nativa Rust con vincolo 0 MB VRAM

- **Stato:** Accettata
- **Data:** 2026-12-31

## Contesto
`linux-speaker` e' una mini-app Linux per dettatura vocale locale (Wayland/X11 + PipeWire, testata su Ubuntu GNOME) che deve convivere sullo stesso sistema con carichi GPU locali (`llama.cpp` / `llama-router` su 6 GB VRAM) senza causare conflitti di memoria o OOM.

## Decisione
- Sviluppare l'applicazione come binario nativo **Rust** minimale (`linux-speaker`), con consumo RAM ridotto, avvio istantaneo e zero runtime esterni (niente JVM, niente venv Python).
- Mantenere l'inferenza STT rigorosamente su **CPU** (**0 MB VRAM** sempre, sia in idle sia durante la trascrizione).
- Limitare l'interfaccia utente a **tray icon** e **hotkey globale**, senza UI di configurazione complessa.

## Alternative scartate
- *Estendere VoskDemo (Java/JavaFX):* ~250 MB di JVM sempre in RAM e codebase piu' ampio.
- *Prototipo Python:* dipendenze venv/GTK/AppIndicator piu' fragili.
