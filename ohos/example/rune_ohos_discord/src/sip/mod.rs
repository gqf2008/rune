//! FreeSWITCH SIP voice (point-to-point calls, conferences, echo test, incoming calls) and
//! symmetric RTP media for RuneCord. All sockets/transactions run on a dedicated worker thread;
//! UI only exchanges non-blocking commands/events and renders explicit state machines.

pub mod config;
pub mod engine;
pub mod g711;
pub mod machine;
pub mod media_pump;
pub mod ringtone;
pub mod sdp_rtp;
pub mod stage;
pub mod ui;
mod call_flow;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use std::sync::mpsc;

use rune::{TextEdit, Tx};

use crate::{Pop, State};
use config::{
    SipAccountConfig, load_config_async, save_config_async,
};
use engine::{SipCommand, SipEngineHandle, SipEvent, spawn_sip_engine};
use machine::{
    CallUiEffect, CallUiEvent, SipCallState, step_call_ui,
};
use media_pump::MediaStatsSnapshot;

pub struct SipUi {
    pub cfg: SipAccountConfig,
    pub applied_cfg: Option<SipAccountConfig>,
    pub server_edit: TextEdit,
    pub port_edit: TextEdit,
    pub user_edit: TextEdit,
    pub pass_edit: TextEdit,
    pub display_edit: TextEdit,
    pub external_edit: TextEdit,
    pub target_edit: TextEdit,
    pub handle: Option<SipEngineHandle>,
    cfg_load_rx: Option<mpsc::Receiver<Option<SipAccountConfig>>>,
    pub cfg_loaded_once: bool,
    pub reg_text: String,
    pub reg_ok: bool,
    pub stack_info: String,
    pub notice: String,
    pub call: SipCallState,
    pub muted: bool,
    pub hold: bool,
    pub deafened: bool,
    pub speaker_on: bool,
    pub voice_room: Option<(usize, usize)>,
    pub p2p_stage: bool,
    pub diag_open: bool,
    pub hold_menu_open: bool,
    pub ringing_active: bool,
    pub stats: MediaStatsSnapshot,
    pub last_dtmf: Option<char>,
    pub call_started_at: Option<f64>,
    pub call_elapsed_secs: u64,
    pub meter_local_pct: u8,
    pub meter_remote_pct: u8,
}

impl Default for SipUi {
    fn default() -> Self {
        let cfg = SipAccountConfig::default();
        Self {
            server_edit: TextEdit::new(cfg.server_host.clone()),
            port_edit: TextEdit::new(cfg.sip_port.to_string()),
            user_edit: TextEdit::new(cfg.username.clone()),
            pass_edit: TextEdit::new(cfg.password.clone()).secure(),
            display_edit: TextEdit::new(cfg.display_name.clone()),
            external_edit: TextEdit::new(cfg.external_ip.clone()),
            target_edit: TextEdit::new("3000".to_string()),
            cfg,
            applied_cfg: None,
            handle: None,
            cfg_load_rx: Some(load_config_async()),
            cfg_loaded_once: false,
            reg_text: "未连接 SIP 服务器".to_string(),
            reg_ok: false,
            stack_info: String::new(),
            notice: String::new(),
            call: SipCallState::Idle,
            muted: false,
            hold: false,
            deafened: false,
            speaker_on: true,
            voice_room: None,
            p2p_stage: false,
            diag_open: false,
            hold_menu_open: false,
            ringing_active: false,
            stats: MediaStatsSnapshot {
                local_rms: 0.0,
                remote_rms: 0.0,
                tx_packets: 0,
                rx_packets: 0,
                lost_packets: 0,
                remote_target: String::new(),
                latched: false,
            },
            last_dtmf: None,
            call_started_at: None,
            call_elapsed_secs: 0,
            meter_local_pct: 0,
            meter_remote_pct: 0,
        }
    }
}

impl SipUi {
    pub fn sync_edits_from_cfg(&mut self) {
        self.server_edit.replace_text(self.cfg.server_host.clone());
        self.port_edit.replace_text(self.cfg.sip_port.to_string());
        self.user_edit.replace_text(self.cfg.username.clone());
        self.pass_edit.replace_text(self.cfg.password.clone());
        self.display_edit.replace_text(self.cfg.display_name.clone());
        self.external_edit.replace_text(self.cfg.external_ip.clone());
    }

