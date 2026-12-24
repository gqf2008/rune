//! `rsipstack` SIP controller runtime, thread handle and top-level actor loop.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rsipstack::dialog::dialog::{DialogState, DialogStateReceiver, DialogStateSender};
use rsipstack::dialog::dialog_layer::DialogLayer;
use rsipstack::dialog::invite_dialog::InviteDialog;
use rsipstack::transaction::Transaction;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::config::SipAccountConfig;
use super::media_pump::{
    MediaCmd, MediaConfig, MediaNotice, MediaSessionHandle, MediaStatsSnapshot,
    start_media_with_sockets,
};
use super::sdp_rtp::RemoteMedia;
use crate::voice::engine::log_event;
use super::call_flow::{build_stack, handle_command, handle_dialog_state, handle_inbox_transaction, handle_invite_done};


#[derive(Clone, Debug)]
pub enum SipCommand {
    ApplyConfig(SipAccountConfig),
    Call { target: String },
    Answer,
    Reject,
    Hangup,
    SetMuted(bool),
    SetHold(bool),
    SetDeafened(bool),
    SetSpeaker(bool),
    SendDtmf(char),
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum SipEvent {
    StackStarted { local_ip: String, local_port: u16 },
    StackError(String),
    Notice(String),
    RegisterState { state_text: String, registered: bool },
    Incoming { from_uri: String, from_display: String },
    CallRinging { peer: String },
    CallEarlyMedia { peer: String },
    CallAnswered { peer: String, outgoing: bool },
    CallEnded { reason: String },
    Stats(MediaStatsSnapshot),
    Dtmf(char),
}

pub struct SipEngineHandle {
    pub cmd_tx: mpsc::UnboundedSender<SipCommand>,
    pub event_rx: mpsc::UnboundedReceiver<SipEvent>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl SipEngineHandle {
    pub fn send(&self, cmd: SipCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_event(&mut self) -> Option<SipEvent> {
        self.event_rx.try_recv().ok()
    }
}

impl Drop for SipEngineHandle {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(SipCommand::Shutdown);
        if let Some(j) = self.join.take() {
            // Bound UI drop cost: worker exits promptly on cancel tokens.
            let _ = j.join();
        }
    }
}

pub fn spawn_sip_engine(cfg: SipAccountConfig) -> Result<SipEngineHandle, String> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let join = std::thread::Builder::new()
        .name("rune-cord-sip".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = event_tx.send(SipEvent::StackError(format!("tokio runtime 创建失败：{e}")));
                    return;
                }
            };
            rt.block_on(controller_loop(cfg, cmd_rx, event_tx));
        })
        .map_err(|e| format!("SIP 线程启动失败：{e}"))?;
    Ok(SipEngineHandle { cmd_tx, event_rx, join: Some(join) })
}

pub(crate) enum RegNotice {
    State { text: String, registered: bool },
    Registered { pub_hp: Option<String>, pub_ip: Option<IpAddr> },
}

pub(crate) struct StackRuntime {
    pub(crate) token: CancellationToken,
    pub(crate) endpoint: Arc<rsipstack::transaction::Endpoint>,
    pub(crate) dialog_layer: Arc<DialogLayer>,
    pub(crate) state_sender: DialogStateSender,
    pub(crate) state_rx: DialogStateReceiver,
    pub(crate) inbox_rx: mpsc::UnboundedReceiver<Transaction>,
    pub(crate) reg_notice_rx: mpsc::UnboundedReceiver<RegNotice>,
    pub(crate) outcome_rx: mpsc::UnboundedReceiver<InviteDone>,
    pub(crate) media_notice_rx: mpsc::UnboundedReceiver<MediaNotice>,
    pub(crate) media_notice_tx: mpsc::UnboundedSender<MediaNotice>,
    pub(crate) invite_outcome_tx: mpsc::UnboundedSender<InviteDone>,
    pub(crate) public_hp: Option<String>,
    pub(crate) public_ip: Option<IpAddr>,
    pub(crate) local_ip: IpAddr,
    pub(crate) local_sip_port: u16,
    pub(crate) server_addr: SocketAddr,
}

pub(crate) struct InviteDone {
    pub(crate) id: rsipstack::dialog::DialogId,
    pub(crate) ok: bool,
    pub(crate) status_text: String,
    pub(crate) sdp: String,
}

