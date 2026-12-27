//! RuneCord voice experience: real microphone capture and speaker playback on OpenHarmony
//! (`OHAudio`) and desktop, voice-room stage controls (mute, deafen, push-to-talk, VAD gate,
//! mic-test loopback), and Discord-style voice messages with real PCM waveforms.

pub mod engine;
pub mod machine;
pub mod ui;
pub mod wav;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use rune::machine::Seq;
use rune::network_info::NetworkStatus;
use rune::{Tx, mic_permission};
use mic_permission::MicPermission;

use crate::{Attachment, Message, Reaction, State};
use engine::AudioEngine;
use machine::{
    CallEffect, CallEvent, CallState, PlaybackEffect, PlaybackEvent, PlaybackState, RecorderEffect,
    RecorderEvent, RecorderState, format_duration_ms, local_speaking,
};

pub struct VoiceUi {
    pub call: CallState,
    pub recorder: RecorderState,
    pub playback: PlaybackState,
    pub seq: Seq,
    pub room_view: bool,
    pub ptt_mode: bool,
    pub ptt_held: bool,
    pub gain_pct: u32,
    pub sens_pct: u32,
    pub speaking: bool,
    pub speak_hold_until: f64,
    pub mic_level: f32,
    pub engine: AudioEngine,
    pub played_notes: Vec<u64>,
    net_seen: Option<NetworkStatus>,
    last_poll_now: f64,
    last_meter_key: u32,
}

impl Default for VoiceUi {
    fn default() -> Self {
        Self {
            call: CallState::Off,
            recorder: RecorderState::Idle,
            playback: PlaybackState::Idle,
            seq: Seq::default(),
            room_view: false,
            ptt_mode: false,
            ptt_held: false,
            gain_pct: 100,
            sens_pct: 50,
            speaking: false,
            speak_hold_until: 0.0,
            mic_level: 0.0,
            engine: AudioEngine::default(),
            played_notes: Vec::new(),
            net_seen: None,
            last_poll_now: 0.0,
            last_meter_key: 0,
        }
    }
}

impl VoiceUi {
    pub fn is_in_room(&self) -> bool {
        matches!(self.call, CallState::InRoom { .. })
    }

    pub fn is_mic_test(&self) -> bool {
        matches!(self.call, CallState::MicTest { .. })
    }

    pub fn call_loopback(&self) -> bool {
        match self.call {
            CallState::InRoom { loopback, .. } | CallState::MicTest { loopback } => loopback,
            _ => false,
        }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.recorder, RecorderState::Recording { .. })
    }

    pub fn mark_note_played(&mut self, note_id: u64) {
        if !self.played_notes.contains(&note_id) {
            self.played_notes.push(note_id);
            if self.played_notes.len() > 128 {
                self.played_notes.remove(0);
            }
        }
    }

    pub fn is_note_played(&self, note_id: u64) -> bool {
        self.played_notes.contains(&note_id)
    }

    pub fn mic_busy(&self) -> bool {
        matches!(self.call, CallState::InRoom { .. } | CallState::MicTest { .. })
            || matches!(self.recorder, RecorderState::Recording { .. })
    }

    pub fn permission_label(&self) -> &'static str {
        if cfg!(target_env = "ohos") {
            match mic_permission::state() {
                MicPermission::Granted => "已授权",
                MicPermission::Denied => "已拒绝（点击重新申请）",
                MicPermission::Unknown => "未申请（首次使用弹出系统授权）",
            }
        } else {
            "由桌面系统音频会话管理"
        }
    }
}

pub fn mic_perm_ok() -> bool {
    mic_permission::state() == MicPermission::Granted
}

impl State {
    pub fn voice_channel_name(&self) -> String {
        match self.voice {
            Some((si, ci)) => self.servers.get(si).and_then(|s| s.channels.get(ci)).map(|c| c.name.clone()).unwrap_or_default(),
            None => String::new(),
        }
    }

    fn sync_voice_room_field(&mut self) {
        self.voice = match self.voice_ui.call {
            CallState::InRoom { room, .. } => Some(room),
            _ => None,
        };
        let join_pending = matches!(
            self.voice_ui.call,
            CallState::AwaitingPermission { purpose: machine::MicPurpose::JoinRoom(_), .. }
                | CallState::PermissionDenied { purpose: machine::MicPurpose::JoinRoom(_) }
        );
        if self.voice.is_none() && !join_pending {
            self.voice_ui.room_view = false;
        }
    }