    pub fn cfg_from_edits(&self) -> SipAccountConfig {
        let port = self.port_edit.text.trim().parse::<u16>().unwrap_or(5060);
        SipAccountConfig {
            server_host: self.server_edit.text.trim().to_string(),
            sip_port: port,
            username: self.user_edit.text.trim().to_string(),
            password: self.pass_edit.text.clone(),
            display_name: self.display_edit.text.trim().to_string(),
            register_enabled: self.cfg.register_enabled,
            auto_answer: self.cfg.auto_answer,
            external_ip: self.external_edit.text.trim().to_string(),
        }
    }

    /// Ensures a SIP engine thread is running and configured with `cfg` (restarts stack only if
    /// account parameters actually changed).
    pub fn ensure_engine(&mut self, cfg: &SipAccountConfig) -> Result<(), String> {
        if self.handle.is_none() {
            self.handle = Some(spawn_sip_engine(cfg.clone())?);
            self.applied_cfg = Some(cfg.clone());
            return Ok(());
        }
        if self.applied_cfg.as_ref() != Some(cfg) {
            if let Some(h) = self.handle.as_ref() {
                h.send(SipCommand::ApplyConfig(cfg.clone()));
            }
            self.applied_cfg = Some(cfg.clone());
        }
        Ok(())
    }

    pub fn mic_exclusive(&self) -> bool {
        self.call.is_busy()
    }
}

fn run_ui_effects(s: &mut State, effects: Vec<CallUiEffect>) {
    for eff in effects {
        match eff {
            CallUiEffect::StartInvite { target } => {
                let t = target;
                if let Some(h) = s.sip.handle.as_ref() {
                    h.send(SipCommand::Call { target: t });
                }
            }
            CallUiEffect::Answer => {
                if let Some(h) = s.sip.handle.as_ref() { h.send(SipCommand::Answer); }
            }
            CallUiEffect::Reject => {
                if let Some(h) = s.sip.handle.as_ref() { h.send(SipCommand::Reject); }
            }
            CallUiEffect::Hangup => {
                if let Some(h) = s.sip.handle.as_ref() { h.send(SipCommand::Hangup); }
            }
            CallUiEffect::ReleaseMedia => {}
        }
    }
}

impl State {
    pub fn sip_open_modal(&mut self) {
        self.pop = Pop::Sip;
    }

    pub fn sip_save_config(&mut self, tx: &mut Tx) {
        let cfg = self.sip.cfg_from_edits();
        save_config_async(cfg.clone());
        self.sip.cfg = cfg.clone();
        self.sip.notice.clear();
        if !cfg.is_configured() {
            self.sip.notice = "请填写 FreeSWITCH 服务器 IP 或域名".to_string();
            self.show_toast("请填写服务器地址", tx);
            return;
        }
        match self.sip.ensure_engine(&cfg) {
            Ok(()) => {
                self.sip.reg_text = "SIP 已启动，准备注册/直拨…".to_string();
                self.show_toast("SIP 账号已保存并连接", tx);
            }
            Err(e) => {
                self.sip.notice = e.clone();
                self.show_toast(&e, tx);
            }
        }
    }

    pub fn sip_disconnect(&mut self, tx: &mut Tx) {
        if let Some(h) = self.sip.handle.take() {
            h.send(SipCommand::Shutdown);
        }
        self.sip.applied_cfg = None;
        self.sip.reg_text = "未连接 SIP 服务器".to_string();
        self.sip.reg_ok = false;
        self.sip.stack_info.clear();
        self.sip.stats.local_rms = 0.0;
        self.sip.stats.remote_rms = 0.0;
        self.sip.meter_local_pct = 0;
        self.sip.meter_remote_pct = 0;
        self.sip.muted = false;
        self.sip.hold = false;
        self.sip.call = SipCallState::Idle;
        self.show_toast("已断开 SIP 连接", tx);
    }

    pub fn sip_dial_target(&mut self, target: String, tx: &mut Tx) {
        self.start_sip_call(target, tx);
        self.sip.p2p_stage = false;
        self.sip.voice_room = None;
        if self.pop != Pop::SipAccount {
            self.pop = Pop::Sip;
        }
    }

