//! Tray icon StatusNotifierItem / AppIndicator (ksni) a 3 stati.
//!
//! Separa la logica pura (tooltip, colori, menu e generazione icone ARGB32 in
//! memoria) dal glue D-Bus/SNI gestito da `ksni::blocking`.
//!
//! Vedi MVP_SPEC.md sezione 8 e tasks/06-tray-icon-ksni.md.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, RadioGroup, RadioItem, StandardItem, Submenu};
use ksni::{Category, Error as KsniError, Icon, Status, ToolTip};

use crate::state::{AppEvent, AppState};

/// Identificativo stabile della tray icon per StatusNotifierItem.
const TRAY_ID: &str = "linux-speaker";
/// Dimensione (px) delle icone ARGB32 generate in memoria.
pub const ICON_SIZE: i32 = 32;

/// Ritorna il tooltip associato allo stato corrente.
pub fn tooltip_for_state(state: AppState) -> &'static str {
    match state {
        AppState::Idle => "linux-speaker - In attesa",
        AppState::Recording => "linux-speaker - Registrazione in corso",
        AppState::Transcribing => "linux-speaker - Trascrizione...",
    }
}

/// Ritorna etichetta e stato abilitato della voce di menu toggle.
pub fn toggle_menu_label_and_enabled(state: AppState) -> (&'static str, bool) {
    match state {
        AppState::Idle => ("Avvia registrazione", true),
        AppState::Recording => ("Ferma registrazione", true),
        AppState::Transcribing => ("Trascrizione in corso...", false),
    }
}

/// Ritorna il colore RGB di sfondo dell'icona associato allo stato corrente.
///
/// Distinzione stati: sfondo colorato (verde/rosso/blu) con la stessa `S`
/// bianca al centro, cosi da restare leggibile e distinguibile a colpo d'occhio.
pub fn icon_color_for_state(state: AppState) -> (u8, u8, u8) {
    match state {
        AppState::Idle => (0x43, 0xA0, 0x47),         // verde (pronta)
        AppState::Recording => (0xE5, 0x39, 0x35),    // rosso
        AppState::Transcribing => (0x1E, 0x88, 0xE5), // blu
    }
}

/// Segmenti (in coordinate normalizzate -1..1, y verso il basso) che compongono la `S`.
const S_SEGMENTS: [((f32, f32), (f32, f32)); 5] = [
    ((-0.40, -0.50), (0.40, -0.50)), // barra superiore
    ((-0.40, -0.50), (-0.40, 0.00)), // asta sinistra alta
    ((-0.40, 0.00), (0.40, 0.00)),   // barra centrale
    ((0.40, 0.00), (0.40, 0.50)),    // asta destra bassa
    ((0.40, 0.50), (-0.40, 0.50)),   // barra inferiore
];
/// Raggio (normalizzato) del tratto della `S`.
const S_STROKE_RADIUS: f32 = 0.14;

/// Distanza punto-segmento in coordinate normalizzate.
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