    pub fn run_call_event(&mut self, event: CallEvent, tx: &mut Tx) {
        let effects = machine::step_call(&mut self.voice_ui.call, event, &mut self.voice_ui.seq);
        for eff in effects {
            match eff {
                CallEffect::RequestPermission => {
                    mic_permission::request();
                    log_perm_state();
                }
                CallEffect::WakeAt(due) => tx.wake_at(due),
                CallEffect::OpenMic => {
                    if let Err(e) = self.voice_ui.engine.ensure_input() {
                        self.voice_ui.call = CallState::Off;
                        self.show_toast(&e, tx);
                    } else {
                        self.voice_ui.engine.set_deafened(self.deafened);
                    }
                }
                CallEffect::CloseMic => {
                    if !self.voice_ui.is_recording() {
                        self.voice_ui.engine.release_input();
                    }
                    self.voice_ui.speaking = false;
                    self.voice_ui.mic_level = 0.0;
                }
                CallEffect::SyncAudioPrefs => {
                    let _ = self.voice_ui.call_loopback();
                    self.voice_ui.engine.set_deafened(self.deafened);
                }
                CallEffect::Toast(msg) => self.show_toast(msg, tx),
            }
        }
        self.sync_voice_room_field();
    }

    pub fn run_recorder_event(&mut self, event: RecorderEvent, tx: &mut Tx) {
        let effects = machine::step_recorder(&mut self.voice_ui.recorder, event, &mut self.voice_ui.seq);
        for eff in effects {
            match eff {
                RecorderEffect::RequestPermission => {
                    mic_permission::request();
                    log_perm_state();
                }
                RecorderEffect::WakeAt(due) => tx.wake_at(due),
                RecorderEffect::OpenMic => {
                    if let Err(e) = self.voice_ui.engine.ensure_input() {
                        self.voice_ui.recorder = RecorderState::Idle;
                        self.show_toast(&e, tx);
                    }
                    self.voice_ui.engine.clear_recording();
                }
                RecorderEffect::CloseMic => {
                    if !self.voice_ui.mic_busy() {
                        self.voice_ui.engine.release_input();
                    }
                }
                RecorderEffect::FinishAndSend { channel, elapsed_ms } => {
                    self.finish_and_push_voice_note(channel, elapsed_ms, tx);
                }
                RecorderEffect::Toast(msg) => self.show_toast(msg, tx),
            }
        }
    }

    pub fn run_playback_event(&mut self, event: PlaybackEvent, tx: &mut Tx) {
        let effects = machine::step_playback(&mut self.voice_ui.playback, event);
        for eff in effects {
            match eff {
                PlaybackEffect::StartAudio { note_id, from_ms } | PlaybackEffect::ResumeAudio { note_id, from_ms } => {
                    if let Err(e) = self.voice_ui.engine.start_play_segment(note_id, from_ms) {
                        self.voice_ui.playback = PlaybackState::Idle;
                        self.show_toast(&e, tx);
                    } else {
                        tx.wake_at(tx.clock + 0.05);
                    }
                }
                PlaybackEffect::PauseAudio => self.voice_ui.engine.pause_play(),
                PlaybackEffect::SeekPaused { .. } => {
                    // Machine already updated `position_ms`; resume seeks from it via `ResumeAudio`.
                }
                PlaybackEffect::StopAudio => self.voice_ui.engine.stop_play(),
            }
        }
    }

    pub fn join_or_focus_voice(&mut self, ci: usize, tx: &mut Tx) {
        // Discord voice channels join a FreeSWITCH conference / P2P target via SIP.
        self.sip_join_voice_channel(ci, tx);
    }

    /// Existing toggle entry point (keeps compatibility with sidebar disconnect and tests).
    pub fn toggle_voice(&mut self, ci: usize, tx: &mut Tx) {
        let pair = (self.server, ci);
        if matches!(self.voice_ui.call, CallState::InRoom { room, .. } if room == pair) || self.voice == Some(pair) {
            self.leave_voice(tx);
        } else {
            self.join_or_focus_voice(ci, tx);
        }
    }