    fn start_sip_call(&mut self, target: String, tx: &mut Tx) {
        let target = target.trim().to_string();
        if target.is_empty() {
            self.show_toast("请输入分机号或会议室号", tx);
            return;
        }
        let cfg = self.sip.cfg_from_edits();
        if !cfg.is_configured() && !cfg!(test) {
            self.show_toast("请先在设置里配置 SIP 电话服务", tx);
            self.pop = Pop::SipAccount;
            return;
        }
        if !cfg!(test) {
            save_config_async(cfg.clone());
            self.sip.cfg = cfg.clone();
            if let Err(e) = self.sip.ensure_engine(&cfg) {
                self.show_toast(&e, tx);
                return;
            }
        }
        let prev = self.sip.call.clone();
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::Dial { target: target.clone() });
        if self.sip.call != prev {
            run_ui_effects(self, effs);
            self.sip.muted = false;
            self.sip.hold = false;
            self.sip.deafened = false;
            self.sip.call_started_at = None;
            self.sip.call_elapsed_secs = 0;
            self.sip.hold_menu_open = false;
        }
    }

    /// Joins a Discord voice channel by bridging it to a FreeSWITCH conference/extension target.
    pub fn sip_join_voice_channel(&mut self, ci: usize, tx: &mut Tx) {
        if ci >= self.cur_server().channels.len() {
            return;
        }
        let room = (self.server, ci);
        if self.sip.voice_room == Some(room) && self.sip.call.is_busy() {
            self.voice = Some(room);
            self.voice_ui.room_view = true;
            self.pop = Pop::None;
            return;
        }
        if matches!(self.voice_ui.call, crate::voice::machine::CallState::InRoom { .. } | crate::voice::machine::CallState::MicTest { .. }) {
            self.leave_voice(tx);
        }
        let cid = self.cur_server().channels[ci].id.clone();
        let target = voice_channel_sip_target(&cid);
        self.start_sip_call(target, tx);
        if !self.sip.call.is_busy() {
            // Unconfigured or failed to start: start_sip_call already opened SipAccount settings.
            return;
        }
        self.sip.voice_room = Some(room);
        self.sip.p2p_stage = false;
        self.sip.call_elapsed_secs = 0;
        self.voice = Some(room);
        self.voice_ui.room_view = true;
        self.mic_muted = self.sip.muted;
        self.pop = Pop::None;
        self.drawer = crate::Drawer::None;
    }

    /// Starts a P2P SIP voice call and opens the Discord-style full-screen call stage.
    pub fn sip_start_p2p_call(&mut self, target: String, tx: &mut Tx) {
        self.start_sip_call(target, tx);
        self.sip.voice_room = None;
        self.sip.p2p_stage = self.sip.call.is_busy();
        if self.pop != Pop::SipAccount {
            self.pop = Pop::None;
        }
        self.voice_ui.room_view = false;
    }

    pub fn sip_leave_stage(&mut self, tx: &mut Tx) {
        self.sip_hangup_call(tx);
        self.sip.voice_room = None;
        self.sip.p2p_stage = false;
        self.voice = None;
        self.voice_ui.room_view = false;
    }

    pub fn sip_toggle_deafen(&mut self, _tx: &mut Tx) {
        // Deafen gates both remote playback and mic capture inside media_pump without
        // overwriting the user's manual mute flag, so un-deafening restores mic state.
        self.sip.deafened = !self.sip.deafened;
        self.deafened = self.sip.deafened;
        if self.sip.deafened {
            self.mic_muted = true;
        } else {
            self.mic_muted = self.sip.muted;
        }
        if let Some(h) = self.sip.handle.as_ref() {
            h.send(SipCommand::SetDeafened(self.sip.deafened));
        }
    }

    pub fn sip_toggle_speaker(&mut self, _tx: &mut Tx) {
        self.sip.speaker_on = !self.sip.speaker_on;
        if let Some(h) = self.sip.handle.as_ref() {
            h.send(SipCommand::SetSpeaker(self.sip.speaker_on));
        }
    }

    pub fn sip_answer_call(&mut self, _tx: &mut Tx) {
        let peer = self.sip.call.peer_label();
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::AnswerRequested { peer });
        run_ui_effects(self, effs);
        self.sip.voice_room = None;
        self.sip.p2p_stage = self.sip.call.is_busy();
        self.pop = Pop::None;
        self.voice_ui.room_view = false;
    }

    pub fn sip_reject_call(&mut self, tx: &mut Tx) {
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::RejectRequested);
        run_ui_effects(self, effs);
        self.show_toast("已拒接来电", tx);
    }

    pub fn sip_hangup_call(&mut self, _tx: &mut Tx) {
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::HangupRequested);
        run_ui_effects(self, effs);
        if self.sip.handle.is_none() {
            self.sip.call = SipCallState::Idle;
        }
    }

    pub fn sip_toggle_mute(&mut self, _tx: &mut Tx) {
        self.sip.muted = !self.sip.muted;
        if let Some(h) = self.sip.handle.as_ref() {
            h.send(SipCommand::SetMuted(self.sip.muted));
        }
    }

    pub fn sip_toggle_hold(&mut self, _tx: &mut Tx) {
        self.sip.hold = !self.sip.hold;
        if let Some(h) = self.sip.handle.as_ref() {
            h.send(SipCommand::SetHold(self.sip.hold));
        }
    }

    pub fn sip_pad_key(&mut self, ch: char, tx: &mut Tx) {
        if self.sip.call.is_active_audio() || matches!(self.sip.call, SipCallState::Active { .. }) {
            if let Some(h) = self.sip.handle.as_ref() {
                h.send(SipCommand::SendDtmf(ch));
            }
        } else {
            let mut s = self.sip.target_edit.text.clone();
            if s.chars().count() < 24 {
                s.push(ch);
                self.sip.target_edit.replace_text(s);
            }
        }
        let _ = tx;
    }

    pub fn sip_target_backspace(&mut self) {
        let mut s = self.sip.target_edit.text.clone();
        s.pop();
        self.sip.target_edit.replace_text(s);
    }

    pub fn sip_clear_target(&mut self) {
        self.sip.target_edit.replace_text("");
    }
}

