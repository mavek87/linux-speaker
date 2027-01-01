//! Insertion of transcribed text into the active field (Task 04, Task 25).
//!
//! `TextInserter` trait + `dotoolc type` and `ydotool type` implementations,
//! plus pure auto-detection helpers for the `PATH`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Trait for inserting text into the active field.
pub trait TextInserter: Send + Sync {
    fn insert(&self, text: &str) -> Result<(), String>;
}

/// MVP implementation: sends `type <text> \n` to `dotoolc` stdin.
#[derive(Debug, Clone)]
pub struct DotoolTypeInserter {
    pub dotool_client_bin: PathBuf,
}

/// Alternative implementation based on `ydotool type -- <text> `.
#[derive(Debug, Clone)]
pub struct YdotoolTypeInserter {
    pub ydotool_client_bin: PathBuf,
}

/// Normalizes the text to type by replacing internal `\r` and `\n` with spaces.
pub fn normalize_text_for_typing(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// Formats the payload for `dotoolc`:
/// - replaces internal `\r` and `\n` with spaces;
/// - appends a trailing space to separate consecutive dictations;
/// - ends with `\n`.
pub fn format_dotool_type_command(text: &str) -> String {
    let cleaned = normalize_text_for_typing(text);
    format!("type {cleaned} \n")
}

/// Builds the arguments for `ydotool`:
/// `["type", "--", "<cleaned text> "]`.
/// The `--` separator prevents text starting with `-` from being treated as a flag.
pub fn build_ydotool_type_args(text: &str) -> Vec<String> {
    let cleaned = normalize_text_for_typing(text);
    vec!["type".to_string(), "--".to_string(), format!("{cleaned} ")]
}

/// Checks whether a path points to an executable regular file (on Unix).
fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Checks whether a binary is available as an explicit executable file or in the `PATH`.
pub fn is_binary_available(bin: &Path) -> bool {
    if bin.as_os_str().is_empty() {
        return false;
    }

    if bin.is_absolute() || bin.components().count() > 1 {
        return is_executable_file(bin);
    }

    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };

    std::env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(bin)))
}

/// Detects the preferred available backend: `"dotool"` first, then `"ydotool"`.
pub fn detect_inserter_kind(dotool_bin: &Path, ydotool_bin: &Path) -> Option<&'static str> {
    if is_binary_available(dotool_bin) {
        Some("dotool")
    } else if is_binary_available(ydotool_bin) {
        Some("ydotool")
    } else {
        None
    }
}

fn check_process_output(bin: &Path, output: Output) -> Result<(), String> {
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "{} exited with {}: {}",
            bin.display(),
            output.status,
            stderr.trim()
        ))
    }
}

impl TextInserter for DotoolTypeInserter {
    fn insert(&self, text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }

        let payload = format_dotool_type_command(text);
        let mut child = Command::new(&self.dotool_client_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                format!(
                    "failed to start {}: {e}",
                    self.dotool_client_bin.display()
                )
            })?;

        let mut write_err: Option<String> = None;
        if let Some(mut stdin) = child.stdin.take() {
            if let Err(e) = stdin.write_all(payload.as_bytes()) {
                write_err = Some(format!(
                    "failed to write stdin to {}: {e}",
                    self.dotool_client_bin.display()
                ));
            }
            // Close the pipe to the child even on error.
            drop(stdin);
        }

        // Always wait for the process to collect stderr and avoid zombies.
        let output = child.wait_with_output().map_err(|e| {
            format!(
                "waiting for {} failed: {e}",
                self.dotool_client_bin.display()
            )
        })?;

        if let Some(err) = write_err {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr = stderr.trim();
            if stderr.is_empty() {
                return Err(err);
            }
            return Err(format!("{err}; stderr: {stderr}"));
        }

        check_process_output(&self.dotool_client_bin, output)
    }
}

impl TextInserter for YdotoolTypeInserter {
    fn insert(&self, text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }

