//! SIP call/dialog lifecycle handlers driven by `rsipstack` events and UI commands.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use rsipstack::dialog::authenticate::Credential;
use rsipstack::dialog::dialog::{Dialog, DialogState};
use rsipstack::dialog::dialog_layer::DialogLayer;
use rsipstack::dialog::registration::backoff_interval;
use rsipstack::dialog::invitation::InviteOption;
use rsipstack::dialog::registration::Registration;
use rsipstack::sip as rsip;
use rsipstack::sip::prelude::HeadersExt;
use rsipstack::sip::headers::untyped::ToTypedHeader;
use rsipstack::transaction::Transaction;
use rsipstack::transport::{SipAddr, TransportLayer, udp::UdpConnection};
use rsipstack::EndpointBuilder;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::config::SipAccountConfig;
use super::engine::{
    CurrentCall, InviteDone, RegNotice, SipCommand, SipEvent, StackRuntime, discover_local_ip,
    end_current_call, resolve_server, sdp_ip_for,
};
use super::media_pump::prepare_rtp_sockets;
use super::sdp_rtp::{build_answer_sdp, build_offer_sdp, parse_answer_sdp};
use crate::voice::engine::log_event;

fn make_contact_uri(cfg: &SipAccountConfig, local_addr: &rsipstack::transport::SipAddr, public_hp: Option<&str>) -> Result<rsip::Uri, String> {
    let user = if cfg.username.trim().is_empty() { "rune" } else { cfg.username.trim() };
    let local_port = local_addr.addr.port.map(|p| p.to_string()).unwrap_or_else(|| "5060".to_string());
    let hp = if let Some(p) = public_hp {
        p.to_string()
    } else if let Ok(ext_ip) = cfg.external_ip.trim().parse::<IpAddr>() {
        format!("{ext_ip}:{local_port}")
    } else {
        local_addr.addr.to_string()
    };
    let s = if public_hp.is_some() || cfg.external_ip.trim().parse::<IpAddr>().is_ok() {
        format!("sip:{user}@{hp};transport=udp")
    } else {
        format!("sip:{user}@{hp}")
    };
    s.clone().try_into().map_err(|e| format!("Contact URI 无效 {s}: {e:?}"))
}

