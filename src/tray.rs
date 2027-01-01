//! 3-state StatusNotifierItem / AppIndicator (ksni) tray icon.
//!
//! Separates pure logic (tooltip, colors, menu and in-memory ARGB32 icon
//! generation) from the D-Bus/SNI glue handled by `ksni::blocking`.
//!
//! See MVP_SPEC.md section 8 and tasks/06-tray-icon-ksni.md.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, RadioGroup, RadioItem, StandardItem, Submenu};
use ksni::{Category, Error as KsniError, Icon, Status, ToolTip};

use crate::state::{AppEvent, AppState};

/// Stable tray icon identifier for StatusNotifierItem.
const TRAY_ID: &str = "linux-speaker";
/// Size (px) of the ARGB32 icons generated in memory.
pub const ICON_SIZE: i32 = 32;

/// Returns the tooltip associated with the current state.
pub fn tooltip_for_state(state: AppState) -> &'static str {
    match state {
        AppState::Idle => "linux-speaker - Idle",
        AppState::Recording => "linux-speaker - Recording",
        AppState::Transcribing => "linux-speaker - Transcribing...",
    }
}

/// Returns label and enabled state of the toggle menu item.
pub fn toggle_menu_label_and_enabled(state: AppState) -> (&'static str, bool) {
    match state {
        AppState::Idle => ("Start recording", true),
        AppState::Recording => ("Stop recording", true),
        AppState::Transcribing => ("Transcribing...", false),
    }
}

/// Returns the RGB background color of the icon associated with the current state.
///
/// State distinction: colored background (green/red/blue) with the same white `S`
/// in the center, so it stays readable and distinguishable at a glance.
pub fn icon_color_for_state(state: AppState) -> (u8, u8, u8) {
    match state {
        AppState::Idle => (0x43, 0xA0, 0x47),         // green (ready)
        AppState::Recording => (0xE5, 0x39, 0x35),    // red
        AppState::Transcribing => (0x1E, 0x88, 0xE5), // blue
    }
}

/// Segments (in normalized -1..1 coordinates, y pointing down) composing the `S`.
const S_SEGMENTS: [((f32, f32), (f32, f32)); 5] = [
    ((-0.40, -0.50), (0.40, -0.50)), // top bar
    ((-0.40, -0.50), (-0.40, 0.00)), // upper-left stem
    ((-0.40, 0.00), (0.40, 0.00)),   // middle bar
    ((0.40, 0.00), (0.40, 0.50)),    // lower-right stem
    ((0.40, 0.50), (-0.40, 0.50)),   // bottom bar
];
/// (Normalized) stroke radius of the `S`.
const S_STROKE_RADIUS: f32 = 0.14;