        let output = Command::new(&self.ydotool_client_bin)
            .args(build_ydotool_type_args(text))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| {
                format!(
                    "failed to start {}: {e}",
                    self.ydotool_client_bin.display()
                )
            })?;

        check_process_output(&self.ydotool_client_bin, output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatta_testo_normale_con_spazio_finale() {
        assert_eq!(format_dotool_type_command("ciao mondo"), "type ciao mondo \n");
    }

    #[test]
    fn formatta_testo_vuoto_e_whitespace() {
        assert_eq!(format_dotool_type_command(""), "type  \n");
        assert_eq!(format_dotool_type_command("   "), "type     \n");
    }

    #[test]
    fn formatta_newline_interni_come_spazi() {
        assert_eq!(
            format_dotool_type_command("prima riga\nseconda riga\rterza"),
            "type prima riga seconda riga terza \n"
        );
    }

    #[test]
    fn formatta_accenti_italiani() {
        let payload = format_dotool_type_command("Perché è così: à, ò, ù");
        assert_eq!(payload, "type Perché è così: à, ò, ù \n");
        assert!(payload.contains('è'));
        assert!(payload.contains('à'));
        assert!(payload.contains('ò'));
        assert!(payload.contains('ù'));
    }

    #[test]
    fn testo_vuoto_o_whitespace_non_invoca_dotoolc() {
        let inserter = DotoolTypeInserter {
            dotool_client_bin: PathBuf::from("/binario/inesistente-dotoolc"),
        };
        assert_eq!(inserter.insert(""), Ok(()));
        assert_eq!(inserter.insert("   \n\t  "), Ok(()));
    }

    #[test]
    fn errore_se_binario_non_esiste() {
        let inserter = DotoolTypeInserter {
            dotool_client_bin: PathBuf::from("/binario/inesistente-dotoolc"),
        };
        let err = inserter.insert("ciao").expect_err("should fail");
        assert!(err.contains("/binario/inesistente-dotoolc"));
    }

    #[test]
    fn normalize_text_sostituisce_newline_e_carriage_return() {
        assert_eq!(
            normalize_text_for_typing("prima\nseconda\rterza"),
            "prima seconda terza"
        );
        assert_eq!(normalize_text_for_typing("ciao mondo"), "ciao mondo");
        assert_eq!(normalize_text_for_typing(""), "");
    }

    #[test]
    fn build_ydotool_type_args_base_e_trattino_iniziale() {
        assert_eq!(
            build_ydotool_type_args("ciao mondo"),
            vec!["type".to_string(), "--".to_string(), "ciao mondo ".to_string()]
        );
        assert_eq!(
            build_ydotool_type_args("-n testo che inizia con trattino"),
            vec![
                "type".to_string(),
                "--".to_string(),
                "-n testo che inizia con trattino ".to_string()
            ]
        );
    }

    #[test]
    fn build_ydotool_type_args_newline_e_accenti_italiani() {
        assert_eq!(
            build_ydotool_type_args("Perché è così:\nà, ò, ù\r!"),
            vec![
                "type".to_string(),
                "--".to_string(),
                "Perché è così: à, ò, ù ! ".to_string()
            ]
        );
    }

    #[test]
    fn testo_vuoto_non_invoca_ydotool() {
        let inserter = YdotoolTypeInserter {
            ydotool_client_bin: PathBuf::from("/binario/inesistente-ydotool"),
        };
        assert_eq!(inserter.insert(""), Ok(()));
        assert_eq!(inserter.insert("   \n\t  "), Ok(()));
    }

    #[test]
    fn errore_se_ydotool_non_esiste() {
        let inserter = YdotoolTypeInserter {
            ydotool_client_bin: PathBuf::from("/binario/inesistente-ydotool"),
        };
        let err = inserter.insert("ciao").expect_err("should fail");
        assert!(err.contains("/binario/inesistente-ydotool"));
    }

    #[test]
    fn is_binary_available_su_file_temporaneo_e_inesistente() {
        let temp_path = std::env::temp_dir().join(format!(
            "linux-speaker-test-bin-{}",
            std::process::id()
        ));
        std::fs::write(&temp_path, b"").expect("create temporary file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let not_exec = is_binary_available(&temp_path);
            assert!(!not_exec);
            std::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o755))
                .expect("set executable permissions");
        }
        let exists = is_binary_available(&temp_path);
        let _ = std::fs::remove_file(&temp_path);

        assert!(exists);
        assert!(!is_binary_available(&temp_path));
        assert!(!is_binary_available(Path::new("/binario/inesistente-linux-speaker")));
        assert!(!is_binary_available(Path::new("")));
    }

    #[test]
    fn detect_inserter_kind_rispetta_priorita_dotool_poi_ydotool() {
        let pid = std::process::id();
        let dotool_tmp = std::env::temp_dir().join(format!("linux-speaker-dotool-{pid}"));
        let ydotool_tmp = std::env::temp_dir().join(format!("linux-speaker-ydotool-{pid}"));
        let missing = Path::new("/binario/inesistente-linux-speaker");

        std::fs::write(&dotool_tmp, b"").expect("create temporary dotool");
        std::fs::write(&ydotool_tmp, b"").expect("create temporary ydotool");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&dotool_tmp, perms.clone())
                .expect("temporary dotool permissions");
            std::fs::set_permissions(&ydotool_tmp, perms)
                .expect("temporary ydotool permissions");
        }

        let both = detect_inserter_kind(&dotool_tmp, &ydotool_tmp);
        let only_ydotool = detect_inserter_kind(missing, &ydotool_tmp);
        let none = detect_inserter_kind(missing, missing);

        let _ = std::fs::remove_file(&dotool_tmp);
        let _ = std::fs::remove_file(&ydotool_tmp);

        assert_eq!(both, Some("dotool"));
        assert_eq!(only_ydotool, Some("ydotool"));
        assert_eq!(none, None);
    }
}