pub(crate) async fn build_stack(cfg: &SipAccountConfig, event_tx: &mpsc::UnboundedSender<SipEvent>) -> Result<StackRuntime, String> {
    let server_addr = resolve_server(&cfg.server_host, cfg.sip_port)?;
    let local_ip = discover_local_ip(server_addr);
    let token = CancellationToken::new();
    let transport_layer = TransportLayer::new(token.clone());
    let conn = UdpConnection::create_connection(SocketAddr::new(local_ip, 0), None, Some(token.child_token()))
        .await
        .map_err(|e| format!("绑定 SIP UDP 失败：{e}"))?;
    let local_sip_port = conn.get_addr().addr.port.map(|p| p.to_string().parse::<u16>().unwrap_or(5060)).unwrap_or(5060);
    let ka_conn = conn.clone();
    transport_layer.add_transport(conn.into());

    let endpoint = Arc::new(EndpointBuilder::new().with_cancel_token(token.clone()).with_transport_layer(transport_layer).build());
    let ep_serve = endpoint.clone();
    tokio::spawn(async move { ep_serve.serve().await });

    // RFC 5626 CRLF NAT keepalive every 25s on the SIP socket so NAT pinholes stay open for inbound calls.
    {
        let ka_target = SipAddr {
            r#type: Some(rsip::Transport::Udp),
            addr: server_addr.into(),
        };
        let ka_token = token.child_token();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_secs(25));
            iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = ka_token.cancelled() => break,
                    _ = iv.tick() => {
                        if ka_conn.send_raw(b"\r\n\r\n", &ka_target).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }

    let mut incoming = endpoint.incoming_transactions().map_err(|e| format!("获取 SIP 接收通道失败：{e}"))?;
    let (inbox_tx, inbox_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(tx) = incoming.recv().await {
            if inbox_tx.send(tx).is_err() { break; }
        }
    });

    let dialog_layer = Arc::new(DialogLayer::new(endpoint.inner.clone()));
    let (state_sender, state_rx) = dialog_layer.new_dialog_state_channel();
    let (reg_tx, reg_notice_rx) = mpsc::unbounded_channel();
    let (outcome_tx, outcome_rx) = mpsc::unbounded_channel();
    let (media_notice_tx, media_notice_rx) = mpsc::unbounded_channel();

    let _ = event_tx.send(SipEvent::StackStarted { local_ip: local_ip.to_string(), local_port: local_sip_port });
    log_event(&format!("SIP stack started local={local_ip} sip_port={local_sip_port} server={server_addr}"));

    if cfg.register_enabled && !cfg.username.trim().is_empty() {
        let ep_inner = endpoint.inner.clone();
        let server_uri: rsip::Uri = cfg.server_uri().try_into().map_err(|e| format!("服务器 URI 无效：{e:?}"))?;
        let credential = Credential {
            username: cfg.username.trim().to_string(),
            password: cfg.password.clone(),
            realm: None,
            auth_username: None,
        };
        let reg_token = token.child_token();
        tokio::spawn(async move {
            let mut reg = Registration::new(ep_inner, Some(credential));
            let mut failures = 0u32;
            loop {
                let _ = reg_tx.send(RegNotice::State { text: "正在注册分机…".to_string(), registered: false });
                tokio::select! {
                    _ = reg_token.cancelled() => break,
                    r = reg.register(server_uri.clone(), Some(300)) => {
                        match r {
                            Ok(resp) if resp.status_code == rsip::StatusCode::OK => {
                                failures = 0;
                                let exp = reg.expires().max(60);
                                let hp = reg.discovered_public_address().map(|h| h.to_string());
                                let pip = reg.discovered_public_address().and_then(|h| h.host.to_string().parse::<IpAddr>().ok());
                                let _ = reg_tx.send(RegNotice::State { text: format!("已注册（{}秒续约）", exp), registered: true });
                                let _ = reg_tx.send(RegNotice::Registered { pub_hp: hp, pub_ip: pip });
                                tokio::select! {
                                    _ = reg_token.cancelled() => break,
                                    _ = tokio::time::sleep(Duration::from_secs((exp / 2).max(20) as u64)) => {}
                                }
                            }
                            Ok(resp) => {
                                failures += 1;
                                let code = resp.status_code.to_string();
                                let _ = reg_tx.send(RegNotice::State { text: format!("注册失败：{code}"), registered: false });
                                let wait = backoff_interval(failures);
                                tokio::select! { _ = reg_token.cancelled() => break, _ = tokio::time::sleep(wait) => {} }
                            }
                            Err(e) => {
                                failures += 1;
                                let msg = format!("{e}");
                                let safe = msg.chars().take(80).collect::<String>();
                                let _ = reg_tx.send(RegNotice::State { text: format!("注册错误：{safe}"), registered: false });
                                let wait = backoff_interval(failures);
                                tokio::select! { _ = reg_token.cancelled() => break, _ = tokio::time::sleep(wait) => {} }
                            }
                        }
                    }
                }
            }
        });
    } else {
        let _ = reg_tx.send(RegNotice::State { text: "免注册直拨模式".to_string(), registered: false });
    }

    Ok(StackRuntime {
        token,
        endpoint,
        dialog_layer,
        state_sender,
        state_rx,
        inbox_rx,
        reg_notice_rx,
        outcome_rx,
        media_notice_rx,
        media_notice_tx,
        invite_outcome_tx: outcome_tx,
        public_hp: None,
        public_ip: None,
        local_ip,
        local_sip_port,
        server_addr,
    })
}