/// Point-segment distance in normalized coordinates.
fn point_segment_distance(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ax, ay) = a;
    let (bx, by) = b;
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Signed distance from the edge of a rounded square centered at the origin (px).
fn rounded_square_sdf(px: f32, py: f32, half_extent: f32, corner_radius: f32) -> f32 {
    let qx = px.abs() - (half_extent - corner_radius);
    let qy = py.abs() - (half_extent - corner_radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - corner_radius
}

/// Generates an ARGB32 icon (network byte order): colored rounded square with a white `S`.
pub fn render_s_icon(size: i32, r: u8, g: u8, b: u8) -> Icon {
    let side = size.max(1) as usize;
    let mut data = vec![0u8; side * side * 4];
    let half = side as f32 / 2.0;
    let half_extent = half * 0.90;
    let corner_radius = half * 0.28;

    for y in 0..side {
        for x in 0..side {
            // Pixel center coordinates relative to the icon center (px).
            let px = x as f32 + 0.5 - half;
            let py = y as f32 + 0.5 - half;

            // 1 px anti-aliasing on the rounded square border.
            let bg_coverage = (0.5 - rounded_square_sdf(px, py, half_extent, corner_radius))
                .clamp(0.0, 1.0);
            if bg_coverage <= 0.0 {
                continue;
            }

            // White `S`: union of capsules (minimum distance from segments) with anti-aliasing.
            let u = px / half;
            let v = py / half;
            let dist = S_SEGMENTS
                .iter()
                .map(|&(a, b)| point_segment_distance(u, v, a, b))
                .fold(f32::INFINITY, f32::min);
            let s_coverage = (S_STROKE_RADIUS * half + 0.5 - dist * half).clamp(0.0, 1.0);

            let mix = |c: u8| -> u8 {
                (c as f32 * (1.0 - s_coverage) + 255.0 * s_coverage)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };

            let idx = (y * side + x) * 4;
            data[idx] = (bg_coverage * 255.0).round() as u8;
            data[idx + 1] = mix(r);
            data[idx + 2] = mix(g);
            data[idx + 3] = mix(b);
        }
    }

    Icon {
        width: side as i32,
        height: side as i32,
        data,
    }
}

/// Generates the ARGB32 icon for the requested state reusing `icon_color_for_state`.
pub fn render_icon_for_state(state: AppState) -> Icon {
    let (r, g, b) = icon_color_for_state(state);
    render_s_icon(ICON_SIZE, r, g, b)
}

fn send_event(tx: &mpsc::Sender<AppEvent>, event: AppEvent) {
    if let Err(e) = tx.send(event) {
        eprintln!("[tray] event channel closed, event ignored: {e}");
    }
}

/// Delay of the second `NewIcon` refresh after returning to `Idle` to avoid
/// the GNOME `ubuntu-appindicators` visual race on fast transitions (<50 ms).
const IDLE_ICON_REFRESH_DELAY: Duration = Duration::from_millis(150);

/// Language options exposed in the tray submenu when the active backend supports them.
pub const LANGUAGE_OPTIONS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("it", "Italiano"),
    ("en", "English"),
    ("es", "Español"),
    ("pt", "Português"),
];

/// Returns label and selected index for the "Language" submenu.
pub fn language_menu_label_and_index(current_lang: &str) -> (&'static str, usize) {
    let idx = LANGUAGE_OPTIONS
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(current_lang))
        .unwrap_or(0);
    (LANGUAGE_OPTIONS[idx].1, idx)
}

/// Recording mode options exposed in the "Mode" tray submenu.
pub const MODE_OPTIONS: &[(&str, &str)] = &[("auto_flush", "AutoFlush"), ("batch", "Batch")];

/// Silence flush pause threshold options exposed in the tray submenu.
pub const SILENCE_FLUSH_OPTIONS: &[(u32, &str)] = &[
    (400, "400 ms"),
    (600, "600 ms"),
    (900, "900 ms"),
    (1200, "1200 ms"),
    (1500, "1500 ms"),
];

/// Minimum speech RMS options exposed in the "Mic sensitivity" tray submenu.
pub const MIN_SPEECH_RMS_OPTIONS: &[(f32, &str)] = &[
    (0.004, "0.004 (very sensitive)"),
    (0.006, "0.006 (sensitive)"),
    (0.010, "0.010 (balanced)"),
    (0.015, "0.015 (noisy)"),
    (0.025, "0.025 (very noisy)"),
];

/// Returns label and selected index for the "Mode" submenu.
pub fn mode_menu_label_and_index(current_mode: &str) -> (&'static str, usize) {
    let idx = MODE_OPTIONS
        .iter()
        .position(|(mode, _)| mode.eq_ignore_ascii_case(current_mode))
        .unwrap_or(0);
    (MODE_OPTIONS[idx].1, idx)
}

/// Returns label and selected index for the "Pause threshold" submenu.
///
/// Falls back to the nearest available option by absolute distance.
pub fn silence_flush_menu_label_and_index(current_ms: u32) -> (&'static str, usize) {
    let idx = SILENCE_FLUSH_OPTIONS
        .iter()
        .enumerate()
        .min_by_key(|(_, (ms, _))| ms.abs_diff(current_ms))
        .map(|(idx, _)| idx)
        .unwrap_or(0);
    (SILENCE_FLUSH_OPTIONS[idx].1, idx)
}

