//! Discovery dinamica delle tastiere fisiche Linux e listener globale evdev.
//!
//! Separa la logica pura (filtro nomi device, validazione `eventN`,
//! riconoscimento pressione hotkey) dal glue OS/hardware (`/dev/input`, `sysfs`,
//! `evdev::Device`).
//!
//! Vedi `docs/adr/0004-dynamic-evdev-hotkey-and-tray.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use evdev::{AttributeSetRef, Device, EventType, KeyCode};

use crate::state::AppEvent;

const DEV_INPUT_DIR: &str = "/dev/input";
const SYS_CLASS_INPUT_DIR: &str = "/sys/class/input";
const EXCLUDED_DEVICE_PATTERNS: &[&str] = &["ydotool", "dotool", "uinput", "virtual"];
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const RESCAN_INTERVAL: Duration = Duration::from_secs(2);
const RESCAN_BACKOFF_INTERVAL: Duration = Duration::from_secs(10);
const RESCAN_BACKOFF_AFTER_MISSES: u32 = 5;

/// Tastiera fisica aperta e pronta alla lettura non bloccante degli eventi evdev.
pub struct KeyboardDevice {
    pub path: PathBuf,
    pub name: String,
    pub device: Device,
}

/// Ritorna `true` se il nome del device identifica una tastiera virtuale da escludere.
///
/// Il confronto e case-insensitive e filtra `ydotool`, `dotool`, `uinput` e `virtual`.
pub fn is_excluded_device_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    EXCLUDED_DEVICE_PATTERNS
        .iter()
        .any(|pattern| lower.contains(pattern))
}

/// Ritorna `true` solo sul fronte di pressione (`value == 1`) della hotkey configurata.
///
/// Ignora release (`value == 0`), autorepeat (`value == 2`), altri codici e altri tipi di evento.
pub fn is_hotkey_press(event_type: EventType, code: u16, value: i32, hotkey_code: u16) -> bool {
    event_type == EventType::KEY && code == hotkey_code && value == 1
}

/// Verifica che il device supporti `KEY_A` + `KEY_ENTER` + `KEY_SPACE`, oppure `hotkey_code`.
pub fn has_keyboard_keys(keys: &AttributeSetRef<KeyCode>, hotkey_code: u16) -> bool {
    let has_standard_keys = keys.contains(KeyCode::KEY_A)
        && keys.contains(KeyCode::KEY_ENTER)
        && keys.contains(KeyCode::KEY_SPACE);
    has_standard_keys || keys.contains(KeyCode::new(hotkey_code))
}

fn parse_event_index(file_name: &str) -> Option<u32> {
    let suffix = file_name.strip_prefix("event")?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse::<u32>().ok()
}

fn sysfs_device_name_path(event_name: &str) -> PathBuf {
    Path::new(SYS_CLASS_INPUT_DIR)
        .join(event_name)
        .join("device")
        .join("name")
}

