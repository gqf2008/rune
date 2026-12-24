//! Symmetric RTP duplex media session over ONE UDP socket (send port == receive port).
//!
//! - Symmetric RTP: outgoing RTP goes to SDP target until inbound audio RTP packets arrive; the
//!   source address of valid audio RTP latches (and re-latches on NAT rebinding) our send target.
//! - Mute / hold still transmit G.711 silence packets every 20ms so the NAT binding never expires.
//! - Audio bridges `AudioInputStream` (48k mono) and `AudioOutput` (48k stereo) with G.711 at 8k.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use opus_rs::{Application, OpusDecoder, OpusEncoder};

use rune::{AudioInputConfig, AudioInputStream, AudioOutput, AudioOutputSpec, SampleFormat};
use tokio::time::{Instant, interval};
use tokio_util::sync::CancellationToken;

use super::g711::{Downsampler48to8, G711, SipCodec, Upsampler8to48};
use super::sdp_rtp::{
    JitterBuffer, RemoteMedia, SymmetricTarget, build_rtp_packet, dtmf_char, dtmf_code, dtmf_payload,
    parse_rtp_packet,
};
use crate::voice::engine::log_event;

#[derive(Clone, Debug)]
pub struct MediaConfig {
    pub sip_peer_ip: IpAddr,
    pub remote: RemoteMedia,
    pub muted: bool,
    pub hold: bool,
    pub deafened: bool,
    pub speaker_on: bool,
    pub allow_any_source_ip: bool,
    pub ssrc: u32,
}

#[derive(Debug)]
pub enum MediaCmd {
    SetMuted(bool),
    SetHold(bool),
    SetDeafened(bool),
    SetSpeakerRoute(bool),
    SendDtmf(char),
    UpdateRemote(RemoteMedia),
    Stop,
}

#[derive(Clone, Debug)]
pub struct MediaStatsSnapshot {
    pub local_rms: f32,
    pub remote_rms: f32,
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub lost_packets: u64,
    pub remote_target: String,
    pub latched: bool,
}

#[derive(Debug)]
pub enum MediaNotice {
    Stats(MediaStatsSnapshot),
    Dtmf(char),
    Ready,
}

pub struct MediaSessionHandle {
    pub cmd_tx: tokio::sync::mpsc::UnboundedSender<MediaCmd>,
}

impl MediaSessionHandle {
    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(MediaCmd::SetMuted(muted));
    }
    pub fn set_hold(&self, hold: bool) {
        let _ = self.cmd_tx.send(MediaCmd::SetHold(hold));
    }
    pub fn set_deafened(&self, deafened: bool) {
        let _ = self.cmd_tx.send(MediaCmd::SetDeafened(deafened));
    }
    pub fn set_speaker_route(&self, speaker_on: bool) {
        let _ = self.cmd_tx.send(MediaCmd::SetSpeakerRoute(speaker_on));
    }
    pub fn send_dtmf(&self, ch: char) {
        let _ = self.cmd_tx.send(MediaCmd::SendDtmf(ch));
    }
    pub fn stop(&self) {
        let _ = self.cmd_tx.send(MediaCmd::Stop);
    }
}

struct AudioDuplex {
    input: Option<AudioInputStream>,
    output: Option<AudioOutput>,
}

fn open_output(speaker_on: bool, deafened: bool) -> Option<AudioOutput> {
    let out_spec = AudioOutputSpec::new(SampleFormat::F32, 48_000, 2)
        .buffer_duration(Duration::from_millis(140))
        .app_name("RuneCord")
        .stream_name("rune-cord-sip")
        .earpiece_route(!speaker_on)
        .muted(deafened);
    let out = if cfg!(test) {
        AudioOutput::open_silent(out_spec).ok()
    } else {
        match AudioOutput::open(out_spec) {
            Ok(o) => {
                o.play();
                Some(o)
            }
            Err(e) => {
                log_event(&format!("SIP audio output open failed: {e}"));
                None
            }
        }
    };
    if let Some(o) = out.as_ref() {
        o.set_muted(deafened);
    }
    out
}