/// Returns label and selected index for the "Mic sensitivity" submenu.
///
/// Falls back to the nearest available option by absolute distance.
pub fn min_speech_rms_menu_label_and_index(current_rms: f32) -> (&'static str, usize) {
    let idx = MIN_SPEECH_RMS_OPTIONS
        .iter()
        .enumerate()
        .min_by(|(_, (a, _)), (_, (b, _))| {
            (a - current_rms)
                .abs()
                .partial_cmp(&(b - current_rms).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(idx, _)| idx)
        .unwrap_or(0);
    (MIN_SPEECH_RMS_OPTIONS[idx].1, idx)
}

/// Initial settings used when spawning the tray icon.
#[derive(Debug, Clone)]
pub struct TraySettings {
    pub initial_lang: String,
    pub lang_menu_enabled: bool,
    pub initial_mode: String,
    pub initial_silence_flush_ms: u32,
    pub initial_min_speech_rms: f32,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            initial_lang: "auto".to_string(),
            lang_menu_enabled: false,
            initial_mode: "auto_flush".to_string(),
            initial_silence_flush_ms: 900,
            initial_min_speech_rms: 0.012,
        }
    }
}

/// `ksni::Tray` implementation for `linux-speaker`.
pub struct SpeakerTray {
    state: AppState,
    current_lang: String,
    lang_menu_enabled: bool,
    current_mode: String,
    current_silence_flush_ms: u32,
    current_min_speech_rms: f32,
    refresh_nonce: u8,
    tx: mpsc::Sender<AppEvent>,
}

impl SpeakerTray {
    pub fn new(tx: mpsc::Sender<AppEvent>) -> Self {
        Self {
            state: AppState::Idle,
            current_lang: "auto".to_string(),
            lang_menu_enabled: false,
            current_mode: "auto_flush".to_string(),
            current_silence_flush_ms: 900,
            current_min_speech_rms: 0.012,
            refresh_nonce: 0,
            tx,
        }
    }
}

