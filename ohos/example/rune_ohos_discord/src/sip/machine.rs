//! Explicit UI-side SIP call lifecycle state machine (pure transitions, zero I/O).
//!
//! `rsipstack` owns RFC 3261 transaction/dialog machines on the worker thread; this machine
//! tracks what the RuneCord UI believes is on screen so stale/duplicate events never corrupt UI
//! mode, and UI intents always map to explicit effects.

#[derive(Clone, Debug, PartialEq)]
pub enum SipCallState {
    Idle,
    Dialing { target: String },
    RingingOut { peer: String, early_media: bool },
    IncomingRinging { from_uri: String, from_display: String },
    Active { peer: String, outgoing: bool, early_media_only: bool },
    Ending { peer: String, reason: String },
    Failed { reason: String, at: f64 },
}

impl SipCallState {
    pub fn is_busy(&self) -> bool {
        !matches!(self, SipCallState::Idle | SipCallState::Failed { .. })
    }

    pub fn is_active_audio(&self) -> bool {
        match self {
            SipCallState::Active { early_media_only, .. } => !*early_media_only,
            SipCallState::RingingOut { early_media, .. } => *early_media,
            _ => false,
        }
    }

    pub fn peer_label(&self) -> String {
        match self {
            SipCallState::Idle => String::new(),
            SipCallState::Dialing { target } => target.clone(),
            SipCallState::RingingOut { peer, .. } => peer.clone(),
            SipCallState::IncomingRinging { from_display, from_uri } => {
                if from_display.is_empty() { from_uri.clone() } else { from_display.clone() }
            }
            SipCallState::Active { peer, .. } => peer.clone(),
            SipCallState::Ending { peer, .. } => peer.clone(),
            SipCallState::Failed { .. } => String::new(),
        }
    }

    pub fn short_status(&self) -> String {
        match self {
            SipCallState::Idle => "空闲".to_string(),
            SipCallState::Dialing { .. } => "正在呼叫…".to_string(),
            SipCallState::RingingOut { .. } => "对方振铃中".to_string(),
            SipCallState::IncomingRinging { .. } => "来电振铃".to_string(),
            SipCallState::Active { early_media_only, .. } => {
                if *early_media_only { "早期媒体（回铃音）".to_string() } else { "通话中".to_string() }
            }
            SipCallState::Ending { .. } => "正在挂断…".to_string(),
            SipCallState::Failed { reason, .. } => format!("通话结束：{reason}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CallUiEvent {
    Dial { target: String },
    Incoming { from_uri: String, from_display: String },
    OutgoingRinging { peer: String },
    OutgoingEarlyMedia { peer: String },
    OutgoingAnswered { peer: String },
    IncomingAnswered { peer: String },
    AnswerRequested { peer: String },
    RejectRequested,
    HangupRequested,
    Ended { reason: String, now: f64 },
    DismissBanner,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CallUiEffect {
    StartInvite { target: String },
    Answer,
    Reject,
    Hangup,
    ReleaseMedia,
}

pub fn step_call_ui(state: &mut SipCallState, event: CallUiEvent) -> Vec<CallUiEffect> {
    match event {
        CallUiEvent::Dial { target } => {
            if state.is_busy() || target.trim().is_empty() {
                return Vec::new();
            }
            *state = SipCallState::Dialing { target: target.trim().to_string() };
            vec![CallUiEffect::StartInvite { target: target.trim().to_string() }]
        }
        CallUiEvent::Incoming { from_uri, from_display } => {
            if state.is_busy() {
                return Vec::new();
            }
            *state = SipCallState::IncomingRinging { from_uri, from_display };
            Vec::new()
        }
        CallUiEvent::OutgoingRinging { peer } => {
            if matches!(state, SipCallState::Dialing { .. } | SipCallState::RingingOut { .. }) {
                *state = SipCallState::RingingOut { peer, early_media: false };
            }
            Vec::new()
        }
        CallUiEvent::OutgoingEarlyMedia { peer } => {
            if matches!(state, SipCallState::Dialing { .. } | SipCallState::RingingOut { .. }) {
                *state = SipCallState::RingingOut { peer, early_media: true };
            }
            Vec::new()
        }
        CallUiEvent::OutgoingAnswered { peer } => {
            if matches!(state, SipCallState::Dialing { .. } | SipCallState::RingingOut { .. } | SipCallState::Ending { .. }) {
                *state = SipCallState::Active { peer, outgoing: true, early_media_only: false };
            }
            Vec::new()
        }
        CallUiEvent::AnswerRequested { peer } => {
            if matches!(state, SipCallState::IncomingRinging { .. }) {
                *state = SipCallState::Active { peer, outgoing: false, early_media_only: false };
                return vec![CallUiEffect::Answer];
            }
            Vec::new()
        }
        CallUiEvent::IncomingAnswered { peer } => {
            if matches!(state, SipCallState::IncomingRinging { .. }) {
                *state = SipCallState::Active { peer, outgoing: false, early_media_only: false };
            }
            Vec::new()
        }
        CallUiEvent::RejectRequested => {
            if matches!(state, SipCallState::IncomingRinging { .. }) {
                *state = SipCallState::Idle;
                return vec![CallUiEffect::Reject, CallUiEffect::ReleaseMedia];
            }
            Vec::new()
        }
        CallUiEvent::HangupRequested => match state {
            SipCallState::IncomingRinging { .. } => {
                *state = SipCallState::Idle;
                vec![CallUiEffect::Reject, CallUiEffect::ReleaseMedia]
            }
            SipCallState::Idle | SipCallState::Failed { .. } => Vec::new(),
            _ => {
                let peer = state.peer_label();
                *state = SipCallState::Ending { peer, reason: "本端挂断".to_string() };
                vec![CallUiEffect::Hangup]
            }
        },
        CallUiEvent::Ended { reason, now } => {
            if matches!(state, SipCallState::Idle) {
                return Vec::new();
            }
            *state = SipCallState::Failed { reason, at: now };
            vec![CallUiEffect::ReleaseMedia]
        }
        CallUiEvent::DismissBanner => {
            if matches!(state, SipCallState::Failed { .. }) {
                *state = SipCallState::Idle;
            }
            Vec::new()
        }
    }
}
