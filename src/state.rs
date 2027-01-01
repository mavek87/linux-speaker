//! Macchina a stati pura dell'applicazione.
//!
//! Nessuna integrazione OS: solo regole di transizione testabili.
//! Vedi `docs/adr/` e `src/main.rs`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    /// Microfono spento, in attesa di toggle (hotkey o menu tray).
    Idle,
    /// `pw-record` attivo (batch o streaming `AutoFlush`).
    Recording,
    /// Trascrizione in esecuzione (`TinyASR`/`tinylid` o `parakeet-cli`); toggle extra ignorati.
    Transcribing,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Pressione hotkey o voce di menu tray.
    ToggleRequested,
    /// Esito della trascrizione di un singolo segmento in modalità AutoFlush.
    SegmentTranscribed(Result<Option<String>, String>),
    /// Esito della trascrizione in background (testo o messaggio d'errore), o fine coda AutoFlush.
    TranscriptionFinished(Result<String, String>),
    /// Errore o fine inattesa della registrazione: riporta direttamente `Recording -> Idle`.
    SessionAborted,
    /// Selezione lingua a caldo dal menu tray (`"auto"`, `"it"`, `"en"`, `"es"`, `"pt"`).
    LanguageSelected(String),
    /// Richiesta di chiusura (menu tray, SIGINT/SIGTERM).
    QuitRequested,
}

/// Controller di transizione: applica le regole della macchina a stati.
/// Gli effetti collaterali (`pw-record`, STT, inserimento testo)
/// restano fuori e vengono gestiti dall'orchestratore nel main.
#[derive(Debug, Clone)]
pub struct StateMachine {
    pub state: AppState,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self { state: AppState::Idle }
    }
}

impl StateMachine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applica un evento e restituisce il nuovo stato.
    /// Gli eventi non definiti per lo stato corrente vengono ignorati.
    pub fn handle(&mut self, event: AppEvent) -> AppState {
        match (self.state, event) {
            // Idle + toggle -> avvia registrazione.
            (AppState::Idle, AppEvent::ToggleRequested) => {
                self.state = AppState::Recording;
            }
            // Recording + toggle -> ferma pw-record e avvia trascrizione.
            (AppState::Recording, AppEvent::ToggleRequested) => {
                self.state = AppState::Transcribing;
            }
            // Transcribing + toggle -> ignorato (evita doppi click/race).
            (AppState::Transcribing, AppEvent::ToggleRequested) => {}
            // Segmento AutoFlush trascritto durante Recording o Transcribing: lo stato resta invariato.
            (AppState::Recording | AppState::Transcribing, AppEvent::SegmentTranscribed(_)) => {}
            // Fine trascrizione (Ok o Err) -> sempre Idle.
            (AppState::Transcribing, AppEvent::TranscriptionFinished(_)) => {
                self.state = AppState::Idle;
            }
            // Errore/abort durante la registrazione -> rientra direttamente in Idle.
            (AppState::Recording, AppEvent::SessionAborted) => {
                self.state = AppState::Idle;
            }
            // Quit da qualsiasi stato -> Idle (l'orchestratore poi esce).
            (_, AppEvent::QuitRequested) => {
                self.state = AppState::Idle;
            }
            // TranscriptionFinished fuori da Transcribing: ignorato.
            _ => {}
        }
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stato_iniziale_idle() {
        assert_eq!(StateMachine::new().state, AppState::Idle);
        assert_eq!(StateMachine::default().state, AppState::Idle);
    }

    #[test]
    fn ciclo_completo_idle_recording_transcribing_idle() {
        let mut sm = StateMachine::new();
        assert_eq!(sm.handle(AppEvent::ToggleRequested), AppState::Recording);
        assert_eq!(sm.handle(AppEvent::ToggleRequested), AppState::Transcribing);
        assert_eq!(
            sm.handle(AppEvent::TranscriptionFinished(Ok("ciao".into()))),
            AppState::Idle
        );
    }

    #[test]
    fn toggle_ignorato_in_transcribing() {
        let mut sm = StateMachine::new();
        sm.handle(AppEvent::ToggleRequested);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Transcribing);
        // Un secondo toggle non deve cambiare stato.
        assert_eq!(sm.handle(AppEvent::ToggleRequested), AppState::Transcribing);
    }

    #[test]
    fn trascrizione_errore_torna_idle() {
        let mut sm = StateMachine::new();
        sm.handle(AppEvent::ToggleRequested);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(
            sm.handle(AppEvent::TranscriptionFinished(Err("parakeet fallito".into()))),
            AppState::Idle
        );
    }

    #[test]
    fn trascrizione_vuota_ok_torna_idle() {
        let mut sm = StateMachine::new();
        sm.handle(AppEvent::ToggleRequested);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(
            sm.handle(AppEvent::TranscriptionFinished(Ok(String::new()))),
            AppState::Idle
        );
    }

    #[test]
    fn quit_da_ogni_stato_torna_idle() {
        // Da Idle.
        let mut sm = StateMachine::new();
        assert_eq!(sm.handle(AppEvent::QuitRequested), AppState::Idle);
        // Da Recording.
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Recording);
        assert_eq!(sm.handle(AppEvent::QuitRequested), AppState::Idle);
        // Da Transcribing.
        sm.handle(AppEvent::ToggleRequested);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Transcribing);
        assert_eq!(sm.handle(AppEvent::QuitRequested), AppState::Idle);
    }

    #[test]
    fn trascrizione_finishing_fuori_transcribing_ignorata() {
        let mut sm = StateMachine::new();
        assert_eq!(
            sm.handle(AppEvent::TranscriptionFinished(Ok("x".into()))),
            AppState::Idle
        );
    }

    #[test]
    fn segment_transcribed_mantiene_stato_in_recording_e_transcribing() {
        let mut sm = StateMachine::new();
        // In Idle viene ignorato.
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Ok(Some("ciao".into())))),
            AppState::Idle
        );

        // In Recording mantiene Recording.
        assert_eq!(sm.handle(AppEvent::ToggleRequested), AppState::Recording);
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Ok(Some("prima frase".into())))),
            AppState::Recording
        );
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Ok(None))),
            AppState::Recording
        );
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Err("errore stt".into()))),
            AppState::Recording
        );

        // In Transcribing (svuotamento coda) mantiene Transcribing finché arriva TranscriptionFinished.
        assert_eq!(sm.handle(AppEvent::ToggleRequested), AppState::Transcribing);
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Ok(Some("ultima frase".into())))),
            AppState::Transcribing
        );
        assert_eq!(
            sm.handle(AppEvent::TranscriptionFinished(Ok(String::new()))),
            AppState::Idle
        );
    }

    #[test]
    fn session_aborted_torna_idle_solo_da_recording() {
        let mut sm = StateMachine::new();
        assert_eq!(sm.handle(AppEvent::SessionAborted), AppState::Idle);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Recording);
        assert_eq!(sm.handle(AppEvent::SessionAborted), AppState::Idle);
        sm.handle(AppEvent::ToggleRequested);
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Transcribing);
        assert_eq!(sm.handle(AppEvent::SessionAborted), AppState::Transcribing);
    }

    #[test]
    fn language_selected_non_cambia_stato() {
        let mut sm = StateMachine::new();
        assert_eq!(
            sm.handle(AppEvent::LanguageSelected("it".into())),
            AppState::Idle
        );
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(
            sm.handle(AppEvent::LanguageSelected("pt".into())),
            AppState::Recording
        );
    }
}