/// Maps a Discord voice channel to a FreeSWITCH target (conference `3000` by default,
/// P2P extension `1001` for the `vc-pair` room so both routing modes are demonstrated).
pub fn voice_channel_sip_target(channel_id: &str) -> String {
    if channel_id == "vc-pair" {
        "1001".to_string()
    } else {
        "3000".to_string()
    }
}

/// Friendly contact/extension label without raw `sip:...@host:port` strings.
pub fn p2p_target_for_channel(_channel_id: &str) -> String {
    "1001".to_string()
}

pub fn friendly_peer_label(raw: &str) -> String {
    let s = raw.trim();
    let user_part = if let Some(idx) = s.find("sip:") {
        let rest = &s[idx + 4..];
        let end = rest.find(['@', ';', '>', ' ', ')']).unwrap_or(rest.len());
        rest[..end].trim()
    } else if let Some((head, _)) = s.split_once(" (") {
        head.trim()
    } else {
        s.trim_matches(|c| c == '<' || c == '>' || c == '"')
    };
    match user_part {
        "9196" => "回声测试".to_string(),
        "3000" => "电话会议室".to_string(),
        "1001" => "分机 1001".to_string(),
        "" => "SIP 联系人".to_string(),
        other => other.to_string(),
    }
}

fn fmt_mm_ss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn meter_pct(rms: f32) -> u8 {
    let v = (rms.max(0.0) * 3.0).sqrt().min(1.0);
    (v * 100.0).round() as u8
}

