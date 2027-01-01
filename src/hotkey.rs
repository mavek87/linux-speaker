//! Dynamic discovery of Linux physical keyboards and global evdev listener.
//!
//! Separates pure logic (device name filter, `eventN` validation,
//! hotkey press recognition) from OS/hardware glue (`/dev/input`, `sysfs`,
//! `evdev::Device`).
//!
//! See `docs/architecture/0004-dynamic-evdev-hotkey-and-tray.md`.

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

/// Open physical keyboard ready for non-blocking reading of evdev events.
pub struct KeyboardDevice {
    pub path: PathBuf,
    pub name: String,
    pub device: Device,
}

/// Returns `true` if the device name identifies a virtual keyboard to exclude.
///
/// The comparison is case-insensitive and filters `ydotool`, `dotool`, `uinput` and `virtual`.
pub fn is_excluded_device_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    EXCLUDED_DEVICE_PATTERNS
        .iter()
        .any(|pattern| lower.contains(pattern))
}

/// Returns `true` only on the press edge (`value == 1`) of the configured hotkey.
///
/// Ignores release (`value == 0`), autorepeat (`value == 2`), other codes and other event types.
pub fn is_hotkey_press(event_type: EventType, code: u16, value: i32, hotkey_code: u16) -> bool {
    event_type == EventType::KEY && code == hotkey_code && value == 1
}

/// Checks that the device supports `KEY_A` + `KEY_ENTER` + `KEY_SPACE`, or `hotkey_code`.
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

/// Dynamically scans `/dev/input/event*` and opens all readable physical keyboards.
///
/// Never hardcodes `/dev/input/eventX`: reads the name from sysfs, excludes virtual devices
/// and checks `EV_KEY` support via `evdev`.
pub fn discover_keyboards(hotkey_code: u16) -> Result<Vec<KeyboardDevice>, String> {
    discover_keyboards_excluding(hotkey_code, &[], true)
}

fn discover_keyboards_excluding(
    hotkey_code: u16,
    existing_paths: &[PathBuf],
    log_open_errors: bool,
) -> Result<Vec<KeyboardDevice>, String> {
    let entries = fs::read_dir(DEV_INPUT_DIR)
        .map_err(|e| format!("Failed to read {DEV_INPUT_DIR}: {e}"))?;

    let mut event_entries: Vec<(u32, String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!("[hotkey] error reading entry in {DEV_INPUT_DIR}: {e}");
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
                eprintln!("[hotkey] excluded virtual device: {} ({name})", path.display());
            }
            continue;
        }

        let device = match Device::open(&path) {
            Ok(dev) => dev,
            Err(e) => {
                if log_open_errors {
                    eprintln!(
                        "[hotkey] failed to open {} ({}): {e}",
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
                "[hotkey] failed to set nonblocking on {} ({}): {e}",
                path.display(),
                display_device_name(&name)
            );
            continue;
        }

        let display_name = display_device_name(&name).to_string();
        eprintln!(
            "[hotkey] physical keyboard detected: {} ({display_name})",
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
        "unknown"
    } else {
        name
    }
}

/// Starts a dedicated thread that listens simultaneously to all detected physical keyboards.
///
/// Emits `AppEvent::ToggleRequested` only on `event_type == KEY`, `code == hotkey_code`
/// and `value == 1`. Stops cleanly when `stop_flag` becomes `true` or the receiver
/// channel is closed.
pub fn spawn_hotkey_listener(
    hotkey_code: u16,
    tx: mpsc::Sender<AppEvent>,
    stop_flag: Arc<AtomicBool>,
) -> Result<thread::JoinHandle<()>, String> {
    let mut keyboards = discover_keyboards(hotkey_code)?;
    if keyboards.is_empty() {
        return Err(
            "No readable physical keyboard found in /dev/input (check membership in the 'input' group)"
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
                                "[hotkey] error reading from {} ({}): {e}; device removed (waiting for reconnection)",
                                kb.path.display(),
                                kb.name
                            );
                            disconnected.push(idx);
                        }
                    }
                }

                // Remove from the back to preserve pending indices.
                if !disconnected.is_empty() {
                    for idx in disconnected.iter().rev() {
                        keyboards.swap_remove(*idx);
                    }
                    needs_rescan = true;
                    last_rescan = Instant::now();
                }

                // Rescan /dev/input only after a disconnection; in steady state only
                // non-blocking polling every POLL_INTERVAL remains on the open devices.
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
        .map_err(|e| format!("Failed to start hotkey thread: {e}"))?;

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
        // Release and autorepeat must be ignored.
        assert!(!is_hotkey_press(EventType::KEY, hotkey, 0, hotkey));
        assert!(!is_hotkey_press(EventType::KEY, hotkey, 2, hotkey));
        // Another key or another event type must be ignored.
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