pub(crate) async fn handle_command(
    cmd: SipCommand,
    cfg: &SipAccountConfig,
    rt: &mut StackRuntime,
    call: &mut Option<CurrentCall>,
    event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    match cmd {
        SipCommand::Call { target } => {
            if call.is_some() {
                let _ = event_tx.send(SipEvent::Notice("已有通话进行中，请先挂断".to_string()));
                return;
            }
            if target.trim().is_empty() {
                let _ = event_tx.send(SipEvent::Notice("请输入要拨打的分机号或会议室号".to_string()));
                return;
            }
            start_outgoing_call(&target, cfg, rt, call, event_tx).await;
        }
        SipCommand::Answer => {
            if let Some(c) = call.as_mut() {
                if !c.outgoing && !c.answered {
                    answer_current_call(c, cfg, rt, event_tx);
                }
            }
        }
        SipCommand::Reject => {
            if let Some(c) = call.as_mut() {
                if !c.outgoing && !c.answered {
                    let _ = c.dialog.reject(Some(rsip::StatusCode::Decline), Some("Decline".to_string()));
                    end_current_call(call, "已拒接来电".to_string(), event_tx);
                }
            }
        }
        SipCommand::Hangup => {
            log_event("SIP engine received SipCommand::Hangup");
            if let Some(cur) = call.as_mut() {
                cur.stop_media();
                let label = if cur.answered {
                    "本端挂断"
                } else if cur.outgoing {
                    "已取消呼叫"
                } else {
                    "已拒接来电"
                };
                if !cur.outgoing && !cur.answered {
                    let _ = cur.dialog.reject(Some(rsip::StatusCode::Decline), None);
                } else {
                    let _ = cur.dialog.hangup().await;
                }
                // rsipstack completes UAC BYE/CANCEL in its transaction layer without always emitting
                // DialogState::Terminated; media is already stopped, so end the UI call right away.
                end_current_call(call, label.to_string(), event_tx);
            }
        }
        SipCommand::SetMuted(m) => {
            if let Some(c) = call.as_mut() {
                c.muted = m;
                if let Some(mh) = &c.media { mh.set_muted(m); }
            }
        }
        SipCommand::SetHold(h) => {
            if let Some(c) = call.as_mut() {
                c.hold = h;
                if let Some(mh) = &c.media { mh.set_hold(h); }
            }
        }
        SipCommand::SetDeafened(d) => {
            if let Some(c) = call.as_mut() {
                c.deafened = d;
                if let Some(mh) = &c.media { mh.set_deafened(d); }
            }
        }
        SipCommand::SetSpeaker(on) => {
            if let Some(c) = call.as_mut() {
                c.speaker_on = on;
                if let Some(mh) = &c.media { mh.set_speaker_route(on); }
            }
        }
        SipCommand::SendDtmf(ch) => {
            if let Some(c) = call.as_ref() {
                if let Some(mh) = &c.media { mh.send_dtmf(ch); }
            }
        }
        SipCommand::ApplyConfig(_) | SipCommand::Shutdown => {}
    }
}