/// Called from app `poll` on timer/input frames. Returns true only when visible SIP UI changed.
pub fn poll_sip(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    // 1. Non-blocking sandbox config load result.
    if !s.sip.cfg_loaded_once {
        let mut loaded_opt: Option<Option<SipAccountConfig>> = None;
        if let Some(rx) = s.sip.cfg_load_rx.as_ref() {
            match rx.try_recv() {
                Ok(v) => loaded_opt = Some(v),
                Err(mpsc::TryRecvError::Disconnected) => loaded_opt = Some(None),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(found) = loaded_opt {
            s.sip.cfg_loaded_once = true;
            s.sip.cfg_load_rx = None;
            if let Some(cfg) = found {
                s.sip.cfg = cfg;
                s.sip.sync_edits_from_cfg();
                changed = true;
                // Auto-register saved account on launch so incoming calls reach this device.
                if s.sip.cfg.is_configured() {
                    let cfg_now = s.sip.cfg.clone();
                    if let Err(e) = s.sip.ensure_engine(&cfg_now) {
                        s.sip.notice = e;
                    }
                }
            }
        }
    }

    // 2. Drain engine events without holding borrows across toast calls.
    let mut evs = Vec::new();
    if let Some(h) = s.sip.handle.as_mut() {
        while let Some(ev) = h.try_event() {
            evs.push(ev);
        }
    }
    for ev in evs {
        match ev {
            SipEvent::StackStarted { local_ip, local_port } => {
                s.sip.stack_info = format!("本地 SIP {local_ip}:{local_port} · 对称 RTP 已启用");
                changed = true;
            }
            SipEvent::StackError(e) => {
                s.sip.notice = e;
                changed = true;
            }
            SipEvent::Notice(msg) => {
                s.show_toast(&msg, tx);
            }
            SipEvent::RegisterState { state_text, registered } => {
                if s.sip.reg_text != state_text || s.sip.reg_ok != registered {
                    s.sip.reg_text = state_text;
                    s.sip.reg_ok = registered;
                    changed = true;
                }
            }
            SipEvent::Incoming { from_uri, from_display } => {
                let prev = s.sip.call.clone();
                let caller = friendly_peer_label(if from_display.trim().is_empty() { &from_uri } else { &from_display });
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::Incoming { from_uri, from_display });
                if s.sip.call != prev {
                    s.sip.call_started_at = None;
                    s.sip.call_elapsed_secs = 0;
                    s.sip.voice_room = None;
                    s.sip.p2p_stage = false;
                    run_ui_effects(s, effs);
                    post_incoming_notification(&caller);
                    changed = true;
                } else {
                    // Busy: engine already replies 486 Busy Here for extra INVITEs.
                }
            }
            SipEvent::CallRinging { peer } => {
                let prev = s.sip.call.clone();
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::OutgoingRinging { peer });
                let _ = effs;
                changed |= s.sip.call != prev;
            }
            SipEvent::CallEarlyMedia { peer } => {
                let prev = s.sip.call.clone();
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::OutgoingEarlyMedia { peer });
                let _ = effs;
                changed |= s.sip.call != prev;
            }
            SipEvent::CallAnswered { peer, outgoing } => {
                let prev = s.sip.call.clone();
                let effs = if outgoing {
                    step_call_ui(&mut s.sip.call, CallUiEvent::OutgoingAnswered { peer })
                } else {
                    step_call_ui(&mut s.sip.call, CallUiEvent::IncomingAnswered { peer })
                };
                let _ = effs;
                if s.sip.call != prev {
                    if s.sip.call_started_at.is_none() {
                        s.sip.call_started_at = Some(now);
                    }
                    changed = true;
                }
            }
            SipEvent::CallEnded { reason } => {
                let was_answered = s.sip.call_started_at.is_some();
                let dur = s.sip.call_elapsed_secs;
                let prev = s.sip.call.clone();
                let peer_friendly = friendly_peer_label(&prev.peer_label());
                let outgoing = matches!(prev, SipCallState::Dialing { .. } | SipCallState::RingingOut { .. } | SipCallState::Active { outgoing: true, .. });
                let voice_room = s.sip.voice_room;
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::Ended { reason: reason.clone(), now });
                run_ui_effects(s, effs);
                s.sip.call_started_at = None;
                s.sip.muted = false;
                s.sip.hold = false;
                s.sip.deafened = false;
                s.sip.speaker_on = true;
                s.sip.voice_room = None;
                s.sip.p2p_stage = false;
                s.sip.hold_menu_open = false;
                s.mic_muted = false;
                s.deafened = false;
                if voice_room.is_some() {
                    s.voice = None;
                    s.voice_ui.room_view = false;
                }
                let _ = voice_room;
                push_local_call_record(s, was_answered, dur, &peer_friendly, outgoing, &reason);
                if s.pop == Pop::Sip {
                    s.pop = Pop::None;
                }
                if s.sip.call != prev { changed = true; }
            }
            SipEvent::Stats(st) => {
                s.sip.stats = st;
            }
            SipEvent::Dtmf(ch) => {
                s.sip.last_dtmf = Some(ch);
                s.show_toast(&format!("收到按键 {ch}"), tx);
                changed = true;
            }
        }
    }

    // 3. Meters & active call timer quantization (only report visible changes).
    let active_meter = s.sip.call.is_active_audio();
    let mp_local = if s.sip.muted || s.sip.hold || s.sip.deafened || !active_meter { 0 } else { meter_pct(s.sip.stats.local_rms) };
    let mp_remote = if s.sip.deafened || !active_meter { 0 } else { meter_pct(s.sip.stats.remote_rms) };
    if s.sip.meter_local_pct != mp_local || s.sip.meter_remote_pct != mp_remote {
        s.sip.meter_local_pct = mp_local;
        s.sip.meter_remote_pct = mp_remote;
        changed = true;
    }
    if let Some(start) = s.sip.call_started_at {
        if matches!(s.sip.call, SipCallState::Active { early_media_only, .. } if !early_media_only) {
            let el = (now - start).max(0.0) as u64;
            if el != s.sip.call_elapsed_secs {
                s.sip.call_elapsed_secs = el;
                changed = true;
            }
        }
    }

    let should_ring = matches!(s.sip.call, SipCallState::IncomingRinging { .. });
    if should_ring != s.sip.ringing_active {
        s.sip.ringing_active = should_ring;
        ringtone::set_ringing(should_ring);
        changed = true;
    }

    if let SipCallState::Failed { at, .. } = s.sip.call {
        if now - at >= 5.0 {
            let effs = step_call_ui(&mut s.sip.call, CallUiEvent::DismissBanner);
            run_ui_effects(s, effs);
            changed = true;
        }
    }

    if s.sip.call.is_busy() {
        let want_m = s.sip.muted || s.sip.deafened;
        if s.mic_muted != want_m {
            s.mic_muted = want_m;
            changed = true;
        }
    }

    // Poll worker channel while SIP stack alive; host never parks indefinitely on an active stack.
    if s.sip.handle.is_some() {
        tx.wake_at(now + if s.sip.call.is_active_audio() { 0.1 } else { 0.25 });
    }
    changed
}