fn read_sysfs_device_name(event_name: &str) -> Option<String> {
    let path = sysfs_device_name_path(event_name);
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Scansiona dinamicamente `/dev/input/event*` e apre tutte le tastiere fisiche leggibili.
///
/// Non hardcoda mai `/dev/input/eventX`: legge il nome da sysfs, esclude i device virtuali
/// e verifica il supporto `EV_KEY` tramite `evdev`.
pub fn discover_keyboards(hotkey_code: u16) -> Result<Vec<KeyboardDevice>, String> {
    discover_keyboards_excluding(hotkey_code, &[], true)
}

fn discover_keyboards_excluding(
    hotkey_code: u16,
    existing_paths: &[PathBuf],
    log_open_errors: bool,
) -> Result<Vec<KeyboardDevice>, String> {
    let entries = fs::read_dir(DEV_INPUT_DIR)
        .map_err(|e| format!("Impossibile leggere {DEV_INPUT_DIR}: {e}"))?;

    let mut event_entries: Vec<(u32, String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!("[hotkey] errore lettura entry in {DEV_INPUT_DIR}: {e}");
                continue;
            }
        };
        let file_name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        if let Some(index) = parse_event_index(&file_name) {
            event_entries.push((index, file_name, entry.path()));
        }
    }

    event_entries.sort_by_key(|(index, _, _)| *index);

    let mut keyboards = Vec::new();
    for (_, event_name, path) in event_entries {
        if existing_paths.iter().any(|p| p == &path) {
            continue;
        }
        let name = read_sysfs_device_name(&event_name).unwrap_or_default();
        if !name.is_empty() && is_excluded_device_name(&name) {
            if log_open_errors {
                eprintln!("[hotkey] escluso device virtuale: {} ({name})", path.display());
            }
            continue;
        }

        let device = match Device::open(&path) {
            Ok(dev) => dev,
            Err(e) => {
                if log_open_errors {
                    eprintln!(
                        "[hotkey] impossibile aprire {} ({}): {e}",
                        path.display(),
                        display_device_name(&name)
                    );
                }
                continue;
            }
        };

        let is_keyboard = device
            .supported_keys()
            .map(|keys| has_keyboard_keys(keys, hotkey_code))
            .unwrap_or(false);
        if !is_keyboard {
            continue;
        }

        if let Err(e) = device.set_nonblocking(true) {
            eprintln!(
                "[hotkey] impossibile impostare nonblocking su {} ({}): {e}",
                path.display(),
                display_device_name(&name)
            );
            continue;
        }

        let display_name = display_device_name(&name).to_string();
        eprintln!(
            "[hotkey] tastiera fisica rilevata: {} ({display_name})",
            path.display()
        );
        keyboards.push(KeyboardDevice {
            path,
            name: display_name,
            device,
        });
    }

    Ok(keyboards)
}

fn display_device_name(name: &str) -> &str {
    if name.is_empty() {
        "sconosciuto"
    } else {
        name
    }
}

