# Task 08 - Smoke test reale e verifica finale

- **Modello consigliato:** DeepSeek V4.1 Flash (con esecuzione/conferma reale dell'utente su `mavek-pc`)
- **Dipende da:** Task 07

## Obiettivo
Verificare `ubuntu-speaker` sul campo su `mavek-pc` (Ubuntu/GNOME Wayland + PipeWire + `dotoold`) e registrare gli esiti reali.

## Checklist di test
1. Avviare `./target/release/ubuntu-speaker` e verificare che appaia la tray icon in stato `Idle`.
2. Verificare da log che siano rilevate le tastiere fisiche (es. `Logitech K800`) e esclusi i device `dotool`/`virtual`.
3. Premere `Scroll Lock`, pronunciare una frase mista italiano + inglese con lettere accentate (`è`, `à`, `ò`, `ù`), ripremere `Scroll Lock`.
4. Verificare:
   - transizione icone `Idle -> Recording -> Transcribing -> Idle`;
   - latenza percepita (~0,5 s per frase breve);
   - **0 MB VRAM** usati da `ubuntu-speaker` / `parakeet-cli` (`nvidia-smi`);
   - resa di `dotool type` su editor/browser **e** su terminale (soprattutto accenti italiani e punteggiatura).
5. Testare il menu tray (`Avvia/Ferma`, `Esci`) e `Ctrl+C` da terminale: verificare nessun processo `pw-record` orfano e nessun WAV rimasto in `/tmp`.
6. Aggiornare `DECISIONS.md` con l'esito del test di `dotool type` sugli accenti italiani.

## Criteri di accettazione
- Tutti i 6 punti della checklist verificati e documentati in `DECISIONS.md`.
