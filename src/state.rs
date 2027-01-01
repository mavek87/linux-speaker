//! Pure application state machine.
//!
//! No OS integration: only testable transition rules.
//! See `docs/architecture/` and `src/main.rs`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    /// Microphone off, waiting for toggle (hotkey or tray menu).
    Idle,
    /// `pw-record` active (batch or `AutoFlush` streaming).
    Recording,
    /// Transcription running (`TinyASR`/`tinylid` or `parakeet-cli`); extra toggles ignored.
    Transcribing,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Hotkey press or tray menu item.
    ToggleRequested,
    /// Transcription result of a single segment in AutoFlush mode.
    SegmentTranscribed(Result<Option<String>, String>),
    /// Background transcription result (text or error message), or end of AutoFlush queue.
    TranscriptionFinished(Result<String, String>),
    /// Recording error or unexpected end: goes directly `Recording -> Idle`.
    SessionAborted,
    /// Live language selection from the tray menu (`"auto"`, `"it"`, `"en"`, `"es"`, `"pt"`).
    LanguageSelected(String),
    /// Dictation mode selection from the tray menu (`"auto_flush"`, `"batch"`).
    ModeSelected(String),
    /// Silence flush pause threshold selection (milliseconds) from the tray menu.
    SilenceFlushSelected(u32),
    /// Minimum speech RMS selection from the tray menu.
    MinSpeechRmsSelected(f32),
    /// Quit request (tray menu, SIGINT/SIGTERM).
    QuitRequested,
}

/// Transition controller: applies the state machine rules.
/// Side effects (`pw-record`, STT, text insertion)
/// stay outside and are handled by the orchestrator in main.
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

    /// Applies an event and returns the new state.
    /// Events not defined for the current state are ignored.
    pub fn handle(&mut self, event: AppEvent) -> AppState {
        match (self.state, event) {
            // Idle + toggle -> start recording.
            (AppState::Idle, AppEvent::ToggleRequested) => {
                self.state = AppState::Recording;
            }
            // Recording + toggle -> stop pw-record and start transcription.
            (AppState::Recording, AppEvent::ToggleRequested) => {
                self.state = AppState::Transcribing;
            }
            // Transcribing + toggle -> ignored (avoids double clicks/races).
            (AppState::Transcribing, AppEvent::ToggleRequested) => {}
            // AutoFlush segment transcribed during Recording or Transcribing: state unchanged.
            (AppState::Recording | AppState::Transcribing, AppEvent::SegmentTranscribed(_)) => {}
            // End of transcription (Ok or Err) -> always Idle.
            (AppState::Transcribing, AppEvent::TranscriptionFinished(_)) => {
                self.state = AppState::Idle;
            }
            // Error/abort during recording -> goes directly back to Idle.
            (AppState::Recording, AppEvent::SessionAborted) => {
                self.state = AppState::Idle;
            }
            // Quit from any state -> Idle (the orchestrator then exits).
            (_, AppEvent::QuitRequested) => {
                self.state = AppState::Idle;
            }
            // TranscriptionFinished outside Transcribing: ignored.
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
        // A second toggle must not change state.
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
        // From Idle.
        let mut sm = StateMachine::new();
        assert_eq!(sm.handle(AppEvent::QuitRequested), AppState::Idle);
        // From Recording.
        sm.handle(AppEvent::ToggleRequested);
        assert_eq!(sm.state, AppState::Recording);
        assert_eq!(sm.handle(AppEvent::QuitRequested), AppState::Idle);
        // From Transcribing.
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
        // Ignored in Idle.
        assert_eq!(
            sm.handle(AppEvent::SegmentTranscribed(Ok(Some("ciao".into())))),
            AppState::Idle
        );

        // Keeps Recording while in Recording.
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

        // In Transcribing (queue draining) keeps Transcribing until TranscriptionFinished arrives.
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
    fn p1_setting_events_non_cambiano_stato() {
        let events = [
            AppEvent::ModeSelected("batch".into()),
            AppEvent::SilenceFlushSelected(1200),
            AppEvent::MinSpeechRmsSelected(0.015),
        ];

        for event in events.clone() {
            let mut sm = StateMachine::new();
            assert_eq!(sm.handle(event), AppState::Idle);
        }

        for event in events {
            let mut sm = StateMachine::new();
            sm.handle(AppEvent::ToggleRequested);
            assert_eq!(sm.state, AppState::Recording);
            assert_eq!(sm.handle(event), AppState::Recording);
        }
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