pub(crate) struct CurrentCall {
    pub(crate) id: rsipstack::dialog::DialogId,
    pub(crate) dialog: InviteDialog,
    pub(crate) peer: String,
    pub(crate) outgoing: bool,
    pub(crate) answered: bool,
    pub(crate) early_media_sent: bool,
    pub(crate) offer_remote: Option<RemoteMedia>,
    pub(crate) remote: Option<RemoteMedia>,
    pub(crate) rtp_local_port: u16,
    pub(crate) media: Option<MediaSessionHandle>,
    pub(crate) media_cancel: Option<CancellationToken>,
    pub(crate) media_pair: Option<super::media_pump::RtpSocketPair>,
    pub(crate) muted: bool,
    pub(crate) hold: bool,
    pub(crate) deafened: bool,
    pub(crate) speaker_on: bool,
}

impl CurrentCall {
    pub(crate) fn start_media(&mut self, remote: RemoteMedia, ssrc: u32, stack_token: &CancellationToken, notice_tx: &mpsc::UnboundedSender<MediaNotice>) {
        if self.media.is_some() {
            if let Some(m) = &self.media {
                m.cmd_tx.send(MediaCmd::UpdateRemote(remote)).ok();
            }
            return;
        }
        self.remote = Some(remote);
        if let Some(pair) = self.media_pair.take() {
            let cancel = stack_token.child_token();
            let mcfg = MediaConfig {
                sip_peer_ip: remote.ip,
                remote,
                muted: self.muted,
                hold: self.hold,
                deafened: self.deafened,
                speaker_on: self.speaker_on,
                allow_any_source_ip: true,
                ssrc,
            };
            let h = start_media_with_sockets(mcfg, pair, cancel.clone(), notice_tx.clone());
            self.media_cancel = Some(cancel);
            self.media = Some(h);
        }
    }

    pub(crate) fn stop_media(&mut self) {
        if let Some(c) = self.media_cancel.take() {
            c.cancel();
        }
        if let Some(m) = self.media.take() {
            m.stop();
        }
    }
}

pub(crate) enum Step {
    Cmd(Option<SipCommand>),
    Tick,
    State(Option<DialogState>),
    Inbox(Option<Transaction>),
    Reg(Option<RegNotice>),
    Outcome(Option<InviteDone>),
    Media(Option<MediaNotice>),
}

