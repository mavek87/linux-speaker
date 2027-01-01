# Task 04 - Modulo `inserter.rs` (`TextInserter` + `dotoolc type`)

- **Modello consigliato:** DeepSeek V4.1 Flash (o Qwen4 locale)
- **Dipende da:** Task 01

## Obiettivo
Implementare il trait `TextInserter` e l'implementazione MVP `DotoolTypeInserter` in `src/inserter.rs`.

## File da creare/modificare
- `src/inserter.rs`

## Specifiche
- Trait:
  ```rust
  pub trait TextInserter: Send + Sync {
      fn insert(&self, text: &str) -> Result<(), String>;
  }
  ```
- Struct `DotoolTypeInserter { dotool_client_bin: PathBuf }`.
- Se `text.trim()` è vuoto, ritorna `Ok(())` senza invocare `dotoolc`.
- Formatta il payload su stdin con `format_dotool_type_command(text: &str) -> String`:
  - sostituisce eventuali `\r` / `\n` interni in spazi (così non invia `Enter` indesiderati nel terminale o nell'editor);
  - aggiunge **uno spazio finale** al testo pulito (così due dettature consecutive non si attaccano);
  - produce `"type <testo_pulito> \n"`.
- Esegue `dotoolc` passando quel payload su `stdin`, verificando l'exit status e includendo `stderr` in caso di errore.

## Criteri di accettazione
- `cargo check` e `cargo test` passano.
- Test unitari verificano testo normale, testo vuoto/whitespace, newline interni e caratteri accentati italiani (`è`, `à`, `ò`, `ù`).
