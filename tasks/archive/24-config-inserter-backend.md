# Task 24 - Config `InserterBackend` (`auto` | `dotool` | `ydotool`) in `src/config.rs`

## Obiettivo
Aggiungere in `src/config.rs` la selezione del backend di inserimento testo (`dotool` / `ydotool` / `auto`) e il percorso del binario client `ydotool`, mantenendo retrocompatibilità totale.

## Perimetro (file consentiti)
- **Solo:** `src/config.rs`
- Non modificare `src/inserter.rs`, `src/main.rs`, `Cargo.toml`, `Cargo.lock` né `AGENTS-KANBAN.md`.

## Requisiti
1. Aggiungere `pub enum InserterBackend { Auto, Dotool, Ydotool }` con `Default = InserterBackend::Auto`.
2. Aggiungere in `Config`:
   - `pub inserter_backend: InserterBackend` (default `InserterBackend::Auto`)
   - `pub ydotool_client_bin: PathBuf` (default `PathBuf::from("ydotool")`)
3. Estendere `parse_config_str` per supportare:
   - `inserter_backend`: `"auto"` | `"dotool"` | `"ydotool"` (case-insensitive; altri valori producono warning e lasciano il default `Auto`);
   - `ydotool_client_bin`: riusa `parse_path_field` (DRY);
   - `dotool_client_bin`: riusa `parse_path_field` (DRY, comodo per override manuale).
4. Aggiungere test unitari TDD in `config::tests` (default, parsing valido case-insensitive, valore invalido -> warning + default, path vuoto -> warning + default).

## Verifica
```bash
cargo check
cargo test config::tests
```
