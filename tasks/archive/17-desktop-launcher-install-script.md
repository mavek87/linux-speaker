# Task 17 - Launcher desktop GNOME/KDE (icona SVG + `.desktop` + `scripts/install.sh`)

## Obiettivo
Rendere `ubuntu-speaker` avviabile e fissabile sulla dock (laterale o inferiore su Ubuntu GNOME, pannello su KDE e qualsiasi altro DE compatibile FreeDesktop/XDG) tramite:
- icona vettoriale SVG arancione con `S` bianca (coerente con la tray icon del Task 09);
- file `.desktop` conforme allo standard XDG Desktop Entry;
- script Bash idempotente `scripts/install.sh` (con supporto `--uninstall`) che installa binario, icona e launcher in `~/.local/`.

## Perimetro (file consentiti)
- **Nuovi file:**
  - `assets/ubuntu-speaker.svg`
  - `scripts/install.sh` (eseguibile, `chmod +x`)
- **Aggiornamento doc minimo:** sezione di installazione rapida in `README.md` (senza toccare il resto).
- Non modificare `src/`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Icona SVG (`assets/ubuntu-speaker.svg`):**
   - SVG pulito 128x128 (viewBox `0 0 128 128`), quadrato arrotondato arancione (`#F57C00`) con `S` bianca centrata e spessa, leggibile sia a 16-32 px sia a 64-128 px.
2. **Script `scripts/install.sh` (`set -euo pipefail`):**
   - Funziona da qualsiasi directory di lancio (risolve `REPO_DIR` dal path dello script).
   - **Modalità default (install):**
     - controlla che esista `target/release/ubuntu-speaker` (se manca o se passato `--build`, esegue `cargo build --release`);
     - installa il binario in `~/.local/bin/ubuntu-speaker` (`install -Dm755`);
     - installa l'icona in `~/.local/share/icons/hicolor/scalable/apps/ubuntu-speaker.svg` (`install -Dm644`);
     - genera `~/.local/share/applications/ubuntu-speaker.desktop` con `Exec=<HOME>/.local/bin/ubuntu-speaker`, `Icon=ubuntu-speaker`, `Type=Application`, `Terminal=false`, `StartupNotify=false`, `Categories=AudioVideo;Audio;Utility;`, `Name=Ubuntu Speaker`, `Comment=Dettatura vocale locale IT+EN (0 MB VRAM)`;
     - aggiorna le cache in best-effort (`update-desktop-database`, `gtk-update-icon-cache` se disponibili nel `PATH`, senza fallire se assenti);
     - stampa istruzioni brevi su come fissarla sulla dock GNOME o sul pannello KDE.
   - **Modalità `--uninstall`:** rimuove i 3 file installati in `~/.local/` e aggiorna le cache in best-effort (non tocca `~/.config/ubuntu-speaker/config.toml`).
   - Supporta `--help`.
3. **Compatibilità GNOME + KDE:** nessuna dipendenza specifica di GNOME o KDE; solo percorsi standard XDG (`$XDG_DATA_HOME` con fallback `$HOME/.local/share`).
4. **Stile:** commenti/output in italiano, niente trattini Unicode (solo ASCII `-`).

## Verifica
1. Controllo sintassi Bash e validazione desktop entry:
   ```bash
   bash -n scripts/install.sh
   scripts/install.sh --help
   ```
2. Se disponibile `desktop-file-validate`, verifica il `.desktop` generato in una `HOME` temporanea:
   ```bash
   TMP_HOME=$(mktemp -d)
   HOME="$TMP_HOME" XDG_DATA_HOME="$TMP_HOME/.local/share" ./scripts/install.sh
   test -x "$TMP_HOME/.local/bin/ubuntu-speaker"
   test -f "$TMP_HOME/.local/share/icons/hicolor/scalable/apps/ubuntu-speaker.svg"
   test -f "$TMP_HOME/.local/share/applications/ubuntu-speaker.desktop"
   command -v desktop-file-validate >/dev/null && desktop-file-validate "$TMP_HOME/.local/share/applications/ubuntu-speaker.desktop" || true
   HOME="$TMP_HOME" XDG_DATA_HOME="$TMP_HOME/.local/share" ./scripts/install.sh --uninstall
   rm -rf "$TMP_HOME"
   ```
3. `cargo check` invariato (nessun file Rust modificato).
