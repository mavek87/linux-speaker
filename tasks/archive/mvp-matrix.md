# AGENTS_MATRIX.md - Assegnazione Task per Modello

Strategia per risparmiare crediti: task meccanici/isolati ai modelli economici o locali (`Qwen4`, `DeepSeek V4.1 Flash`), integrazione `evdev`/tray a `Gemini Helium`, orchestrazione concorrente e review finale a `Gemini Neon`.

## Tabella proprietà task

| ID | Task | File | Dipende da | Stato | Modello consigliato | Motivazione |
|---|---|---|---|---|---|---|
| 01 | Scaffold Cargo + `config.rs` + `state.rs` | [01-scaffold-cargo-and-config.md](01-scaffold-cargo-and-config.md) | - | ✅ Fatto | **Qwen4 locale** *(o DeepSeek V4.1 Flash)* | Boilerplate puro, tipi semplici e test unitari deterministici |
| 02 | `audio.rs` (`pw-record` start/stop + SIGINT) | [02-audio-recorder-pw-record.md](02-audio-recorder-pw-record.md) | 01 | ✅ Fatto | **DeepSeek V4.1 Flash** *(o Qwen4 locale)* | Wrapper singolo sottoprocesso con gestione pulita SIGINT |
| 03 | `transcribe.rs` (`Transcriber` + `parakeet-cli`) | [03-transcriber-parakeet-cli.md](03-transcriber-parakeet-cli.md) | 01 | ✅ Fatto | **Qwen4 locale** *(o DeepSeek V4.1 Flash)* | Trait pulito + chiamata CLI ben specificata + test unitari |
| 04 | `inserter.rs` (`TextInserter` + `dotoolc type`) | [04-text-inserter-dotool.md](04-text-inserter-dotool.md) | 01 | ✅ Fatto | **DeepSeek V4.1 Flash** *(o Qwen4 locale)* | Wrapper stdin su `dotoolc` + verifica accenti italiani |
| 05 | `hotkey.rs` (discovery `/dev/input` + `evdev`) | [05-keyboard-discovery-and-hotkey.md](05-keyboard-discovery-and-hotkey.md) | 01 | ✅ Fatto | **Gemini Helium** | Parsing sysfs/evdev Linux, multi-tastiera, filtraggio virtual device, debounce `value == 1` |
| 06 | `tray.rs` (`ksni` StatusNotifierItem 3 stati) | [06-tray-icon-ksni.md](06-tray-icon-ksni.md) | 01 | ✅ Fatto | **Gemini Helium** | Integrazione D-Bus/SNI su GNOME Wayland (sensibile a versioni crate `ksni`) |
| 07 | `main.rs` (orchestrazione, thread, canali, shutdown) | [07-orchestrator-state-machine.md](07-orchestrator-state-machine.md) | 01-06 | ✅ Fatto | **Gemini Neon** | Integrazione finale tra thread `evdev`, `ksni`, worker STT e signal handling |
| 08 | Smoke test end-to-end + verifica accenti + doc | [08-smoke-test-and-docs.md](08-smoke-test-and-docs.md) | 07 | ✅ Fatto | **DeepSeek V4.1 Flash** *(verifica finale utente)* | Checklist pratica, test reali su desktop, aggiornamento esito in `DECISIONS.md` |

## Ordine di esecuzione consigliato
1. **Fase 1:** `01` (prerequisito per tutti)
2. **Fase 2 (parallelizzabile):** `02`, `03`, `04`, `05`, `06` in parallelo
3. **Fase 3:** `07` (integrazione + `cargo test` + `cargo build --release`)
4. **Fase 4:** `08` (test reale su `mavek-pc` con `Scroll Lock`)

## Regole comuni per tutti gli agenti
- Seguire **KISS**, **YAGNI**, **DRY** e **SoC/SRP** (vedi anche [AGENTS.md](../../AGENTS.md)).
- Non aggiungere dipendenze esterne non previste dal task.
- Non toccare `/opt/WhisperCpp` né `/dev/input` durante i test unitari (usare funzioni pure e mock/test temporanei).
- Chiudere ogni task eseguendo `cargo check` e `cargo test`.
- Nei file `.md`, commenti e log: niente trattini Unicode (`–` / `—`), usare solo ASCII `-` o punteggiatura standard.
