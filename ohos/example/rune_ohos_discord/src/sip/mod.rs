//! FreeSWITCH SIP voice (point-to-point calls, conferences, echo test, incoming calls) and
//! symmetric RTP media for RuneCord. All sockets/transactions run on a dedicated worker thread;
//! UI only exchanges non-blocking commands/events and renders explicit state machines.

pub mod config;
pub mod engine;
pub mod g711;
pub mod machine;
pub mod media_pump;
pub mod sdp_rtp;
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
        let target = target.trim().to_string();
        if target.is_empty() {
            self.show_toast("请输入分机号或会议室号", tx);
            return;
        }
        let cfg = self.sip.cfg_from_edits();
        if !cfg.is_configured() {
            self.show_toast("请先填写 FreeSWITCH 服务器地址", tx);
            self.pop = Pop::Sip;
            return;
        }
        save_config_async(cfg.clone());
        self.sip.cfg = cfg.clone();
        if let Err(e) = self.sip.ensure_engine(&cfg) {
            self.show_toast(&e, tx);
            return;
        }
        let prev = self.sip.call.clone();
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::Dial { target: target.clone() });
        if self.sip.call != prev {
            run_ui_effects(self, effs);
            self.sip.muted = false;
            self.sip.hold = false;
            self.sip.call_started_at = None;
            self.sip.call_elapsed_secs = 0;
        }
        self.pop = Pop::Sip;
    }

    pub fn sip_answer_call(&mut self, _tx: &mut Tx) {
        let peer = self.sip.call.peer_label();
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::AnswerRequested { peer });
        run_ui_effects(self, effs);
        self.pop = Pop::Sip;
    }

    pub fn sip_reject_call(&mut self, tx: &mut Tx) {
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::RejectRequested);
        run_ui_effects(self, effs);
        self.show_toast("已拒接来电", tx);
    }

    pub fn sip_hangup_call(&mut self, _tx: &mut Tx) {
        let effs = step_call_ui(&mut self.sip.call, CallUiEvent::HangupRequested);
        run_ui_effects(self, effs);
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
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::Incoming { from_uri, from_display });
                if s.sip.call != prev {
                    s.sip.call_started_at = None;
                    s.sip.call_elapsed_secs = 0;
                    run_ui_effects(s, effs);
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
                s.sip.call_started_at = None;
                let prev = s.sip.call.clone();
                let effs = step_call_ui(&mut s.sip.call, CallUiEvent::Ended { reason, now });
                run_ui_effects(s, effs);
                s.sip.muted = false;
                s.sip.hold = false;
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
    let mp_local = if s.sip.muted || s.sip.hold || !active_meter { 0 } else { meter_pct(s.sip.stats.local_rms) };
    let mp_remote = if !active_meter { 0 } else { meter_pct(s.sip.stats.remote_rms) };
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

    if let SipCallState::Failed { at, .. } = s.sip.call {
        if now - at >= 5.0 {
            let effs = step_call_ui(&mut s.sip.call, CallUiEvent::DismissBanner);
            run_ui_effects(s, effs);
            changed = true;
        }
    }

    // Poll worker channel while SIP stack alive; host never parks indefinitely on an active stack.
    if s.sip.handle.is_some() {
        tx.wake_at(now + 0.25);
    }
    changed
}