/// Distanza con segno dal bordo di un quadrato arrotondato centrato nell'origine (px).
fn rounded_square_sdf(px: f32, py: f32, half_extent: f32, corner_radius: f32) -> f32 {
    let qx = px.abs() - (half_extent - corner_radius);
    let qy = py.abs() - (half_extent - corner_radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - corner_radius
}

/// Genera un'icona ARGB32 (network byte order): quadrato arrotondato colorato con `S` bianca.
pub fn render_s_icon(size: i32, r: u8, g: u8, b: u8) -> Icon {
    let side = size.max(1) as usize;
    let mut data = vec![0u8; side * side * 4];
    let half = side as f32 / 2.0;
    let half_extent = half * 0.90;
    let corner_radius = half * 0.28;

    for y in 0..side {
        for x in 0..side {
            // Coordinate del centro del pixel relative al centro dell'icona (px).
            let px = x as f32 + 0.5 - half;
            let py = y as f32 + 0.5 - half;

            // Anti-aliasing di 1 px sul bordo del quadrato arrotondato.
            let bg_coverage = (0.5 - rounded_square_sdf(px, py, half_extent, corner_radius))
                .clamp(0.0, 1.0);
            if bg_coverage <= 0.0 {
                continue;
            }

            // `S` bianca: unione di capsule (distanza minima dai segmenti) con anti-aliasing.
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

/// Genera l'icona ARGB32 per lo stato richiesto riusando `icon_color_for_state`.
pub fn render_icon_for_state(state: AppState) -> Icon {
    let (r, g, b) = icon_color_for_state(state);
    render_s_icon(ICON_SIZE, r, g, b)
}

fn send_event(tx: &mpsc::Sender<AppEvent>, event: AppEvent) {
    if let Err(e) = tx.send(event) {
        eprintln!("[tray] canale eventi chiuso, evento ignorato: {e}");
    }
}

/// Ritardo del secondo refresh `NewIcon` dopo il ritorno in `Idle` per evitare
/// il race visivo di GNOME `ubuntu-appindicators` sulle transizioni rapide (<50 ms).
const IDLE_ICON_REFRESH_DELAY: Duration = Duration::from_millis(150);

/// Opzioni di lingua esposte nel sottomenu tray quando il backend attivo le supporta.
pub const LANGUAGE_OPTIONS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("it", "Italiano"),
    ("en", "English"),
    ("es", "Español"),
    ("pt", "Português"),
];

/// Ritorna etichetta e indice selezionato per il sottomenu "Lingua".
pub fn language_menu_label_and_index(current_lang: &str) -> (&'static str, usize) {
    let idx = LANGUAGE_OPTIONS
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(current_lang))
        .unwrap_or(0);
    (LANGUAGE_OPTIONS[idx].1, idx)
}

/// Implementazione `ksni::Tray` per `linux-speaker`.
pub struct SpeakerTray {
    state: AppState,
    current_lang: String,
    lang_menu_enabled: bool,
    refresh_nonce: u8,
    tx: mpsc::Sender<AppEvent>,
}

impl SpeakerTray {
    pub fn new(tx: mpsc::Sender<AppEvent>) -> Self {
        Self {
            state: AppState::Idle,
            current_lang: "auto".to_string(),
            lang_menu_enabled: false,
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
        // Sempre `Active`: con `NeedsAttention` GNOME AppIndicator mostra l'AttentionIcon
        // (non fornita) e ignora gli aggiornamenti di `icon_pixmap`, lasciando l'icona
        // precedente durante la registrazione. La distinzione visiva e' data dai colori.
        Status::Active
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let mut icon = render_icon_for_state(self.state);
        // Varia un byte invisibile (alpha = 0) nell'angolo inferiore destro quando
        // forziamo un refresh post-transizione, cosi `ksni` riemette `NewIcon`
        // anche se confronta i byte del pixmap precedente.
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
                    label: format!("Lingua: {lang_label}"),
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
        items.push(
            StandardItem {
                label: "Esci".to_string(),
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
        eprintln!("[tray] host StatusNotifierItem non ancora disponibile ({reason}); in attesa");
        true
    }

    fn tray_available(&self) {
        eprintln!("[tray] host StatusNotifierItem disponibile");
    }
}

/// Handle thread-safe per aggiornare e chiudere la tray icon dal main loop.
pub struct TrayHandle {
    handle: Handle<SpeakerTray>,
    refresh_gen: Arc<AtomicU64>,
}

impl TrayHandle {
    /// Aggiorna stato, icona, tooltip e menu della tray icon.
    pub fn update_state(&self, state: AppState) {
        let gen = self.refresh_gen.fetch_add(1, Ordering::Relaxed) + 1;
        if self
            .handle
            .update(|tray| {
                tray.state = state;
            })
            .is_none()
        {
            eprintln!("[tray] servizio tray gia arrestato; aggiornamento stato ignorato");
            return;
        }

        // Con backend rapidi (es. TinyASR ~30-50 ms) GNOME `ubuntu-appindicators`
        // puo perdere il segnale `NewIcon` di ritorno in `Idle` lasciando l'icona blu.
        // Riemettiamo un refresh leggero dopo un breve ritardo solo se siamo ancora in `Idle`.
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

    /// Aggiorna la lingua selezionata nel sottomenu tray.
    pub fn update_language(&self, lang: &str) {
        let lang = lang.to_string();
        let _ = self.handle.update(|tray| {
            tray.current_lang = lang;
        });
    }

    /// Arresta pulitamente il servizio tray in background.
    pub fn shutdown(&self) {
        if !self.handle.is_stopped() {
            self.handle.shutdown().wait();
        }
    }
}

/// Avvia il servizio tray `StatusNotifierItem` in background.
///
/// Usa `assume_sni_available(true)` cosi da non fallire se l'host D-Bus/SNI
/// tarda qualche millisecondo ad apparire (es. all'avvio della sessione GNOME).
pub fn spawn_tray(
    tx: mpsc::Sender<AppEvent>,
    initial_lang: String,
    lang_menu_enabled: bool,
) -> Result<TrayHandle, String> {
    let mut tray = SpeakerTray::new(tx);
    tray.current_lang = initial_lang;
    tray.lang_menu_enabled = lang_menu_enabled;
    let handle = tray
        .assume_sni_available(true)
        .spawn()
        .map_err(|e| format!("Impossibile avviare la tray icon StatusNotifierItem: {e}"))?;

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
            "linux-speaker - In attesa"
        );
        assert_eq!(
            tooltip_for_state(AppState::Recording),
            "linux-speaker - Registrazione in corso"
        );
        assert_eq!(
            tooltip_for_state(AppState::Transcribing),
            "linux-speaker - Trascrizione..."
        );
    }

    #[test]
    fn menu_toggle_per_ogni_stato() {
        assert_eq!(
            toggle_menu_label_and_enabled(AppState::Idle),
            ("Avvia registrazione", true)
        );
        assert_eq!(
            toggle_menu_label_and_enabled(AppState::Recording),
            ("Ferma registrazione", true)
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

            // Angolo in alto a sinistra trasparente (alpha == 0).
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
        assert!(has_bg, "atteso sfondo verde opaco nell'icona Idle");
        assert!(has_white, "attesa S bianca opaca nell'icona Idle");

        // Il pixel centrale deve appartenere alla S bianca ed essere opaco.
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
        let first = tray.icon_pixmap().into_iter().next().expect("icona attesa");
        tray.refresh_nonce = 1;
        let second = tray.icon_pixmap().into_iter().next().expect("icona attesa");

        assert_ne!(first.data, second.data);
        // L'angolo inferiore destro resta completamente trasparente (alpha == 0).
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
                MenuItem::Submenu(sub) => sub.label.starts_with("Lingua:"),
                _ => false,
            })
        };

        // Caso Parakeet (lang_menu_enabled = false): nessun sottomenu Lingua.
        let tray_parakeet = SpeakerTray::new(tx.clone());
        assert!(!has_lang_submenu(&tray_parakeet));

        // Caso TinyAsr (lang_menu_enabled = true): sottomenu Lingua presente.
        let mut tray_tinyasr = SpeakerTray::new(tx);
        tray_tinyasr.lang_menu_enabled = true;
        assert!(has_lang_submenu(&tray_tinyasr));
    }
}