fn open_duplex(speaker_on: bool, deafened: bool) -> AudioDuplex {
    let cfg = AudioInputConfig::new(48_000, 1).buffer_duration(Duration::from_millis(320));
    let input = if cfg!(test) {
        AudioInputStream::open_synthetic(cfg).ok().map(|(s, _)| s)
    } else {
        AudioInputStream::open(cfg).map_err(|e| log_event(&format!("SIP audio mic open failed: {e}"))).ok()
    };
    let output = open_output(speaker_on, deafened);
    AudioDuplex { input, output }
}

pub struct RtpSocketPair {
    pub rtp: UdpSocket,
    _rtcp: Option<UdpSocket>,
    pub local: SocketAddr,
}

pub fn prepare_rtp_sockets(bind_ip: IpAddr) -> Result<RtpSocketPair, String> {
    let std_sock = UdpSocket::bind(SocketAddr::new(bind_ip, 0)).map_err(|e| format!("绑定 RTP UDP 失败：{e}"))?;
    std_sock.set_nonblocking(true).ok();
    let local = std_sock.local_addr().map_err(|e| format!("读取 RTP 本地地址失败：{e}"))?;
    let rtcp = UdpSocket::bind(SocketAddr::new(local.ip(), local.port().saturating_add(1))).ok();
    if let Some(ref s) = rtcp {
        s.set_nonblocking(true).ok();
    }
    Ok(RtpSocketPair { rtp: std_sock, _rtcp: rtcp, local })
}

pub fn start_media_with_sockets(
    cfg: MediaConfig,
    pair: RtpSocketPair,
    cancel: CancellationToken,
    notice_tx: tokio::sync::mpsc::UnboundedSender<MediaNotice>,
) -> MediaSessionHandle {
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let local_port = pair.local.port();
    let local_ip = pair.local.ip();
    tokio::spawn(run_media_session(cfg, pair, cmd_rx, cancel, notice_tx));
    let _ = (local_port, local_ip);
    MediaSessionHandle { cmd_tx }
}

struct ActiveDtmf {
    code: u8,
    step: u8,
    ts: u32,
}

struct TxSendDiag {
    tx_ok: u64,
    tx_err: u64,
    consec_err: u64,
    last_err_log: std::time::Instant,
}

impl Default for TxSendDiag {
    fn default() -> Self {
        Self { tx_ok: 0, tx_err: 0, consec_err: 0, last_err_log: std::time::Instant::now() }
    }
}

fn send_rtp_pkt(
    sock: &UdpSocket,
    pkt: &[u8],
    target: SocketAddr,
    kind_tag: &'static str,
    st: &mut TxSendDiag,
) {
    match sock.send_to(pkt, target) {
        Ok(n) => {
            st.tx_ok += 1;
            if st.consec_err > 0 {
                crate::voice::engine::log_event(&format!(
                    "SIP RTP send recovered tag={kind_tag} after {} errs -> Ok({n}) local={:?} target={target}",
                    st.consec_err, sock.local_addr()
                ));
            }
            st.consec_err = 0;
            if n != pkt.len() {
                crate::voice::engine::log_event(&format!(
                    "SIP RTP send ok tag={kind_tag} n={n}/{} local={:?} target={target}",
                    pkt.len(), sock.local_addr()
                ));
            }
        }
        Err(e) => {
            st.tx_err += 1;
            st.consec_err += 1;
            if st.consec_err <= 5 || st.last_err_log.elapsed() >= Duration::from_secs(1) {
                st.last_err_log = std::time::Instant::now();
                crate::voice::engine::log_event(&format!(
                    "SIP RTP send ERR tag={kind_tag} total_err={} consec={} local={:?} target={target} err={e} raw={:?} kind={:?} pktlen={}",
                    st.tx_err, st.consec_err, sock.local_addr(), e.raw_os_error(), e.kind(), pkt.len()
                ));
            }
        }
    }
}

