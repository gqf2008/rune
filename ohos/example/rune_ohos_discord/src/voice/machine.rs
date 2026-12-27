//! Explicit voice state machines (call room, voice-note recorder, bubble playback) and pure
//! input-level / voice-activity helpers. Transitions return effects instead of touching audio
//! hardware, timers or permissions directly.

use rune::machine::{Attempt, Effects, Seq};
use rune::network_info::{NetworkKind, NetworkStatus};

pub const SAMPLE_RATE: u32 = 48_000;
pub const MAX_VOICE_NOTE_MS: u64 = 60_000;
pub const WAVE_BARS: usize = 44;
pub const RECORDING_LIVE_BARS: usize = 26;

/// Why microphone permission was requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicPurpose {
    JoinRoom((usize, usize)),
    MicTest,
}

/// Microphone call / room session state machine (`Off` holds no room or mic session).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallState {
    Off,
    AwaitingPermission { purpose: MicPurpose, attempt: Attempt, due: f64 },
    PermissionDenied { purpose: MicPurpose },
    InRoom { room: (usize, usize), loopback: bool },
    MicTest { loopback: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallEvent {
    JoinRequested { room: (usize, usize), perm_granted: bool, now: f64 },
    MicTestRequested { perm_granted: bool, now: f64 },
    Leave,
    ToggleLoopback,
    PermissionGranted,
    PermissionDenied,
    PermissionTimeout { attempt: Attempt, now: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallEffect {
    RequestPermission,
    WakeAt(f64),
    OpenMic,
    CloseMic,
    SyncAudioPrefs,
    Toast(&'static str),
}

pub fn step_call(state: &mut CallState, event: CallEvent, seq: &mut Seq) -> Effects<CallEffect> {
    let prev = *state;
    match (prev, event) {
        (CallState::InRoom { room, .. }, CallEvent::JoinRequested { room: r, .. }) if room == r => {
            Effects::none()
        }
        (_, CallEvent::JoinRequested { room, perm_granted, now }) => {
            if perm_granted {
                *state = CallState::InRoom { room, loopback: false };
                Effects::two(CallEffect::OpenMic, CallEffect::Toast("已连接到语音频道"))
            } else {
                enter_awaiting(CallState::AwaitingPermission {
                    purpose: MicPurpose::JoinRoom(room),
                    attempt: seq.next(),
                    due: now + 30.0,
                }, now, state)
            }
        }
        (CallState::MicTest { .. }, CallEvent::MicTestRequested { .. }) => {
            *state = CallState::Off;
            Effects::two(CallEffect::CloseMic, CallEffect::Toast("麦克风测试已停止"))
        }
        (_, CallEvent::MicTestRequested { perm_granted, now }) => {
            if perm_granted {
                *state = CallState::MicTest { loopback: true };
                Effects::two(CallEffect::OpenMic, CallEffect::SyncAudioPrefs)
            } else {
                enter_awaiting(CallState::AwaitingPermission {
                    purpose: MicPurpose::MicTest,
                    attempt: seq.next(),
                    due: now + 30.0,
                }, now, state)
            }
        }
        (CallState::AwaitingPermission { purpose, .. }, CallEvent::PermissionGranted) => {
            match purpose {
                MicPurpose::JoinRoom(room) => {
                    *state = CallState::InRoom { room, loopback: false };
                    Effects::two(CallEffect::OpenMic, CallEffect::Toast("麦克风已授权，已加入语音房"))
                }
                MicPurpose::MicTest => {
                    *state = CallState::MicTest { loopback: true };
                    Effects::two(CallEffect::OpenMic, CallEffect::SyncAudioPrefs)
                }
            }
        }
        (CallState::AwaitingPermission { purpose, .. }, CallEvent::PermissionDenied) => {
            *state = CallState::PermissionDenied { purpose };
            Effects::one(CallEffect::Toast("麦克风权限被拒绝，请允许后重试"))
        }
        (CallState::AwaitingPermission { attempt, due, purpose }, CallEvent::PermissionTimeout { attempt: a, now })
            if attempt == a && now >= due =>
        {
            *state = CallState::PermissionDenied { purpose };
            Effects::one(CallEffect::Toast("麦克风授权超时，点击重试再次发起请求"))
        }
        (_, CallEvent::Leave) => {
            let was_active = matches!(prev, CallState::InRoom { .. } | CallState::MicTest { .. });
            *state = CallState::Off;
            if was_active {
                Effects::two(CallEffect::CloseMic, CallEffect::Toast("已断开语音连接"))
            } else {
                Effects::one(CallEffect::CloseMic)
            }
        }
        (CallState::MicTest { loopback }, CallEvent::ToggleLoopback) => {
            *state = CallState::MicTest { loopback: !loopback };
            Effects::one(CallEffect::SyncAudioPrefs)
        }
        (CallState::InRoom { room, loopback }, CallEvent::ToggleLoopback) => {
            *state = CallState::InRoom { room, loopback: !loopback };
            Effects::one(CallEffect::SyncAudioPrefs)
        }
        _ => Effects::none(),
    }
}

fn enter_awaiting(next: CallState, now: f64, state: &mut CallState) -> Effects<CallEffect> {
    *state = next;
    Effects::two(CallEffect::RequestPermission, CallEffect::WakeAt(now + 0.2))
}

/// Voice-message recording state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecorderState {
    Idle,
    AwaitingPermission { channel: (usize, usize), attempt: Attempt, due: f64 },
    Recording { channel: (usize, usize), started_at: f64, next_tick: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecorderEvent {
    Start { channel: (usize, usize), perm_granted: bool, now: f64 },
    Tick { now: f64 },
    Cancel,
    Send { now: f64 },
    PermissionGranted { now: f64 },
    PermissionDenied,
    PermissionTimeout { attempt: Attempt, now: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecorderEffect {
    RequestPermission,
    WakeAt(f64),
    OpenMic,
    CloseMic,
    FinishAndSend { channel: (usize, usize), elapsed_ms: u64 },
    Toast(&'static str),
}

pub fn step_recorder(state: &mut RecorderState, event: RecorderEvent, seq: &mut Seq) -> Effects<RecorderEffect> {
    let prev = *state;
    match (prev, event) {
        (RecorderState::Idle, RecorderEvent::Start { channel, perm_granted, now }) => {
            if perm_granted {
                *state = RecorderState::Recording { channel, started_at: now, next_tick: now + 0.05 };
                Effects::two(RecorderEffect::OpenMic, RecorderEffect::WakeAt(now + 0.05))
            } else {
                *state = RecorderState::AwaitingPermission {
                    channel,
                    attempt: seq.next(),
                    due: now + 30.0,
                };
                Effects::two(RecorderEffect::RequestPermission, RecorderEffect::WakeAt(now + 0.2))
            }
        }
        (RecorderState::AwaitingPermission { attempt, due, .. }, RecorderEvent::PermissionTimeout { attempt: a, now })
            if attempt == a && now >= due =>
        {
            *state = RecorderState::Idle;
            Effects::one(RecorderEffect::Toast("麦克风授权超时，已取消录音"))
        }
        (RecorderState::AwaitingPermission { channel, .. }, RecorderEvent::PermissionGranted { now }) => {
            *state = RecorderState::Recording { channel, started_at: now, next_tick: now + 0.05 };
            Effects::two(RecorderEffect::OpenMic, RecorderEffect::WakeAt(now + 0.05))
        }
        (RecorderState::AwaitingPermission { .. }, RecorderEvent::PermissionDenied) => {
            *state = RecorderState::Idle;
            Effects::one(RecorderEffect::Toast("未获得麦克风权限，无法录制语音消息"))
        }
        (RecorderState::Recording { .. }, RecorderEvent::Tick { now }) => {
            if let RecorderState::Recording { next_tick, .. } = state {
                if now + 1e-9 < *next_tick {
                    return Effects::none();
                }
                let nt = now + 0.05;
                *next_tick = nt;
                return Effects::one(RecorderEffect::WakeAt(nt));
            }
            Effects::none()
        }
        (RecorderState::Recording { .. }, RecorderEvent::Cancel) => {
            *state = RecorderState::Idle;
            Effects::two(RecorderEffect::CloseMic, RecorderEffect::Toast("已取消语音录制"))
        }
        (RecorderState::Recording { channel, started_at, .. }, RecorderEvent::Send { now }) => {
            let elapsed_ms = (((now - started_at).max(0.0) * 1000.0) as u64).clamp(1, MAX_VOICE_NOTE_MS);
            *state = RecorderState::Idle;
            Effects::two(
                RecorderEffect::CloseMic,
                RecorderEffect::FinishAndSend { channel, elapsed_ms },
            )
        }
        _ => Effects::none(),
    }
}

/// Voice bubble playback state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Playing { note_id: u64, position_ms: u64, duration_ms: u64 },
    Paused { note_id: u64, position_ms: u64, duration_ms: u64 },
}

impl PlaybackState {
    pub fn note_id(self) -> Option<u64> {
        match self {
            PlaybackState::Idle => None,
            PlaybackState::Playing { note_id, .. } | PlaybackState::Paused { note_id, .. } => Some(note_id),
        }
    }

    pub fn position_ms(self) -> u64 {
        match self {
            PlaybackState::Idle => 0,
            PlaybackState::Playing { position_ms, .. } | PlaybackState::Paused { position_ms, .. } => position_ms,
        }
    }

    pub fn duration_ms(self) -> u64 {
        match self {
            PlaybackState::Idle => 0,
            PlaybackState::Playing { duration_ms, .. } | PlaybackState::Paused { duration_ms, .. } => duration_ms,
        }
    }

    pub fn is_playing(self) -> bool {
        matches!(self, PlaybackState::Playing { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEvent {
    Toggle { note_id: u64, duration_ms: u64 },
    Seek { note_id: u64, position_ms: u64 },
    Progress { note_id: u64, position_ms: u64 },
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEffect {
    StartAudio { note_id: u64, from_ms: u64 },
    PauseAudio,
    SeekPaused { from_ms: u64 },
    ResumeAudio { note_id: u64, from_ms: u64 },
    StopAudio,
}

pub fn step_playback(state: &mut PlaybackState, event: PlaybackEvent) -> Effects<PlaybackEffect> {
    let prev = *state;
    match (prev, event) {
        (PlaybackState::Idle, PlaybackEvent::Toggle { note_id, duration_ms }) if duration_ms > 0 => {
            *state = PlaybackState::Playing { note_id, position_ms: 0, duration_ms };
            Effects::one(PlaybackEffect::StartAudio { note_id, from_ms: 0 })
        }
        (PlaybackState::Playing { note_id, position_ms, duration_ms }, PlaybackEvent::Toggle { note_id: n, .. })
            if note_id == n =>
        {
            *state = PlaybackState::Paused { note_id, position_ms, duration_ms };
            Effects::one(PlaybackEffect::PauseAudio)
        }
        (PlaybackState::Paused { note_id, position_ms, duration_ms }, PlaybackEvent::Toggle { note_id: n, .. })
            if note_id == n =>
        {
            *state = PlaybackState::Playing { note_id, position_ms, duration_ms };
            Effects::one(PlaybackEffect::ResumeAudio { note_id, from_ms: position_ms })
        }
        (PlaybackState::Playing { .. } | PlaybackState::Paused { .. }, PlaybackEvent::Toggle { note_id, duration_ms })
            if duration_ms > 0 =>
        {
            *state = PlaybackState::Playing { note_id, position_ms: 0, duration_ms };
            Effects::one(PlaybackEffect::StartAudio { note_id, from_ms: 0 })
        }
        (PlaybackState::Paused { note_id, duration_ms, .. }, PlaybackEvent::Seek { note_id: n, position_ms })
            if note_id == n && position_ms < duration_ms =>
        {
            *state = PlaybackState::Paused { note_id, position_ms, duration_ms };
            Effects::one(PlaybackEffect::SeekPaused { from_ms: position_ms })
        }
        (PlaybackState::Playing { note_id, duration_ms, .. }, PlaybackEvent::Seek { note_id: n, position_ms })
            if note_id == n && position_ms < duration_ms =>
        {
            *state = PlaybackState::Playing { note_id, position_ms, duration_ms };
            Effects::one(PlaybackEffect::StartAudio { note_id, from_ms: position_ms })
        }
        (PlaybackState::Playing { note_id, duration_ms, .. }, PlaybackEvent::Progress { note_id: n, position_ms })
            if note_id == n =>
        {
            let pos = position_ms.min(duration_ms);
            if pos >= duration_ms {
                *state = PlaybackState::Idle;
                return Effects::one(PlaybackEffect::StopAudio);
            }
            if let PlaybackState::Playing { position_ms: p, .. } = state {
                if *p != pos {
                    *p = pos;
                }
            }
            Effects::none()
        }
        (PlaybackState::Playing { .. } | PlaybackState::Paused { .. }, PlaybackEvent::Stop) => {
            *state = PlaybackState::Idle;
            Effects::one(PlaybackEffect::StopAudio)
        }
        _ => Effects::none(),
    }
}

/// Input sensitivity (`0..=100`, higher = more sensitive) mapped to linear RMS gate threshold.
pub fn input_threshold(sens_pct: u32) -> f32 {
    let sens = (sens_pct.min(100) as f32) / 100.0;
    0.14 * (1.0 - sens) * (1.0 - sens) + 0.006
}

/// Input gain multiplier (`gain_pct` in `10..=200` -> `0.10..=2.0`).
pub fn gain_factor(gain_pct: u32) -> f32 {
    (gain_pct.clamp(10, 200) as f32) / 100.0
}

/// Pure local speaking decision driven by real mic RMS level plus mute/deafen/PTT gates.
pub fn local_speaking(
    muted: bool,
    deafened: bool,
    ptt_mode: bool,
    ptt_held: bool,
    rms: f32,
    gain_pct: u32,
    sens_pct: u32,
) -> bool {
    if muted || deafened || (ptt_mode && !ptt_held) {
        return false;
    }
    let level = rms * gain_factor(gain_pct);
    level.is_finite() && level >= input_threshold(sens_pct)
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_s = ms / 1000;
    format!("{:02}:{:02}", total_s / 60, total_s % 60)
}

/// Short transport label for voice status chips and bars.
pub fn network_kind_label(kind: NetworkKind) -> &'static str {
    match kind {
        NetworkKind::Wifi => "Wi-Fi",
        NetworkKind::Cellular => "蜂窝网络",
        NetworkKind::Wired => "有线网络",
        NetworkKind::Other => "其他网络",
        NetworkKind::Offline => "离线",
        _ => "网络正常",
    }
}

/// One-line description of the active voice connection's network path.
pub fn voice_network_summary(status: NetworkStatus) -> String {
    if !status.online {
        "离线".to_string()
    } else if status.constrained {
        format!("{} · 省流", network_kind_label(status.kind))
    } else {
        network_kind_label(status.kind).to_string()
    }
}

/// Transition notice shown when the network path changes during an active voice session.
pub fn voice_network_notice(
    prev: NetworkStatus,
    next: NetworkStatus,
    call_active: bool,
) -> Option<&'static str> {
    if !call_active || prev == next {
        return None;
    }
    if prev.online && !next.online {
        return Some("网络已断开，语音连接可能中断");
    }
    if !prev.online && next.online {
        return Some("网络已恢复，语音连接继续");
    }
    if prev.online && next.online {
        if prev.kind != next.kind {
            return match next.kind {
                NetworkKind::Cellular => Some("网络已切换至蜂窝网络"),
                NetworkKind::Wifi => Some("网络已切换至 Wi-Fi"),
                NetworkKind::Wired => Some("网络已切换至有线网络"),
                _ => Some("网络已切换"),
            };
        }
        if next.constrained && !prev.constrained {
            return Some("网络进入省流模式，语音质量可能下降");
        }
    }
    None
}