/// Avvia un thread dedicato che ascolta simultaneamente tutte le tastiere fisiche rilevate.
///
/// Emette `AppEvent::ToggleRequested` solo su `event_type == KEY`, `code == hotkey_code`
/// e `value == 1`. Si arresta pulitamente quando `stop_flag` diventa `true` o il canale
/// ricevente viene chiuso.
pub fn spawn_hotkey_listener(
    hotkey_code: u16,
    tx: mpsc::Sender<AppEvent>,
    stop_flag: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<()>, String> {
    let mut keyboards = discover_keyboards(hotkey_code)?;
    if keyboards.is_empty() {
        return Err(
            "Nessuna tastiera fisica leggibile trovata in /dev/input (verifica appartenenza al gruppo 'input')"
                .to_string(),
        );
    }

    let expected_keyboards = keyboards.len();
    let handle = thread::Builder::new()
        .name("linux-speaker-hotkey".to_string())
        .spawn(move || {
            let mut disconnected = Vec::new();
            let mut needs_rescan = false;
            let mut last_rescan = Instant::now();
            let mut rescan_misses: u32 = 0;

            while !stop_flag.load(Ordering::Relaxed) {
                disconnected.clear();

                for (idx, kb) in keyboards.iter_mut().enumerate() {
                    match kb.device.fetch_events() {
                        Ok(events) => {
                            for ev in events {
                                if is_hotkey_press(ev.event_type(), ev.code(), ev.value(), hotkey_code)
                                    && tx.send(AppEvent::ToggleRequested).is_err()
                                {
                                    return;
                                }
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                        Err(e) => {
                            eprintln!(
                                "[hotkey] errore lettura da {} ({}): {e}; device rimosso (attendo riconnessione)",
                                kb.path.display(),
                                kb.name
                            );
                            disconnected.push(idx);
                        }
                    }
                }

                // Rimuove dal fondo per preservare gli indici pendenti.
                if !disconnected.is_empty() {
                    for idx in disconnected.iter().rev() {
                        keyboards.swap_remove(*idx);
                    }
                    needs_rescan = true;
                    last_rescan = Instant::now();
                }

                // Riscansiona /dev/input solo dopo una disconnessione; a regime resta
                // solo il polling non bloccante ogni POLL_INTERVAL sui device aperti.
                let rescan_wait = if rescan_misses >= RESCAN_BACKOFF_AFTER_MISSES {
                    RESCAN_BACKOFF_INTERVAL
                } else {
                    RESCAN_INTERVAL
                };
                if needs_rescan && last_rescan.elapsed() >= rescan_wait {
                    last_rescan = Instant::now();
                    let open_paths: Vec<PathBuf> = keyboards.iter().map(|kb| kb.path.clone()).collect();
                    if let Ok(found) = discover_keyboards_excluding(hotkey_code, &open_paths, false) {
                        if !found.is_empty() {
                            keyboards.extend(found);
                            rescan_misses = 0;
                            if keyboards.len() >= expected_keyboards {
                                needs_rescan = false;
                            }
                        } else {
                            rescan_misses = rescan_misses.saturating_add(1);
                        }
                    } else {
                        rescan_misses = rescan_misses.saturating_add(1);
                    }
                }

                thread::sleep(POLL_INTERVAL);
            }
        })
        .map_err(|e| format!("Impossibile avviare il thread hotkey: {e}"))?;

    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::AttributeSet;

    #[test]
    fn esclude_device_virtuali_case_insensitive() {
        assert!(is_excluded_device_name("dotool keyboard"));
        assert!(is_excluded_device_name("dotool relative pointer"));
        assert!(is_excluded_device_name("ydotool"));
        assert!(is_excluded_device_name("ydotoold virtual device"));
        assert!(is_excluded_device_name("virtual"));
        assert!(is_excluded_device_name("Virtual Keyboard"));
        assert!(is_excluded_device_name("UINPUT test device"));
        assert!(is_excluded_device_name("My uinput kb"));
    }

    #[test]
    fn include_tastiere_fisiche() {
        assert!(!is_excluded_device_name("Logitech K800"));
        assert!(!is_excluded_device_name("AT Translated Set 2 keyboard"));
        assert!(!is_excluded_device_name("Keychron K2"));
        assert!(!is_excluded_device_name(""));
    }

    #[test]
    fn valida_nomi_file_event() {
        assert!(parse_event_index("event0").is_some());
        assert!(parse_event_index("event12").is_some());
        assert!(parse_event_index("event").is_none());
        assert!(parse_event_index("eventX").is_none());
        assert!(parse_event_index("mouse0").is_none());
        assert!(parse_event_index("mice").is_none());
        assert!(parse_event_index("by-id").is_none());
    }

    #[test]
    fn hotkey_solo_su_pressione_value_uno() {
        let hotkey = 70; // KEY_SCROLLLOCK
        assert!(is_hotkey_press(EventType::KEY, hotkey, 1, hotkey));
        // Release e autorepeat devono essere ignorati.
        assert!(!is_hotkey_press(EventType::KEY, hotkey, 0, hotkey));
        assert!(!is_hotkey_press(EventType::KEY, hotkey, 2, hotkey));
        // Altro tasto o altro tipo di evento devono essere ignorati.
        assert!(!is_hotkey_press(EventType::KEY, 71, 1, hotkey));
        assert!(!is_hotkey_press(EventType::SYNCHRONIZATION, hotkey, 1, hotkey));
        assert!(!is_hotkey_press(EventType::RELATIVE, hotkey, 1, hotkey));
    }

    #[test]
    fn verifica_capability_tastiera() {
        let hotkey = 70;

        let mut standard_kb = AttributeSet::<KeyCode>::new();
        standard_kb.insert(KeyCode::KEY_A);
        standard_kb.insert(KeyCode::KEY_ENTER);
        standard_kb.insert(KeyCode::KEY_SPACE);
        assert!(has_keyboard_keys(&standard_kb, hotkey));

        let mut hotkey_only = AttributeSet::<KeyCode>::new();
        hotkey_only.insert(KeyCode::new(hotkey));
        assert!(has_keyboard_keys(&hotkey_only, hotkey));

        let mut partial = AttributeSet::<KeyCode>::new();
        partial.insert(KeyCode::KEY_A);
        partial.insert(KeyCode::KEY_ENTER);
        assert!(!has_keyboard_keys(&partial, hotkey));
    }

    #[test]
    fn path_sysfs_device_name() {
        assert_eq!(
            sysfs_device_name_path("event7"),
            PathBuf::from("/sys/class/input/event7/device/name")
        );
    }
}