    pub fn leave_voice(&mut self, tx: &mut Tx) {
        if self.sip.voice_room.is_some() {
            if self.sip.call.is_busy() {
                self.sip_hangup_call(tx);
            }
            self.sip.voice_room = None;
        }
        self.run_call_event(CallEvent::Leave, tx);
        self.voice = None;
    }

    pub fn toggle_mic_test(&mut self, tx: &mut Tx) {
        self.run_call_event(
            CallEvent::MicTestRequested { perm_granted: mic_perm_ok(), now: tx.clock },
            tx,
        );
    }

    pub fn toggle_loopback(&mut self, tx: &mut Tx) {
        if matches!(self.voice_ui.call, CallState::InRoom { .. } | CallState::MicTest { .. }) {
            self.run_call_event(CallEvent::ToggleLoopback, tx);
        } else {
            self.toggle_mic_test(tx);
        }
    }

    pub fn set_mic_muted(&mut self, muted: bool, tx: &mut Tx) {
        self.mic_muted = muted;
        if self.sip.call.is_busy() {
            self.sip.muted = muted;
            if let Some(h) = self.sip.handle.as_ref() {
                h.send(crate::sip::engine::SipCommand::SetMuted(muted));
            }
        }
        if muted {
            self.voice_ui.speaking = false;
        }
        tx.wake_at(tx.clock + 0.03);
    }

    pub fn set_deafened(&mut self, deaf: bool, tx: &mut Tx) {
        self.deafened = deaf;
        if self.sip.call.is_busy() {
            self.sip.deafened = deaf;
            if let Some(h) = self.sip.handle.as_ref() {
                h.send(crate::sip::engine::SipCommand::SetDeafened(deaf));
            }
        }
        if deaf {
            self.mic_muted = true;
            self.voice_ui.speaking = false;
        } else if self.sip.call.is_busy() {
            self.mic_muted = self.sip.muted;
        }
        self.voice_ui.engine.set_deafened(deaf);
        tx.wake_at(tx.clock + 0.03);
    }

    pub fn set_ptt_mode(&mut self, on: bool) {
        self.voice_ui.ptt_mode = on;
        if !on {
            self.voice_ui.ptt_held = false;
        }
    }

    pub fn set_ptt_held(&mut self, held: bool, tx: &mut Tx) {
        self.voice_ui.ptt_held = held;
        if !held {
            self.voice_ui.speaking = false;
        }
        tx.wake_at(tx.clock + 0.03);
    }

    pub fn set_gain_pct(&mut self, pct: u32) {
        self.voice_ui.gain_pct = pct.clamp(10, 200);
    }

    pub fn set_sens_pct(&mut self, pct: u32) {
        self.voice_ui.sens_pct = pct.min(100);
    }

    pub fn start_voice_recording(&mut self, tx: &mut Tx) {
        if self.sip.mic_exclusive() {
            self.show_toast("SIP 通话中，结束通话后再录制语音消息", tx);
            return;
        }
        self.pop = crate::Pop::None;
        let channel = (self.server, self.active_channel_idx());
        self.run_recorder_event(
            RecorderEvent::Start { channel, perm_granted: mic_perm_ok(), now: tx.clock },
            tx,
        );
    }

    pub fn cancel_voice_recording(&mut self, tx: &mut Tx) {
        self.run_recorder_event(RecorderEvent::Cancel, tx);
        self.voice_ui.engine.clear_recording();
    }

    pub fn send_voice_recording(&mut self, tx: &mut Tx) {
        self.run_recorder_event(RecorderEvent::Send { now: tx.clock }, tx);
    }

    fn finish_and_push_voice_note(&mut self, channel: (usize, usize), elapsed_ms: u64, tx: &mut Tx) {
        let id = self.next_id;
        self.next_id += 1;
        let (duration_ms, peaks) = self.voice_ui.engine.finish_recording(id);
        let _ = elapsed_ms;
        let note = Attachment::Voice { duration_ms, peaks, demo: false, seed: 0 };
        if let Some(ch) = self.servers.get_mut(channel.0).and_then(|s| s.channels.get_mut(channel.1)) {
            ch.msgs.push(Message {
                id,
                author: crate::ME,
                time: "刚刚".to_string(),
                body: String::new(),
                reply_to: None,
                attachment: Some(note),
                reactions: vec![Reaction { emoji: "🎙️", count: 1, me: true }],
                highlight: false,
                pinned: false,
            });
        }
        self.show_toast(&format!("🎙️ 语音消息已发送（{} · 真实麦克风）", format_duration_ms(duration_ms)), tx);
        engine::log_event(&format!("voice note sent id={id} duration_ms={duration_ms}"));
    }