async fn start_outgoing_call(
    target: &str,
    cfg: &SipAccountConfig,
    rt: &mut StackRuntime,
    call: &mut Option<CurrentCall>,
    event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    let callee_uri: rsip::Uri = match cfg.dial_uri(target).try_into() {
        Ok(u) => u,
        Err(e) => {
            let _ = event_tx.send(SipEvent::Notice(format!("被叫地址无效：{e:?}")));
            return;
        }
    };
    let pair = match prepare_rtp_sockets(rt.local_ip) {
        Ok(p) => p,
        Err(e) => {
            let _ = event_tx.send(SipEvent::Notice(e));
            return;
        }
    };
    let sdp_ip = sdp_ip_for(rt, cfg);
    let offer = build_offer_sdp(sdp_ip, pair.local.port(), false);
    let local_addr = SipAddr {
        r#type: Some(rsip::Transport::Udp),
        addr: SocketAddr::new(rt.local_ip, rt.local_sip_port).into(),
    };
    let contact = match make_contact_uri(cfg, &local_addr, rt.public_hp.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            let _ = event_tx.send(SipEvent::Notice(e));
            return;
        }
    };
    let caller_user = if cfg.username.trim().is_empty() { "rune" } else { cfg.username.trim() };
    let caller_str = format!("sip:{caller_user}@{}:{}", cfg.server_host.trim(), cfg.sip_port);
    let Ok(caller) = caller_str.try_into() else {
        let _ = event_tx.send(SipEvent::Notice("主叫 URI 构造失败".to_string()));
        return;
    };
    let opt = InviteOption {
        caller_display_name: if cfg.display_name.trim().is_empty() { None } else { Some(cfg.display_name.trim().to_string()) },
        caller,
        callee: callee_uri,
        destination: Some(SipAddr { r#type: Some(rsip::Transport::Udp), addr: rt.server_addr.into() }),
        contact,
        credential: Some(Credential {
            username: if cfg.username.trim().is_empty() { caller_user.to_string() } else { cfg.username.trim().to_string() },
            password: cfg.password.clone(),
            realm: None,
            auth_username: None,
        }),
        offer: Some(offer.into_bytes()),
        support_prack: true,
        ..Default::default()
    };

    let peer_label = target.trim().to_string();
    let (dialog, join_handle) = match rt.dialog_layer.do_invite_async(opt, rt.state_sender.clone()) {
        Ok(v) => v,
        Err(e) => {
            let _ = event_tx.send(SipEvent::Notice(format!("发起呼叫失败：{e}")));
            return;
        }
    };
    let id = dialog.id();
    let cur_id = id.clone();
    let done_tx = rt.invite_outcome_tx.clone();
    tokio::spawn(async move {
        let out = join_handle.await;
        let done = match out {
            Ok(Ok((_new_id, Some(resp)))) => {
                let ok = resp.status_code == rsip::StatusCode::OK;
                let status_text = resp.status_code.to_string();
                let sdp = String::from_utf8_lossy(resp.body()).to_string();
                InviteDone { id, ok, status_text, sdp }
            }
            Ok(Ok((_id, None))) => InviteDone { id, ok: false, status_text: "无应答".to_string(), sdp: String::new() },
            Ok(Err(e)) => InviteDone { id, ok: false, status_text: format!("呼叫失败：{e}"), sdp: String::new() },
            Err(_) => InviteDone { id, ok: false, status_text: "呼叫任务中断".to_string(), sdp: String::new() },
        };
        let _ = done_tx.send(done);
    });

    let cur = CurrentCall {
        id: cur_id,
        dialog,
        peer: peer_label,
        outgoing: true,
        answered: false,
        early_media_sent: false,
        offer_remote: None,
        remote: None,
        rtp_local_port: pair.local.port(),
        media: None,
        media_cancel: None,
        media_pair: Some(pair),
        muted: false,
        hold: false,
        deafened: false,
        speaker_on: true,
    };
    let _ = cur.media_pair.as_ref();
    *call = Some(cur);
}

fn answer_current_call(
    c: &mut CurrentCall,
    cfg: &SipAccountConfig,
    rt: &mut StackRuntime,
    event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    let Some(remote) = c.offer_remote else {
        let _ = event_tx.send(SipEvent::Notice("来电 SDP 无效，无法接听".to_string()));
        return;
    };
    let sdp_ip = sdp_ip_for(rt, cfg);
    let answer_sdp = build_answer_sdp(sdp_ip, c.rtp_local_port, remote.pt, remote.codec, remote.dtmf_pt, false);
    let headers = vec![rsip::Header::ContentType("application/sdp".into())];
    if let Err(e) = c.dialog.accept(Some(headers), Some(answer_sdp.into_bytes())) {
        let _ = event_tx.send(SipEvent::Notice(format!("接听失败：{e}")));
        return;
    }
    c.start_media(remote, c.rtp_local_port as u32 ^ 0x5202, &rt.token, &rt.media_notice_tx);
    if !c.answered {
        c.answered = true;
        let _ = event_tx.send(SipEvent::CallAnswered { peer: c.peer.clone(), outgoing: false });
    }
}

/// Routes an incoming SIP transaction without blocking the engine loop.
///
/// `InviteDialog::handle` for a server INVITE runs `while let Some(msg) = tx.receive().await`
/// until ACK/CANCEL arrives. Awaiting it inline on the single engine loop task would starve
/// `state_rx` (where `DialogState::Calling` lives), so it would never even send `180 Ringing`.
/// rsipstack's model is one spawned task per handled dialog transaction.
pub(crate) fn handle_inbox_transaction(
    mut tx: Transaction,
    cfg: &SipAccountConfig,
    rt: &StackRuntime,
    call: &Option<CurrentCall>,
    _event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    let has_to_tag = tx.original.to_header().ok().and_then(|t| t.tag().ok().flatten()).is_some();
    let layer = rt.dialog_layer.clone();
    if has_to_tag {
        if let Some(mut d) = layer.match_dialog(&tx) {
            tokio::spawn(async move {
                if let Err(e) = d.handle(&mut tx).await {
                    log_event(&format!("SIP dialog handle error: {e}"));
                }
            });
        }
        return;
    }
    match tx.original.method {
        rsip::Method::Invite => {
            if call.is_some() {
                tokio::spawn(async move {
                    let _ = tx.reply(rsip::StatusCode::BusyHere).await;
                });
                return;
            }
            let la = SipAddr {
                r#type: Some(rsip::Transport::Udp),
                addr: SocketAddr::new(rt.local_ip, rt.local_sip_port).into(),
            };
            let contact = make_contact_uri(cfg, &la, rt.public_hp.as_deref()).ok();
            let state_sender = rt.state_sender.clone();
            tokio::spawn(async move {
                if let Ok(mut d) = layer.get_or_create_server_invite(&tx, state_sender, None, contact) {
                    if let Err(e) = d.handle(&mut tx).await {
                        log_event(&format!("SIP server INVITE handle error: {e}"));
                    }
                } else {
                    let _ = tx.reply(rsip::StatusCode::BusyHere).await;
                }
            });
        }
        _ => {
            tokio::spawn(async move {
                let _ = tx.reply(rsip::StatusCode::OK).await;
            });
        }
    }
}

pub(crate) async fn handle_dialog_state(
    ev: DialogState,
    cfg: &SipAccountConfig,
    rt: &mut StackRuntime,
    call: &mut Option<CurrentCall>,
    event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    match ev {
        DialogState::Calling(id) => {
            let is_client = call.as_ref().map(|c| c.id == id && c.outgoing).unwrap_or(false);
            if is_client {
                return;
            }
            if call.is_some() {
                return;
            }
            let Some(Dialog::Invite(d)) = rt.dialog_layer.get_dialog(&id) else { return };
            if d.role() != rsipstack::transaction::key::TransactionRole::Server {
                return;
            }
            let req = d.initial_request();
            let (from_uri, from_display) = match req.from_header() {
                Ok(f) => match f.typed() {
                    Ok(tf) => (tf.uri.to_string(), tf.display_name.unwrap_or_default()),
                    Err(_) => (f.uri().map(|u| u.to_string()).unwrap_or_default(), String::new()),
                },
                Err(_) => (String::new(), String::new()),
            };
            let offer_body = String::from_utf8_lossy(req.body()).to_string();
            let remote = parse_answer_sdp(&offer_body, rt.server_addr.ip()).ok();
            let pair = prepare_rtp_sockets(rt.local_ip).ok();
            let (port, slot) = match pair {
                Some(p) => (p.local.port(), Some(p)),
                None => (0, None),
            };
            let peer_label = if from_display.is_empty() { from_uri.clone() } else { format!("{from_display} ({from_uri})") };
            *call = Some(CurrentCall {
                id: id.clone(),
                dialog: d,
                peer: peer_label,
                outgoing: false,
                answered: false,
                early_media_sent: false,
                offer_remote: remote,
                remote: None,
                        rtp_local_port: port,
                media: None,
                media_cancel: None,
                media_pair: slot,
                muted: false,
                hold: false,
                deafened: false,
                speaker_on: true,
            });
            log_event(&format!("SIP incoming INVITE from={from_uri}"));
            if let Some(c) = call.as_ref() {
                let _ = c.dialog.ringing(None, None);
            }
            let _ = event_tx.send(SipEvent::Incoming { from_uri, from_display });
            if cfg.auto_answer {
                if let Some(c) = call.as_mut() {
                    answer_current_call(c, cfg, rt, event_tx);
                }
            }
        }
        DialogState::Early(id, resp) => {
            if let Some(c) = call.as_mut() {
                if c.id != id { return; }
            } else {
                return;
            }
            let body = String::from_utf8_lossy(resp.body()).to_string();
            let c = call.as_mut().unwrap();
            if body.trim().is_empty() {
                let _ = event_tx.send(SipEvent::CallRinging { peer: c.peer.clone() });
            } else if let Ok(remote) = parse_answer_sdp(&body, rt.server_addr.ip()) {
                c.remote = Some(remote);
                c.start_media(remote, (c.rtp_local_port as u32).wrapping_mul(2654435761), &rt.token, &rt.media_notice_tx);
                c.early_media_sent = true;
                let _ = event_tx.send(SipEvent::CallEarlyMedia { peer: c.peer.clone() });
            }
        }
        DialogState::Confirmed(id, resp) => {
            let Some(c) = call.as_mut() else { return };
            if c.id != id { return; }
            let body = String::from_utf8_lossy(resp.body()).to_string();
            if !body.trim().is_empty() {
                if let Ok(remote) = parse_answer_sdp(&body, rt.server_addr.ip()) {
                    c.remote = Some(remote);
                    c.start_media(remote, (c.rtp_local_port as u32).wrapping_mul(2654435761), &rt.token, &rt.media_notice_tx);
                }
            } else if let Some(r) = c.offer_remote {
                c.start_media(r, (c.rtp_local_port as u32).wrapping_mul(2654435761), &rt.token, &rt.media_notice_tx);
            }
            if !c.answered {
                c.answered = true;
                let _ = event_tx.send(SipEvent::CallAnswered { peer: c.peer.clone(), outgoing: c.outgoing });
            }
        }
        DialogState::Terminated(id, reason) => {
            rt.dialog_layer.remove_dialog(&id);
            if let Some(c) = call.as_ref().filter(|c| c.id == id) {
                let outgoing = c.outgoing;
                end_current_call(call, reason_cn(&reason, outgoing), event_tx);
            }
        }
        DialogState::Info(id, _req, mut handle) => {
            // Pass SIP INFO through (rsipstack exposes handle for manual ack/reply if needed).
            let _ = &mut handle;
            let _ = id;
        }
        _ => {}
    }
}

pub(crate) async fn handle_invite_done(
    done: InviteDone,
    rt: &mut StackRuntime,
    call: &mut Option<CurrentCall>,
    event_tx: &mpsc::UnboundedSender<SipEvent>,
) {
    let Some(c) = call.as_mut() else { return };
    if c.id != done.id { return; }
    if !done.ok {
        let reason = done.status_text;
        end_current_call(call, reason, event_tx);
        return;
    }
    if !done.sdp.trim().is_empty() {
        if let Ok(remote) = parse_answer_sdp(&done.sdp, rt.server_addr.ip()) {
            c.start_media(remote, (c.rtp_local_port as u32).wrapping_mul(2654435761), &rt.token, &rt.media_notice_tx);
        }
    }
    if !c.answered {
        c.answered = true;
        let _ = event_tx.send(SipEvent::CallAnswered { peer: c.peer.clone(), outgoing: c.outgoing });
    }
}

pub(super) fn reason_cn(reason: &rsipstack::dialog::dialog::TerminatedReason, outgoing: bool) -> String {
    use rsipstack::dialog::dialog::TerminatedReason as R;
    // rsipstack names TerminatedReason by sender's role (UacBye = BYE from a UAC role),
    // so local vs remote depends on our dialog role (outgoing == we are UAC).
    match reason {
        R::UacBye => if outgoing { "本端挂断".to_string() } else { "对方挂断".to_string() },
        R::UasBye => if outgoing { "对方挂断".to_string() } else { "本端挂断".to_string() },
        R::UacCancel => if outgoing { "已取消呼叫".to_string() } else { "对方取消呼叫".to_string() },
        R::UasBusy => "对方忙线（486）".to_string(),
        R::UasDecline => "对方拒接（603）".to_string(),
        R::UacBusy => "本端忙线".to_string(),
        R::Timeout => "呼叫超时".to_string(),
        R::ProxyAuthRequired => "代理鉴权失败".to_string(),
        R::ProxyError(code) => format!("服务器拒绝：{code}"),
        R::UacOther(code) => format!("呼叫结束：{code}"),
        R::UasOther(code) => format!("对方结束：{code}"),
    }
}