impl ksni::Tray for SpeakerTray {
    fn id(&self) -> String {
        TRAY_ID.to_string()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn title(&self) -> String {
        tooltip_for_state(self.state).to_string()
    }

    fn status(&self) -> Status {
        // Always `Active`: with `NeedsAttention` GNOME AppIndicator shows the AttentionIcon
        // (not provided) and ignores `icon_pixmap` updates, leaving the previous icon
        // during recording. Visual distinction is given by the colors.
        Status::Active
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let mut icon = render_icon_for_state(self.state);
        // Varies an invisible byte (alpha = 0) in the bottom-right corner when
        // forcing a post-transition refresh, so `ksni` re-emits `NewIcon`
        // even if it compares bytes with the previous pixmap.
        if self.refresh_nonce != 0 {
            if let Some(last) = icon.data.last_mut() {
                *last = self.refresh_nonce;
            }
        }
        vec![icon]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: TRAY_ID.to_string(),
            description: tooltip_for_state(self.state).to_string(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        if self.state != AppState::Transcribing {
            send_event(&self.tx, AppEvent::ToggleRequested);
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (toggle_label, toggle_enabled) = toggle_menu_label_and_enabled(self.state);
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: toggle_label.to_string(),
                enabled: toggle_enabled,
                activate: Box::new(|this: &mut Self, _| {
                    send_event(&this.tx, AppEvent::ToggleRequested);
                }),
                ..Default::default()
            }
            .into(),
        ];

        if self.lang_menu_enabled {
            let (lang_label, selected_idx) = language_menu_label_and_index(&self.current_lang);
            let options: Vec<RadioItem> = LANGUAGE_OPTIONS
                .iter()
                .map(|(_, label)| RadioItem {
                    label: (*label).to_string(),
                    ..Default::default()
                })
                .collect();
            items.push(MenuItem::Separator);
            items.push(
                Submenu {
                    label: format!("Language: {lang_label}"),
                    submenu: vec![RadioGroup {
                        selected: selected_idx,
                        select: Box::new(|this: &mut Self, idx, _| {
                            if let Some((code, _)) = LANGUAGE_OPTIONS.get(idx) {
                                this.current_lang = (*code).to_string();
                                send_event(&this.tx, AppEvent::LanguageSelected((*code).to_string()));
                            }
                        }),
                        options,
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);

        let (mode_label, mode_selected) = mode_menu_label_and_index(&self.current_mode);
        let mode_options: Vec<RadioItem> = MODE_OPTIONS
            .iter()
            .map(|(_, label)| RadioItem {
                label: (*label).to_string(),
                ..Default::default()
            })
            .collect();
        items.push(
            Submenu {
                label: format!("Mode: {mode_label}"),
                submenu: vec![RadioGroup {
                    selected: mode_selected,
                    select: Box::new(|this: &mut Self, idx, _| {
                        if let Some((mode, _)) = MODE_OPTIONS.get(idx) {
                            this.current_mode = (*mode).to_string();
                            // TODO(wire): send_event(&this.tx, ...)
                        }
                    }),
                    options: mode_options,
                }
                .into()],
                ..Default::default()
            }
            .into(),
        );

        let (pause_label, pause_selected) =
            silence_flush_menu_label_and_index(self.current_silence_flush_ms);
        let pause_options: Vec<RadioItem> = SILENCE_FLUSH_OPTIONS
            .iter()
            .map(|(_, label)| RadioItem {
                label: (*label).to_string(),
                ..Default::default()
            })
            .collect();
        items.push(
            Submenu {
                label: format!("Pause threshold: {pause_label}"),
                submenu: vec![RadioGroup {
                    selected: pause_selected,
                    select: Box::new(|this: &mut Self, idx, _| {
                        if let Some((ms, _)) = SILENCE_FLUSH_OPTIONS.get(idx) {
                            this.current_silence_flush_ms = *ms;
                            // TODO(wire): send_event(&this.tx, ...)
                        }
                    }),
                    options: pause_options,
                }
                .into()],
                ..Default::default()
            }
            .into(),
        );

        let (rms_label, rms_selected) =
            min_speech_rms_menu_label_and_index(self.current_min_speech_rms);
        let rms_options: Vec<RadioItem> = MIN_SPEECH_RMS_OPTIONS
            .iter()
            .map(|(_, label)| RadioItem {
                label: (*label).to_string(),
                ..Default::default()
            })
            .collect();
        items.push(
            Submenu {
                label: format!("Mic sensitivity: {rms_label}"),
                submenu: vec![RadioGroup {
                    selected: rms_selected,
                    select: Box::new(|this: &mut Self, idx, _| {
                        if let Some((rms, _)) = MIN_SPEECH_RMS_OPTIONS.get(idx) {
                            this.current_min_speech_rms = *rms;
                            // TODO(wire): send_event(&this.tx, ...)
                        }
                    }),
                    options: rms_options,
                }
                .into()],
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    send_event(&this.tx, AppEvent::QuitRequested);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }

    fn tray_unavailable(&self, reason: KsniError) -> bool {
        eprintln!("[tray] StatusNotifierItem host not yet available ({reason}); waiting");
        true
    }

    fn tray_available(&self) {
        eprintln!("[tray] StatusNotifierItem host available");
    }
}

/// Thread-safe handle to update and close the tray icon from the main loop.
pub struct TrayHandle {
    handle: Handle<SpeakerTray>,
    refresh_gen: Arc<AtomicU64>,
}

impl TrayHandle {
    /// Updates state, icon, tooltip and menu of the tray icon.
    pub fn update_state(&self, state: AppState) {
        let gen = self.refresh_gen.fetch_add(1, Ordering::Relaxed) + 1;
        if self
            .handle
            .update(|tray| {
                tray.state = state;
            })
            .is_none()
        {
            eprintln!("[tray] tray service already stopped; state update ignored");
            return;
        }

        // With fast backends (e.g. TinyASR ~30-50 ms) GNOME `ubuntu-appindicators`
        // may miss the `NewIcon` signal when returning to `Idle`, leaving the blue icon.
        // We re-emit a light refresh after a short delay only if we are still `Idle`.
        if state == AppState::Idle {
            let handle = self.handle.clone();
            let refresh_gen = Arc::clone(&self.refresh_gen);
            let _ = thread::Builder::new()
                .name("linux-speaker-tray-refresh".to_string())
                .spawn(move || {
                    thread::sleep(IDLE_ICON_REFRESH_DELAY);
                    if refresh_gen.load(Ordering::Relaxed) != gen || handle.is_stopped() {
                        return;
                    }
                    let _ = handle.update(|tray| {
                        if tray.state == AppState::Idle {
                            tray.refresh_nonce = tray.refresh_nonce.wrapping_add(1).max(1);
                        }
                    });
                });
        }
    }

    /// Updates the language selected in the tray submenu.
    pub fn update_language(&self, lang: &str) {
        let lang = lang.to_string();
        let _ = self.handle.update(|tray| {
            tray.current_lang = lang;
        });
    }

    /// Updates the recording mode selected in the tray submenu.
    pub fn update_mode(&self, mode: &str) {
        let mode = mode.to_string();
        let _ = self.handle.update(|tray| {
            tray.current_mode = mode;
        });
    }

    /// Updates the pause threshold selected in the tray submenu.
    pub fn update_silence_flush_ms(&self, ms: u32) {
        let _ = self.handle.update(|tray| {
            tray.current_silence_flush_ms = ms;
        });
    }

    /// Updates the mic sensitivity selected in the tray submenu.
    pub fn update_min_speech_rms(&self, rms: f32) {
        let _ = self.handle.update(|tray| {
            tray.current_min_speech_rms = rms;
        });
    }

    /// Cleanly stops the background tray service.
    pub fn shutdown(&self) {
        if !self.handle.is_stopped() {
            self.handle.shutdown().wait();
        }
    }
}

/// Starts the `StatusNotifierItem` tray service in the background.
///
/// Uses `assume_sni_available(true)` so it does not fail if the D-Bus/SNI host
/// takes a few milliseconds to appear (e.g. at GNOME session startup).
pub fn spawn_tray(
    tx: mpsc::Sender<AppEvent>,
    initial_lang: String,
    lang_menu_enabled: bool,
) -> Result<TrayHandle, String> {
    let settings = TraySettings {
        initial_lang,
        lang_menu_enabled,
        ..Default::default()
    };
    spawn_tray_with_settings(tx, settings)
}

/// Starts the `StatusNotifierItem` tray service using explicit initial settings.
pub fn spawn_tray_with_settings(
    tx: mpsc::Sender<AppEvent>,
    settings: TraySettings,
) -> Result<TrayHandle, String> {
    let mut tray = SpeakerTray::new(tx);
    tray.current_lang = settings.initial_lang;
    tray.lang_menu_enabled = settings.lang_menu_enabled;
    tray.current_mode = settings.initial_mode;
    tray.current_silence_flush_ms = settings.initial_silence_flush_ms;
    tray.current_min_speech_rms = settings.initial_min_speech_rms;
    let handle = tray
        .assume_sni_available(true)
        .spawn()
        .map_err(|e| format!("Failed to start StatusNotifierItem tray icon: {e}"))?;

    Ok(TrayHandle {
        handle,
        refresh_gen: Arc::new(AtomicU64::new(0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::Tray;

    #[test]
    fn tooltip_per_ogni_stato() {
        assert_eq!(
            tooltip_for_state(AppState::Idle),
            "linux-speaker - Idle"
        );
        assert_eq!(
            tooltip_for_state(AppState::Recording),
            "linux-speaker - Recording"
        );
        assert_eq!(
            tooltip_for_state(AppState::Transcribing),
            "linux-speaker - Transcribing..."
        );
    }

    #[test]
    fn menu_toggle_per_ogni_stato() {
        assert_eq!(
            toggle_menu_label_and_enabled(AppState::Idle),
            ("Start recording", true)
        );
        assert_eq!(
            toggle_menu_label_and_enabled(AppState::Recording),
            ("Stop recording", true)
        );
        let (_, enabled) = toggle_menu_label_and_enabled(AppState::Transcribing);
        assert!(!enabled);
    }

    #[test]
    fn colori_icona_distinti_per_stato() {
        let idle = icon_color_for_state(AppState::Idle);
        let rec = icon_color_for_state(AppState::Recording);
        let tr = icon_color_for_state(AppState::Transcribing);
        assert_ne!(idle, rec);
        assert_ne!(rec, tr);
        assert_ne!(idle, tr);
    }

    #[test]
    fn genera_icona_argb32_valida_per_ogni_stato() {
        for state in [
            AppState::Idle,
            AppState::Recording,
            AppState::Transcribing,
        ] {
            let icon = render_icon_for_state(state);
            assert_eq!(icon.width, ICON_SIZE);
            assert_eq!(icon.height, ICON_SIZE);
            assert_eq!(icon.data.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);

            // Top-left corner transparent (alpha == 0).
            assert_eq!(icon.data[0], 0);
        }
    }

    #[test]
    fn icone_distinte_per_ogni_stato() {
        let idle = render_icon_for_state(AppState::Idle);
        let rec = render_icon_for_state(AppState::Recording);
        let tr = render_icon_for_state(AppState::Transcribing);
        assert_ne!(idle.data, rec.data);
        assert_ne!(rec.data, tr.data);
        assert_ne!(idle.data, tr.data);
    }

    #[test]
    fn icona_idle_verde_con_s_bianca_centrata() {
        let icon = render_icon_for_state(AppState::Idle);
        let (bg_r, bg_g, bg_b) = icon_color_for_state(AppState::Idle);

        let mut has_bg = false;
        let mut has_white = false;
        for px in icon.data.as_chunks::<4>().0 {
            let (a, r, g, b) = (px[0], px[1], px[2], px[3]);
            if a == 255 && (r, g, b) == (bg_r, bg_g, bg_b) {
                has_bg = true;
            }
            if a == 255 && (r, g, b) == (255, 255, 255) {
                has_white = true;
            }
        }
        assert!(has_bg, "expected opaque green background in Idle icon");
        assert!(has_white, "expected opaque white S in Idle icon");

        // The center pixel must belong to the white S and be opaque.
        let side = ICON_SIZE as usize;
        let c = side / 2;
        let idx = (c * side + c) * 4;
        assert_eq!(icon.data[idx], 255);
        assert_eq!(icon.data[idx + 1], 255);
        assert_eq!(icon.data[idx + 2], 255);
        assert_eq!(icon.data[idx + 3], 255);
    }

    #[test]
    fn stato_tray_sempre_attivo_per_mostrare_icon_pixmap() {
        let (tx, _rx) = mpsc::channel();
        for state in [
            AppState::Idle,
            AppState::Recording,
            AppState::Transcribing,
        ] {
            let mut tray = SpeakerTray::new(tx.clone());
            tray.state = state;
            assert_eq!(tray.status(), Status::Active);
        }
    }

    #[test]
    fn refresh_nonce_varia_pixmap_senza_rendere_visibile_angolo() {
        let (tx, _rx) = mpsc::channel();
        let mut tray = SpeakerTray::new(tx);
        let first = tray.icon_pixmap().into_iter().next().expect("icon expected");
        tray.refresh_nonce = 1;
        let second = tray.icon_pixmap().into_iter().next().expect("icon expected");

        assert_ne!(first.data, second.data);
        // The bottom-right corner remains fully transparent (alpha == 0).
        let alpha_idx = second.data.len() - 4;
        assert_eq!(second.data[alpha_idx], 0);
    }

    #[test]
    fn language_menu_label_e_opzioni() {
        assert_eq!(language_menu_label_and_index("auto"), ("Auto", 0));
        assert_eq!(language_menu_label_and_index("it"), ("Italiano", 1));
        assert_eq!(language_menu_label_and_index("EN"), ("English", 2));
        assert_eq!(language_menu_label_and_index("es"), ("Español", 3));
        assert_eq!(language_menu_label_and_index("pt"), ("Português", 4));
        assert_eq!(language_menu_label_and_index("sconosciuta"), ("Auto", 0));
    }

    #[test]
    fn menu_lingua_presente_solo_se_abilitato() {
        let (tx, _rx) = mpsc::channel();
        let has_lang_submenu = |tray: &SpeakerTray| {
            tray.menu().iter().any(|item| match item {
                MenuItem::Submenu(sub) => sub.label.starts_with("Language:"),
                _ => false,
            })
        };

        // Parakeet case (lang_menu_enabled = false): no Language submenu.
        let tray_parakeet = SpeakerTray::new(tx.clone());
        assert!(!has_lang_submenu(&tray_parakeet));

        // TinyAsr case (lang_menu_enabled = true): Language submenu present.
        let mut tray_tinyasr = SpeakerTray::new(tx);
        tray_tinyasr.lang_menu_enabled = true;
        assert!(has_lang_submenu(&tray_tinyasr));
    }

    #[test]
    fn mode_menu_label_e_indice() {
        assert_eq!(mode_menu_label_and_index("auto_flush"), ("AutoFlush", 0));
        assert_eq!(mode_menu_label_and_index("batch"), ("Batch", 1));
        assert_eq!(mode_menu_label_and_index("BATCH"), ("Batch", 1));
        assert_eq!(mode_menu_label_and_index("unknown"), ("AutoFlush", 0));
    }

    #[test]
    fn silence_flush_menu_label_e_indice() {
        assert_eq!(
            silence_flush_menu_label_and_index(400),
            ("400 ms", 0)
        );
        assert_eq!(
            silence_flush_menu_label_and_index(900),
            ("900 ms", 2)
        );
        assert_eq!(
            silence_flush_menu_label_and_index(1500),
            ("1500 ms", 4)
        );
        assert_eq!(
            silence_flush_menu_label_and_index(700),
            ("600 ms", 1)
        );
        assert_eq!(
            silence_flush_menu_label_and_index(1000),
            ("900 ms", 2)
        );
    }

    #[test]
    fn min_speech_rms_menu_label_e_indice() {
        assert_eq!(
            min_speech_rms_menu_label_and_index(0.004),
            ("0.004 (very sensitive)", 0)
        );
        assert_eq!(
            min_speech_rms_menu_label_and_index(0.010),
            ("0.010 (balanced)", 2)
        );
        assert_eq!(
            min_speech_rms_menu_label_and_index(0.025),
            ("0.025 (very noisy)", 4)
        );
        assert_eq!(
            min_speech_rms_menu_label_and_index(0.012),
            ("0.010 (balanced)", 2)
        );
    }

    #[test]
    fn menu_includes_p1_settings_submenus() {
        let (tx, _rx) = mpsc::channel();
        let tray = SpeakerTray::new(tx);
        let labels: Vec<String> = tray
            .menu()
            .into_iter()
            .filter_map(|item| match item {
                MenuItem::Submenu(sub) => Some(sub.label.clone()),
                _ => None,
            })
            .collect();

        assert!(labels.iter().any(|l| l.starts_with("Mode:")));
        assert!(labels.iter().any(|l| l.starts_with("Pause threshold:")));
        assert!(labels.iter().any(|l| l.starts_with("Mic sensitivity:")));
    }
}