pub(crate) async fn controller_loop(
    initial_cfg: SipAccountConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<SipCommand>,
    event_tx: mpsc::UnboundedSender<SipEvent>,
) {
    let mut stack: Option<(SipAccountConfig, StackRuntime)> = None;
    let mut call: Option<CurrentCall> = None;
    if initial_cfg.is_configured() {
        match build_stack(&initial_cfg, &event_tx).await {
            Ok(rt) => stack = Some((initial_cfg, rt)),
            Err(e) => { let _ = event_tx.send(SipEvent::StackError(e)); }
        }
    }

    let mut housekeeping = tokio::time::interval(Duration::from_millis(500));
    loop {
        if stack.is_none() {
            match cmd_rx.recv().await {
                Some(SipCommand::ApplyConfig(nc)) => {
                    match build_stack(&nc, &event_tx).await {
                        Ok(rt) => stack = Some((nc, rt)),
                        Err(e) => { let _ = event_tx.send(SipEvent::StackError(e)); }
                    }
                }
                Some(SipCommand::Shutdown) | None => return,
                Some(_) => { let _ = event_tx.send(SipEvent::Notice("请先填写服务器地址并保存连接".to_string())); }
            }
            continue;
        }

        let step = {
            let (_, rt) = stack.as_mut().unwrap();
            tokio::select! {
                c = cmd_rx.recv() => Step::Cmd(c),
                _ = housekeeping.tick() => Step::Tick,
                s = rt.state_rx.recv() => Step::State(s),
                i = rt.inbox_rx.recv() => Step::Inbox(i),
                r = rt.reg_notice_rx.recv() => Step::Reg(r),
                o = rt.outcome_rx.recv() => Step::Outcome(o),
                m = rt.media_notice_rx.recv() => Step::Media(m),
            }
        };

        match step {
            Step::Cmd(Some(SipCommand::Shutdown)) | Step::Cmd(None) => {
                if let Some(mut c) = call.take() { c.stop_media(); }
                if let Some((_, rt)) = stack.take() { teardown_stack(rt).await; }
                return;
            }
            Step::Cmd(Some(SipCommand::ApplyConfig(nc))) => {
                if let Some(mut c) = call.take() {
                    c.stop_media();
                    let _ = c.dialog.hangup().await;
                }
                let changed = stack.as_ref().map(|(cfg, _)| *cfg != nc).unwrap_or(true);
                if changed {
                    if let Some((_, rt)) = stack.take() { teardown_stack(rt).await; }
                    match build_stack(&nc, &event_tx).await {
                        Ok(rt) => stack = Some((nc, rt)),
                        Err(e) => { let _ = event_tx.send(SipEvent::StackError(e)); }
                    }
                }
            }
            Step::Cmd(Some(cmd)) => {
                if let Some((cfg, rt)) = stack.as_mut() {
                    handle_command(cmd, cfg, rt, &mut call, &event_tx).await;
                }
            }
            Step::Tick => {}
            Step::State(Some(ev)) => {
                if let Some((cfg, rt)) = stack.as_mut() {
                    handle_dialog_state(ev, cfg, rt, &mut call, &event_tx).await;
                }
            }
            Step::State(None) => {
                if let Some((_, rt)) = stack.take() { teardown_stack(rt).await; }
                call = None;
            }
            Step::Inbox(Some(tx)) => {
                if let Some((cfg, rt)) = stack.as_mut() {
                    handle_inbox_transaction(tx, cfg, rt, &call, &event_tx);
                }
            }
            Step::Inbox(None) => {}
            Step::Reg(Some(RegNotice::State { text, registered })) => {
                let _ = event_tx.send(SipEvent::RegisterState { state_text: text, registered });
            }
            Step::Reg(Some(RegNotice::Registered { pub_hp, pub_ip, .. })) => {
                if let Some((_, rt)) = stack.as_mut() {
                    if pub_hp.is_some() { rt.public_hp = pub_hp; }
                    if pub_ip.is_some() { rt.public_ip = pub_ip; }
                }
            }
            Step::Reg(None) => {}
            Step::Outcome(Some(done)) => {
                if let Some((_, rt)) = stack.as_mut() {
                    handle_invite_done(done, rt, &mut call, &event_tx).await;
                }
            }
            Step::Outcome(None) => {}
            Step::Media(Some(MediaNotice::Stats(s))) => {
                if call.as_ref().map(|c| c.media.is_some()).unwrap_or(false) {
                    let _ = event_tx.send(SipEvent::Stats(s));
                }
            }
            Step::Media(Some(MediaNotice::Dtmf(ch))) => { let _ = event_tx.send(SipEvent::Dtmf(ch)); }
            Step::Media(_) => {}
        }
    }
}

pub(crate) fn resolve_server(host: &str, port: u16) -> Result<SocketAddr, String> {
    let h = host.trim();
    if h.is_empty() {
        return Err("请先填写 FreeSWITCH 服务器 IP 或域名".to_string());
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    (h, port)
        .to_socket_addrs()
        .map_err(|e| format!("解析服务器域名 {h} 失败：{e}"))?
        .next()
        .ok_or_else(|| format!("域名 {h} 未解析到地址"))
}

pub(crate) fn discover_local_ip(server: SocketAddr) -> IpAddr {
    if let Ok(s) = std::net::UdpSocket::bind(SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 0)) {
        if s.connect(server).is_ok() {
            if let Ok(a) = s.local_addr() { return a.ip(); }
        }
    }
    IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)
}

pub(crate) fn sdp_ip_for(rt: &StackRuntime, cfg: &SipAccountConfig) -> IpAddr {
    if let Ok(ip) = cfg.external_ip.trim().parse::<IpAddr>() { return ip; }
    rt.public_ip.unwrap_or(rt.local_ip)
}

pub(crate) async fn teardown_stack(rt: StackRuntime) {
    rt.token.cancel();
    // Give detached serve_loop / keepalive tasks a moment to drop socket handles before a new bind.
    tokio::time::sleep(Duration::from_millis(150)).await;
    drop(rt.endpoint);
}

pub(crate) fn end_current_call(call: &mut Option<CurrentCall>, reason: String, event_tx: &mpsc::UnboundedSender<SipEvent>) {
    log_event(&format!("end_current_call reason={reason}"));
    if let Some(mut c) = call.take() {
        c.stop_media();
        let _ = event_tx.send(SipEvent::CallEnded { reason });
    }
}