fn post_incoming_notification(caller_label: &str) {
    if cfg!(test) {
        return;
    }
    let body = format!("{caller_label} 邀请你语音通话（点击打开接听）");
    let _ = std::thread::Builder::new()
        .name("runcord-sip-notify".to_string())
        .stack_size(512 * 1024)
        .spawn(move || {
            rune_notify::post(
                &rune_notify::Notification::new("rune-cord-sip-call", "📞 SIP 来电")
                    .body(body)
                    .group("sip-call")
                    .sound(false)
                    .info("url", "rune://sip"),
            );
        });
}

fn push_local_call_record(
    s: &mut State,
    answered: bool,
    dur: u64,
    peer: &str,
    outgoing: bool,
    reason: &str,
) {
    let (srv_idx, ci) = (s.server, s.active_channel_idx());
    if srv_idx >= s.servers.len() || ci >= s.servers[srv_idx].channels.len() {
        return;
    }
    let body = if answered {
        format!("📞 本地通话记录 · {} · 通话时长 {}", peer, fmt_mm_ss(dur))
    } else if reason == "已拒接来电" {
        format!("📞 本地通话记录 · 已拒接 {} 的来电", peer)
    } else if outgoing {
        format!("📞 本地通话记录 · 呼叫 {} 未接通（{}）", peer, reason)
    } else {
        format!("📞 本地通话记录 · 未接听 {} 的来电（{}）", peer, reason)
    };
    let next_id = s.next_message_id_for_local();
    s.servers[srv_idx].channels[ci].msgs.push(crate::Message {
        id: next_id,
        author: crate::ME,
        time: "刚刚".to_string(),
        body,
        reply_to: None,
        attachment: None,
        reactions: Vec::new(),
        highlight: false,
        pinned: false,
    });
}