async fn run_media_session(
    cfg: MediaConfig,
    pair: RtpSocketPair,
    mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<MediaCmd>,
    cancel: CancellationToken,
    notice_tx: tokio::sync::mpsc::UnboundedSender<MediaNotice>,
) {
    let _rtcp_guard = &pair._rtcp;
    let sock = pair.rtp;
    let mut audio = open_duplex(cfg.speaker_on, cfg.deafened);
    let _ = notice_tx.send(MediaNotice::Ready);
    log_event(&format!("SIP symmetric RTP started local={:?} initial_remote={}:{} codec={:?}", sock.local_addr(), cfg.remote.ip, cfg.remote.port, cfg.remote.codec));

    let mut codec: SipCodec = cfg.remote.codec;
    let mut g711_codec = codec.g711().unwrap_or(G711::Pcma);
    let mut expected_pt = cfg.remote.pt;
    let mut dtmf_pt = cfg.remote.dtmf_pt;
    let mut sym = SymmetricTarget::new(
        SocketAddr::new(cfg.remote.ip, cfg.remote.port),
        cfg.sip_peer_ip,
        cfg.remote.ip,
        expected_pt,
        cfg.allow_any_source_ip,
    );

    let mut muted = cfg.muted;
    let mut hold = cfg.hold;
    let mut deafened = cfg.deafened;
    let mut speaker_on = cfg.speaker_on;
    let mut jitter = JitterBuffer::new();
    let mut downsampler = Downsampler48to8::new();
    let mut upsampler = Upsampler8to48::new();
    let mut enc_8k: VecDeque<f32> = VecDeque::new();
    let mut mic_raw = vec![0.0f32; 8192];
    let mut dec_8k: Vec<f32> = Vec::with_capacity(256);
    let mut up_48k: Vec<f32> = Vec::with_capacity(1024);
    let mut stereo_48k: Vec<f32> = Vec::with_capacity(4096);
    let mut down_8k: Vec<f32> = Vec::with_capacity(512);
    let mut pcm_i16: Vec<i16> = Vec::with_capacity(192);
    let mut g711_bytes: Vec<u8> = Vec::with_capacity(192);
    let mut opus_enc = OpusEncoder::new(48_000, 1, Application::Voip)
        .ok()
        .map(|mut e| { e.bitrate_bps = 32_000; e.use_cbr = false; e });
    let mut opus_dec = OpusDecoder::new(48_000, 1).ok();
    let mut opus_out = vec![0u8; 4000];
    let mut dec_48k = vec![0.0f32; 5760];
    let mut pcm_48k: Vec<f32> = Vec::with_capacity(960);
    let mut enc_48k: VecDeque<f32> = VecDeque::new();
    let mut pkt_buf: Vec<u8> = Vec::with_capacity(256);
    let mut rx_buf = [0u8; 2048];

    let mut silence_enc: Vec<u8> = {
        let zeros = [0i16; 160];
        let mut v = Vec::with_capacity(160);
        g711_codec.encode_i16(&zeros, &mut v);
        v
    };

    let mut seq: u16 = (cfg.ssrc & 0xFFFF) as u16;
    let mut ts: u32 = cfg.ssrc.wrapping_mul(31);
    let ssrc = cfg.ssrc;
    let mut next_send = Instant::now();
    let mut last_stats = Instant::now();
    let mut last_pkt_at = Instant::now();
    let mut marker_next = true;
    let mut underrun_ticks: u16 = 0;

    let mut tx_pkts = 0u64;
    let mut rx_pkts = 0u64;
    let mut lost_pkts = 0u64;
    let mut local_rms = 0.0f32;
    let mut remote_rms = 0.0f32;
    let mut dtmf_queue: VecDeque<char> = VecDeque::new();
    let mut active_dtmf: Option<ActiveDtmf> = None;
    let mut last_rx_dtmf_ts: Option<u32> = None;
    let mut tx_diag = TxSendDiag::default();

    let mut tick = interval(Duration::from_millis(4));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = tick.tick() => {}
        }

        // Drain UI/media commands.
        loop {
            match cmd_rx.try_recv() {
                Ok(MediaCmd::SetMuted(m)) => muted = m,
                Ok(MediaCmd::SetHold(h)) => hold = h,
                Ok(MediaCmd::SetDeafened(d)) => {
                    deafened = d;
                    if let Some(out) = audio.output.as_ref() {
                        out.set_muted(d);
                    }
                    if d {
                        stereo_48k.clear();
                        remote_rms = 0.0;
                    }
                }
                Ok(MediaCmd::SetSpeakerRoute(on)) => {
                    if on != speaker_on {
                        speaker_on = on;
                        audio.output = None;
                        audio.output = open_output(speaker_on, deafened);
                        log_event(&format!("SIP audio output route switched speaker_on={speaker_on}"));
                    }
                }
                Ok(MediaCmd::UpdateRemote(r)) => {
                    codec = r.codec;
                    if let Some(g) = codec.g711() {
                        g711_codec = g;
                        let zeros = [0i16; 160];
                        g711_codec.encode_i16(&zeros, &mut silence_enc);
                    }
                    enc_8k.clear();
                    enc_48k.clear();
                    expected_pt = r.pt;
                    dtmf_pt = r.dtmf_pt;
                    let new_target = SocketAddr::new(r.ip, r.port);
                    sym.update_remote(new_target, r.ip, expected_pt);
                    log_event(&format!("SIP remote media updated -> {}:{}", r.ip, r.port));
                }
                Ok(MediaCmd::SendDtmf(ch)) => {
                    if dtmf_code(ch).is_some() && dtmf_queue.len() < 16 {
                        dtmf_queue.push_back(ch);
                    }
                }
                Ok(MediaCmd::Stop) => {
                    if let Some(input) = audio.input.take() {
                        input.stop();
                    }
                    audio.output = None;
                    log_event("SIP symmetric RTP stopped");
                    return;
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break,
            }
        }

        // Drain inbound RTP datagrams on the SAME socket used to send.
        loop {
            match sock.recv_from(&mut rx_buf) {
                Ok((n, src)) => {
                    if n == 0 { continue; }
                    if let Some(rtp) = parse_rtp_packet(&rx_buf[..n]) {
                        if dtmf_pt == Some(rtp.pt) {
                            if rtp.payload.len() >= 4 {
                                let code = rtp.payload[0];
                                if last_rx_dtmf_ts != Some(rtp.ts) {
                                    last_rx_dtmf_ts = Some(rtp.ts);
                                    if let Some(ch) = dtmf_char(code) {
                                        let _ = notice_tx.send(MediaNotice::Dtmf(ch));
                                    }
                                }
                            }
                            continue;
                        }
                        if sym.observe(src, rtp.pt) {
                            if jitter.push(rtp.seq, rtp.payload) {
                                rx_pkts += 1;
                            }
                            last_pkt_at = Instant::now();
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        // Speaker playout driven by sink free space (hardware clock paced).
        if deafened {
            while !jitter.is_empty_hint() {
                let _ = jitter.pop_frame(&[]);
            }
            remote_rms = 0.0;
        } else if !cfg!(test) || audio.output.is_some() {
            if let Some(out) = audio.output.as_ref() {
                let free = out.free_frames();
                if codec.is_opus() {
                    if free >= 960 {
                        let want_frames = free.min(2880);
                        stereo_48k.clear();
                        while stereo_48k.len() / 2 + 960 <= want_frames {
                            let (payload, lost) = jitter.pop_frame(&[]);
                            lost_pkts += lost as u64;
                            dec_48k[..960].fill(0.0);
                            let mut n_samp = 960usize;
                            if !payload.is_empty() {
                                if let Some(dec) = opus_dec.as_mut() {
                                    if let Ok(n) = dec.decode(&payload, 5760, &mut dec_48k) {
                                        n_samp = n.min(dec_48k.len()).max(1);
                                    }
                                }
                            }
                            let take = n_samp.min(dec_48k.len());
                            let mut sum = 0.0f32;
                            for &s in &dec_48k[..take] {
                                stereo_48k.push(s);
                                stereo_48k.push(s);
                                sum += s * s;
                            }
                            if take > 0 {
                                let r = (sum / take as f32).sqrt();
                                remote_rms = remote_rms * 0.7 + r * 0.3;
                            }
                        }
                        if !stereo_48k.is_empty() {
                            let _ = out.push_f32(&stereo_48k);
                        }
                        if jitter.is_empty_hint() {
                            remote_rms *= 0.85;
                        }
                    }
                } else if free >= 240 {
                    let want_frames = free.min(1440);
                    stereo_48k.clear();
                    while stereo_48k.len() / 2 + 480 <= want_frames {
                        let (payload, lost) = jitter.pop_frame(&silence_enc);
                        lost_pkts += lost as u64;
                        g711_codec.decode_f32(&payload, &mut dec_8k);
                        upsampler.process(&dec_8k, &mut up_48k);
                        let mut sum = 0.0f32;
                        for &s in &up_48k {
                            stereo_48k.push(s);
                            stereo_48k.push(s);
                            sum += s * s;
                        }
                        if !up_48k.is_empty() {
                            let r = (sum / up_48k.len() as f32).sqrt();
                            remote_rms = remote_rms * 0.7 + r * 0.3;
                        }
                    }
                    if !stereo_48k.is_empty() {
                        let _ = out.push_f32(&stereo_48k);
                    }
                    if jitter.is_empty_hint() {
                        remote_rms *= 0.85;
                    }
                }
            }
        }

        // 20ms RTP transmitter (symmetric send target from `sym`).
        let now = Instant::now();
        if now >= next_send {
            if now.duration_since(next_send) > Duration::from_millis(200) {
                next_send = now;
            }
            next_send += Duration::from_millis(20);

            if active_dtmf.is_none() {
                if let Some(ch) = dtmf_queue.pop_front() {
                    if let Some(code) = dtmf_code(ch) {
                        active_dtmf = Some(ActiveDtmf { code, step: 0, ts });
                    }
                }
            }

            if let Some(d) = active_dtmf.as_mut() {
                let end = d.step >= 6;
                let dur = if end { 1600 } else { ((d.step as u32 + 1) * 240).min(1600) };
                let payload = dtmf_payload(d.code, end, dur);
                let dtmf_pt_use = dtmf_pt.unwrap_or(101);
                build_rtp_packet(dtmf_pt_use, end && d.step == 6, seq, d.ts, ssrc, &payload, &mut pkt_buf);
                seq = seq.wrapping_add(1);
                send_rtp_pkt(&sock, &pkt_buf, sym.send_target(), "dtmf", &mut tx_diag);
                tx_pkts = tx_diag.tx_ok;
                d.step += 1;
                if d.step >= 9 {
                    ts = ts.wrapping_add(1600);
                    active_dtmf = None;
                }
                last_pkt_at = now;
            } else {
                if let Some(input) = audio.input.as_ref() {
                    let avail = input.available_samples().min(mic_raw.len());
                    if avail >= 48 {
                        let n = input.try_read_samples(&mut mic_raw[..avail]);
                        if n > 0 {
                            if codec.is_opus() {
                                enc_48k.extend(mic_raw[..n].iter().copied());
                            } else {
                                downsampler.process(&mic_raw[..n], &mut down_8k);
                                enc_8k.extend(down_8k.iter().copied());
                            }
                        }
                    }
                    let r = input.rms_level().clamp(0.0, 1.0);
                    local_rms = if muted || deafened { 0.0 } else { local_rms * 0.6 + r * 0.4 };
                }
                let gated = muted || hold || deafened;
                if gated {
                    // Never buffer stale mic audio during mute/hold: drop it so unmute is real-time.
                    enc_8k.clear();
                    enc_48k.clear();
                }
                if codec.is_opus() {
                    if enc_48k.len() > 9600 {
                        let drop_n = enc_48k.len() - 9600;
                        enc_48k.drain(..drop_n);
                    }
                    if !gated && enc_48k.len() < 960 {
                        underrun_ticks = underrun_ticks.saturating_add(1);
                    } else {
                        underrun_ticks = 0;
                    }
                    if gated || audio.input.is_none() || enc_48k.len() >= 960 || underrun_ticks >= 3 {
                        pcm_48k.clear();
                        if !gated && enc_48k.len() >= 960 {
                            for _ in 0..960 {
                                pcm_48k.push(enc_48k.pop_front().unwrap_or(0.0));
                            }
                        } else {
                            pcm_48k.resize(960, 0.0);
                        }
                        if let Some(enc) = opus_enc.as_mut() {
                            if let Ok(n_bytes) = enc.encode(&pcm_48k, 960, &mut opus_out) {
                                build_rtp_packet(expected_pt, marker_next, seq, ts, ssrc, &opus_out[..n_bytes], &mut pkt_buf);
                                send_rtp_pkt(&sock, &pkt_buf, sym.send_target(), "audio-opus", &mut tx_diag);
                                tx_pkts = tx_diag.tx_ok;
                            }
                        }
                        seq = seq.wrapping_add(1);
                        ts = ts.wrapping_add(960);
                        marker_next = false;
                        last_pkt_at = now;
                    }
                } else {
                    if enc_8k.len() > 4800 {
                        let drop_n = enc_8k.len() - 4800;
                        enc_8k.drain(..drop_n);
                    }
                    if !gated && enc_8k.len() < 160 {
                        underrun_ticks = underrun_ticks.saturating_add(1);
                    } else {
                        underrun_ticks = 0;
                    }
                    if gated || audio.input.is_none() || enc_8k.len() >= 160 || underrun_ticks >= 3 {
                        pcm_i16.clear();
                        pcm_i16.reserve(160);
                        if !gated && enc_8k.len() >= 160 {
                            for _ in 0..160 {
                                pcm_i16.push((enc_8k.pop_front().unwrap() * 32767.0) as i16);
                            }
                        } else {
                            pcm_i16.extend(std::iter::repeat(0i16).take(160));
                        }
                        g711_codec.encode_i16(&pcm_i16, &mut g711_bytes);
                        build_rtp_packet(expected_pt, marker_next, seq, ts, ssrc, &g711_bytes, &mut pkt_buf);
                        send_rtp_pkt(&sock, &pkt_buf, sym.send_target(), "audio", &mut tx_diag);
                        tx_pkts = tx_diag.tx_ok;
                        seq = seq.wrapping_add(1);
                        ts = ts.wrapping_add(160);
                        marker_next = false;
                        last_pkt_at = now;
                    }
                }
            }
        }

        if last_pkt_at.elapsed() > Duration::from_secs(5) {
            marker_next = true;
        }

        if now.duration_since(last_stats) >= Duration::from_millis(300) {
            last_stats = now;
            let _ = notice_tx.send(MediaNotice::Stats(MediaStatsSnapshot {
                local_rms,
                remote_rms,
                tx_packets: tx_pkts,
                rx_packets: rx_pkts,
                lost_packets: lost_pkts,
                remote_target: sym.send_target().to_string(),
                latched: sym.is_latched(),
            }));
        }
    }
    if let Some(input) = audio.input.take() {
        input.stop();
    }
    audio.output = None;
    log_event("SIP symmetric RTP cancelled (token)");
}