    pub fn toggle_voice_note(&mut self, note_id: u64, duration_ms: u64, demo: bool, seed: u64, tx: &mut Tx) {
        if !self.voice_ui.engine.has_cached(note_id) {
            if demo {
                let samples = wav::demo_voice_samples(seed, duration_ms);
                self.voice_ui.engine.cache_put(note_id, samples);
            } else {
                self.show_toast("该语音不在本次会话缓存中，请重新录制", tx);
                return;
            }
        }
        self.run_playback_event(PlaybackEvent::Toggle { note_id, duration_ms }, tx);
        tx.wake_at(tx.clock + 0.05);
    }

    pub fn seek_voice_note(&mut self, note_id: u64, duration_ms: u64, frac: f32, tx: &mut Tx) {
        let position_ms = (duration_ms as f32 * frac.clamp(0.0, 0.995)) as u64;
        self.run_playback_event(PlaybackEvent::Seek { note_id, position_ms }, tx);
        tx.wake_at(tx.clock + 0.05);
    }

    pub fn voice_recorder_elapsed_ms(&self, now: f64) -> u64 {
        match self.voice_ui.recorder {
            RecorderState::Recording { started_at, .. } => ((now - started_at).max(0.0) * 1000.0) as u64,
            _ => 0,
        }
    }

    pub fn voice_note_progress(&self, note_id: u64) -> (u64, u64, bool) {
        match self.voice_ui.playback {
            PlaybackState::Idle => (0, 0, false),
            PlaybackState::Playing { note_id: n, position_ms, duration_ms } if n == note_id => (position_ms, duration_ms, true),
            PlaybackState::Paused { note_id: n, position_ms, duration_ms } if n == note_id => (position_ms, duration_ms, false),
            _ => (0, 0, false),
        }
    }

    pub fn format_rec_time(&self, now: f64) -> String {
        format_duration_ms(self.voice_recorder_elapsed_ms(now))
    }
}

fn log_perm_state() {
    engine::log_event(&format!("mic permission state={:?}", mic_permission::state()));
}

