# Task 25 - `YdotoolTypeInserter` + auto-detection (`dotoolc` -> `ydotool`) in `src/inserter.rs`

## Obiettivo
Aggiungere il backend `YdotoolTypeInserter` (dietro il trait `TextInserter` esistente) e gli helper puri di auto-detection nel `PATH`, mantenendo intatto `DotoolTypeInserter` (zero dipendenze Cargo extra).

## Perimetro (file consentiti)
- **Solo:** `src/inserter.rs`
- Non modificare `src/config.rs`, `src/main.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. **Helper puro `build_ydotool_type_args(text: &str) -> Vec<String>`:**
   - sostituisce `\r` e `\n` interni con spazi e aggiunge uno spazio finale (come `format_dotool_type_command`, estraendo un piccolo helper puro `normalize_text_for_typing(text: &str) -> String` riusato da entrambi, DRY);
   - ritorna `vec!["type".to_string(), "--".to_string(), format!("{cleaned} ")]` (il `--` evita problemi se una frase inizia con `-`).
2. **Struct `YdotoolTypeInserter`:**
   - campo `pub ydotool_client_bin: PathBuf`;
   - implementa `TextInserter`: se `text.trim().is_empty()` ritorna `Ok(())`; altrimenti esegue `Command::new(&self.ydotool_client_bin).args(build_ydotool_type_args(text))`, controllando `status.success()` e riportando `stderr` in caso d'errore.
3. **Helper puro/sottile di ricerca nel `PATH`:**
   - `pub fn is_binary_available(bin: &Path) -> bool`:
     - se `bin` contiene separatori di path (`is_absolute()` o più componenti), controlla `bin.is_file()`;
     - altrimenti cerca `dir.join(bin)` nelle directory della variabile d'ambiente `PATH`.
   - `pub fn detect_inserter_kind(dotool_bin: &Path, ydotool_bin: &Path) -> Option<&'static str>`:
     - preferisce `"dotool"` (default già verificato con accenti italiani su `mavek-pc`), poi fallback `"ydotool"`, altrimenti `None`.
4. **TDD:** test unitari in `inserter::tests` (mantenendo tutti i test esistenti) per `normalize_text_for_typing`, `build_ydotool_type_args` (incluso testo che inizia con `-` e accenti IT), `testo_vuoto_non_invoca_ydotool`, `errore_se_ydotool_non_esiste`, `is_binary_available` su file temporaneo/inesistente.

## Verifica
```bash
cargo check
cargo test inserter::tests
```