pub fn poll_voice(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    // Surface network path transitions (offline / reconnect / Wi-Fi<->cellular) while a voice
    // session is active so the stage and compact bar never look connected after connectivity loss.
    let net = rune::network_info::status();
    let call_active_now = matches!(s.voice_ui.call, CallState::InRoom { .. } | CallState::MicTest { .. })
        || s.sip.call.is_busy();
    if let Some(prev) = s.voice_ui.net_seen
        && let Some(notice) = machine::voice_network_notice(prev, net, call_active_now)
    {
        s.show_toast(notice, tx);
        changed = true;
    }
    s.voice_ui.net_seen = Some(net);

    // Resolve microphone permission outcomes (asynchronous system dialog on OHOS).
    let perm = mic_permission::state();
    match perm {
        MicPermission::Granted => {
            if matches!(s.voice_ui.call, CallState::AwaitingPermission { .. }) {
                s.run_call_event(CallEvent::PermissionGranted, tx);
                changed = true;
            }
            if matches!(s.voice_ui.recorder, RecorderState::AwaitingPermission { .. }) {
                s.run_recorder_event(RecorderEvent::PermissionGranted { now }, tx);
                changed = true;
            }
        }
        MicPermission::Denied => {
            if matches!(s.voice_ui.call, CallState::AwaitingPermission { .. }) {
                s.run_call_event(CallEvent::PermissionDenied, tx);
                changed = true;
            }
            if matches!(s.voice_ui.recorder, RecorderState::AwaitingPermission { .. }) {
                s.run_recorder_event(RecorderEvent::PermissionDenied, tx);
                changed = true;
            }
        }
        MicPermission::Unknown => {
            if let CallState::AwaitingPermission { attempt, .. } = s.voice_ui.call {
                s.run_call_event(CallEvent::PermissionTimeout { attempt, now }, tx);
            }
            if let RecorderState::AwaitingPermission { attempt, .. } = s.voice_ui.recorder {
                s.run_recorder_event(RecorderEvent::PermissionTimeout { attempt, now }, tx);
            }
            if matches!(s.voice_ui.call, CallState::AwaitingPermission { .. })
                || matches!(s.voice_ui.recorder, RecorderState::AwaitingPermission { .. })
            {
                tx.wake_at(now + 0.2);
            }
        }
    }

    let rec_active = s.voice_ui.is_recording();
    let call_active = matches!(s.voice_ui.call, CallState::InRoom { .. } | CallState::MicTest { .. });
    // SIP media owns OHAudio mic exclusively during SIP calls so two capturers never fight.
    let mic_needed = (rec_active || call_active) && !s.sip.mic_exclusive();
    let muted = s.mic_muted || s.deafened;

    if mic_needed && !s.voice_ui.engine.input_open() {
        if let Err(e) = s.voice_ui.engine.ensure_input() {
            s.show_toast(&e, tx);
            if call_active {
                s.leave_voice(tx);
            }
            if rec_active {
                s.voice_ui.recorder = RecorderState::Idle;
            }
            return true;
        }
        changed = true;
    } else if !mic_needed && s.voice_ui.engine.input_open() {
        s.voice_ui.engine.release_input();
        s.voice_ui.speaking = false;
        s.voice_ui.mic_level = 0.0;
        return true;
    }

    if mic_needed && s.voice_ui.engine.input_open() {
        let dt = if s.voice_ui.last_poll_now > 0.0 { (now - s.voice_ui.last_poll_now).clamp(0.001, 0.25) as f32 } else { 0.033 };
        s.voice_ui.last_poll_now = now;
        let loopback = s.voice_ui.call_loopback() && !s.voice_ui.is_recording();
        let gain = machine::gain_factor(s.voice_ui.gain_pct);
        let p = s.voice_ui.engine.pump_input(rec_active, loopback, muted, gain, dt);

        let raw_speaking = local_speaking(
            muted, s.deafened, s.voice_ui.ptt_mode, s.voice_ui.ptt_held, p.rms, s.voice_ui.gain_pct, s.voice_ui.sens_pct,
        );
        if raw_speaking {
            s.voice_ui.speak_hold_until = now + 0.28;
        }
        let gated_off = muted || (s.voice_ui.ptt_mode && !s.voice_ui.ptt_held);
        let speaking_now = !gated_off && (raw_speaking || now < s.voice_ui.speak_hold_until);
        if speaking_now != s.voice_ui.speaking {
            s.voice_ui.speaking = speaking_now;
            changed = true;
        }
        let meter = if gated_off { 0.0 } else { (p.rms * gain * 3.2).clamp(0.0, 1.0) };
        s.voice_ui.mic_level = meter;
        let meter_key = (meter * 24.0) as u32;
        if meter_key != s.voice_ui.last_meter_key {
            s.voice_ui.last_meter_key = meter_key;
            changed = true;
        }

        if rec_active {
            s.run_recorder_event(RecorderEvent::Tick { now }, tx);
            if s.voice_ui.engine.rec_is_full() {
                s.send_voice_recording(tx);
            }
            changed = true;
        }
        tx.wake_at(now + 0.05);
    } else {
        s.voice_ui.last_poll_now = now;
    }

    // Playback pump: updates position and returns visible-change only when progress bar or label moves.
    if let PlaybackState::Playing { note_id, duration_ms, position_ms } = s.voice_ui.playback {
        let (pos, finished) = s.voice_ui.engine.pump_playback(note_id, duration_ms);
        s.run_playback_event(PlaybackEvent::Progress { note_id, position_ms: pos }, tx);
        if finished {
            s.voice_ui.mark_note_played(note_id);
            changed = true;
        } else {
            let old_bucket = (position_ms * 88 / duration_ms.max(1), position_ms / 500);
            let new_bucket = (pos * 88 / duration_ms.max(1), pos / 500);
            if old_bucket != new_bucket {
                changed = true;
            }
            tx.wake_at(now + 0.05);
        }
    }

    changed
}
