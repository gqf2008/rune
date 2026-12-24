//! SDP offer/answer parsing, RTP packetization, jitter buffering, DTMF (RFC 4733) and
//! symmetric RTP source-latching (pure functions / state machines, zero I/O).

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};

use super::g711::SipCodec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteMedia {
    pub ip: IpAddr,
    pub port: u16,
    pub pt: u8,
    pub codec: SipCodec,
    pub dtmf_pt: Option<u8>,
    pub peer_send_only: bool,
    pub inactive: bool,
}

pub fn build_offer_sdp(local_ip: IpAddr, rtp_port: u16, hold_send_only: bool) -> String {
    let net = if local_ip.is_ipv4() { "IP4" } else { "IP6" };
    let dir = if hold_send_only { "a=sendonly" } else { "a=sendrecv" };
    format!(
        "v=0\r\n\
         o=- 1 1 IN {net} {local_ip}\r\n\
         s=RuneCord SIP\r\n\
         c=IN {net} {local_ip}\r\n\
         t=0 0\r\n\
         m=audio {rtp_port} RTP/AVP 102 8 0 101\r\n\
         a=rtpmap:102 opus/48000/2\r\n\
         a=fmtp:102 useinbandfec=1;maxplaybackrate=48000\r\n\
         a=rtpmap:8 PCMA/8000\r\n\
         a=rtpmap:0 PCMU/8000\r\n\
         a=rtpmap:101 telephone-event/8000\r\n\
         a=fmtp:101 0-16\r\n\
         a=ptime:20\r\n\
         {dir}\r\n"
    )
}

/// Replaces private/unspecified SDP media IPs with the server's observed address (helps
/// FreeSWITCH deployments where `ext-rtp-ip` is missing behind cloud NAT).
pub fn effective_media_ip(sdp_ip: IpAddr, sip_peer_ip: IpAddr) -> IpAddr {
    if sdp_ip.is_unspecified() {
        return sip_peer_ip;
    }
    let sdp_private = match sdp_ip {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(_) => false,
    };
    let peer_public = match sip_peer_ip {
        IpAddr::V4(v4) => !v4.is_private() && !v4.is_loopback(),
        IpAddr::V6(v6) => !v6.is_loopback() && !v6.is_unique_local(),
    };
    if sdp_private && peer_public { sip_peer_ip } else { sdp_ip }
}

pub fn parse_answer_sdp(body: &str, sip_peer_ip: IpAddr) -> Result<RemoteMedia, String> {
    let mut session_ip: Option<IpAddr> = None;
    let mut cur_ip: Option<IpAddr> = None;
    let mut in_audio = false;
    let mut found_audio = false;
    let mut port: Option<u16> = None;
    let mut fmts: Vec<u8> = Vec::new();
    let mut rtpmaps: Vec<(u8, String, u32)> = Vec::new();
    let mut session_sendonly = false;
    let mut peer_send_only = false;
    let mut inactive = false;

    for raw in body.lines() {
        let line = raw.trim_end_matches('\r').trim();
        let bytes = line.as_bytes();
        if bytes.len() < 2 || bytes[1] != b'=' {
            continue;
        }
        let kind = bytes[0];
        let rest = line[2..].trim();
        match kind {
            b'c' => {
                // c=IN IP4 1.2.3.4[/ttl]
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 3 {
                    if let Some(ip_str) = parts.get(2).and_then(|s| s.split('/').next()) {
                        if let Ok(ip) = ip_str.parse::<IpAddr>() {
                            if in_audio {
                                cur_ip = Some(ip);
                            } else {
                                session_ip = Some(ip);
                                cur_ip = Some(ip);
                            }
                        }
                    }
                }
            }
            b'm' => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if in_audio {
                    break;
                }
                in_audio = parts.first().map(|m| *m == "audio").unwrap_or(false);
                if in_audio {
                    found_audio = true;
                    if let Some(p) = parts.get(1) {
                        let pnum = p.split('/').next().unwrap_or("0").parse::<u16>().unwrap_or(0);
                        port = Some(pnum);
                    }
                    for f in parts.iter().skip(3) {
                        if let Ok(pt) = f.parse::<u8>() {
                            fmts.push(pt);
                        }
                    }
                }
            }
            b'a' => {
                if rest == "sendonly" && !in_audio {
                    session_sendonly = true;
                } else if in_audio {
                    let attr = rest;
                    if attr.trim() == "sendonly" {
                        peer_send_only = true;
                    } else if attr.trim() == "inactive" {
                        inactive = true;
                    }
                    if let Some(rm) = parse_rtpmap(line) {
                        rtpmaps.push(rm);
                    }
                }
            }
            _ => {}
        }
    }

    if !found_audio {
        return Err("SDP 中没有 m=audio 媒体段".to_string());
    }
    let port = port.unwrap_or(0);
    if port == 0 {
        return Err("SDP m=audio 端口为 0（媒体被拒绝）".to_string());
    }
    let raw_ip = cur_ip
        .or(session_ip)
        .ok_or_else(|| "SDP 缺少 c= 连接地址".to_string())?;
    let ip = effective_media_ip(raw_ip, sip_peer_ip);

    // Offerer preference: Opus first (48 kHz wideband), then G.711 fallback — regardless of the
    // payload order the answerer used on its m= line.
    let mut chosen: Option<(u8, SipCodec)> = None;
    for pref in [SipCodec::Opus, SipCodec::Pcma, SipCodec::Pcmu] {
        for &pt in &fmts {
            let map = rtpmaps.iter().find(|(p, _, _)| *p == pt);
            let ok = match (pref, map) {
                (SipCodec::Opus, Some((_, enc, 48000))) => enc.eq_ignore_ascii_case("opus"),
                (SipCodec::Pcma, Some((_, enc, 8000))) => enc.eq_ignore_ascii_case("PCMA"),
                (SipCodec::Pcmu, Some((_, enc, 8000))) => enc.eq_ignore_ascii_case("PCMU"),
                (SipCodec::Pcma, None) => pt == 8,
                (SipCodec::Pcmu, None) => pt == 0,
                _ => false,
            };
            if ok {
                chosen = Some((pt, pref));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (pt, codec) = chosen.ok_or_else(|| "对端 SDP 不支持 Opus/PCMA/PCMU 编码".to_string())?;
    let dtmf_pt = rtpmaps
        .iter()
        .find(|(p, enc, rate)| fmts.contains(p) && *rate == 8000 && enc.eq_ignore_ascii_case("telephone-event"))
        .map(|(p, _, _)| *p);

    Ok(RemoteMedia {
        ip,
        port,
        pt,
        codec,
        dtmf_pt,
        peer_send_only: peer_send_only || session_sendonly,
        inactive,
    })
}

fn parse_rtpmap(line: &str) -> Option<(u8, String, u32)> {
    let s = line.trim();
    let rest = s.strip_prefix("a=rtpmap:").or_else(|| s.strip_prefix("rtpmap:"))?;
    let (pt_s, desc) = rest.trim().split_once(char::is_whitespace)?;
    let pt = pt_s.trim().parse::<u8>().ok()?;
    let mut parts = desc.trim().split('/');
    let enc = parts.next()?.trim().to_string();
    let rate = parts.next()?.trim().parse::<u32>().ok()?;
    Some((pt, enc, rate))
}

pub fn build_rtp_packet(
    pt: u8,
    marker: bool,
    seq: u16,
    ts: u32,
    ssrc: u32,
    payload: &[u8],
    out: &mut Vec<u8>,
) {
    out.clear();
    out.reserve(12 + payload.len());
    out.push(0x80);
    out.push(if marker { pt | 0x80 } else { pt & 0x7F });
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&ts.to_be_bytes());
    out.extend_from_slice(&ssrc.to_be_bytes());
    out.extend_from_slice(payload);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedRtp<'a> {
    pub pt: u8,
    pub marker: bool,
    pub seq: u16,
    pub ts: u32,
    pub payload: &'a [u8],
}

pub fn parse_rtp_packet(pkt: &[u8]) -> Option<ParsedRtp<'_>> {
    if pkt.len() < 12 || (pkt[0] >> 6) != 2 {
        return None;
    }
    let raw_pt = pkt[1] & 0x7F;
    // RFC 5761 RTP/RTCP demux: RTCP packet types (200..=204) appear as PT 72..=76 here.
    if (64..=95).contains(&raw_pt) {
        return None;
    }
    let cc = (pkt[0] & 0x0F) as usize;
    let mut off = 12 + cc * 4;
    if off > pkt.len() {
        return None;
    }
    if pkt[0] & 0x10 != 0 {
        if off + 4 > pkt.len() {
            return None;
        }
        let words = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]) as usize;
        off += 4 + words * 4;
        if off > pkt.len() {
            return None;
        }
    }
    let mut end = pkt.len();
    if pkt[0] & 0x20 != 0 {
        let pad = *pkt.last()? as usize;
        if pad == 0 || off + pad > pkt.len() {
            return None;
        }
        end = pkt.len() - pad;
    }
    Some(ParsedRtp {
        pt: raw_pt,
        marker: pkt[1] & 0x80 != 0,
        seq: u16::from_be_bytes([pkt[2], pkt[3]]),
        ts: u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]),
        payload: &pkt[off..end],
    })
}

/// Bounded reorder/de-jitter queue with 3-packet prebuffer and 1-frame late grace (PLC).
pub struct JitterBuffer {
    items: VecDeque<(u16, Vec<u8>)>,
    next_seq: u16,
    primed: bool,
    wait_ticks: u8,
    empty_ticks: u8,
    max_packets: usize,
}

impl JitterBuffer {
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
            next_seq: 0,
            primed: false,
            wait_ticks: 0,
            empty_ticks: 0,
            max_packets: 16,
        }
    }

    pub fn is_empty_hint(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg(test)]
    pub fn reset(&mut self) {
        self.items.clear();
        self.next_seq = 0;
        self.primed = false;
        self.wait_ticks = 0;
        self.empty_ticks = 0;
    }

    pub fn push(&mut self, seq: u16, payload: &[u8]) -> bool {
        if self.primed {
            let rel = seq.wrapping_sub(self.next_seq) as i16;
            if rel < 0 {
                return false;
            }
        }
        if self.items.iter().any(|(s, _)| *s == seq) {
            return false;
        }
        let rel = seq.wrapping_sub(self.next_seq) as u16;
        let pos = self
            .items
            .iter()
            .position(|(s, _)| (s.wrapping_sub(self.next_seq)) as u16 > rel)
            .unwrap_or(self.items.len());
        self.items.insert(pos, (seq, payload.to_vec()));
        while self.items.len() > self.max_packets {
            self.items.pop_back();
        }
        true
    }

    /// Returns `(pcm_payload, estimated_lost_packets)`. Caller decodes returned payload as one
    /// 20ms codec frame (or silence frame when queue is in prebuffer / underrun).
    pub fn pop_frame(&mut self, silence_payload: &[u8]) -> (Vec<u8>, u32) {
        if !self.primed {
            if self.items.len() >= 3 {
                if let Some((s0, _)) = self.items.front() {
                    self.next_seq = *s0;
                }
                self.primed = true;
            } else {
                return (silence_payload.to_vec(), 0);
            }
        }
        if let Some(&(front_seq, _)) = self.items.front() {
            if front_seq == self.next_seq {
                let (_, data) = self.items.pop_front().unwrap();
                self.next_seq = self.next_seq.wrapping_add(1);
                self.wait_ticks = 0;
                self.empty_ticks = 0;
                return (data, 0);
            }
            let ahead = front_seq.wrapping_sub(self.next_seq);
            if ahead < 32 && (ahead > 8 || self.wait_ticks >= 1) {
                self.wait_ticks = 0;
                self.next_seq = front_seq;
                let (_, data) = self.items.pop_front().unwrap();
                self.next_seq = self.next_seq.wrapping_add(1);
                self.empty_ticks = 0;
                return (data, ahead as u32);
            }
            self.wait_ticks = self.wait_ticks.saturating_add(1);
            self.empty_ticks = self.empty_ticks.saturating_add(1);
            if self.empty_ticks >= 20 {
                self.primed = false;
                self.items.clear();
                self.empty_ticks = 0;
            }
            return (silence_payload.to_vec(), 0);
        }
        self.empty_ticks = self.empty_ticks.saturating_add(1);
        if self.empty_ticks >= 20 {
            self.primed = false;
            self.empty_ticks = 0;
        }
        (silence_payload.to_vec(), 0)
    }
}

impl Default for JitterBuffer {
    fn default() -> Self { Self::new() }
}

/// Symmetric RTP destination learning: sends and receives on ONE socket and updates outgoing
/// RTP destination to the source address of valid inbound audio RTP packets.
#[derive(Clone, Debug)]
pub struct SymmetricTarget {
    target: SocketAddr,
    sip_peer_ip: IpAddr,
    sdp_ip: IpAddr,
    expected_pt: u8,
    allow_any_source_ip: bool,
    latched: bool,
    switches: u32,
}

impl SymmetricTarget {
    pub fn new(target: SocketAddr, sip_peer_ip: IpAddr, sdp_ip: IpAddr, expected_pt: u8, allow_any_source_ip: bool) -> Self {
        Self {
            target,
            sip_peer_ip,
            sdp_ip,
            expected_pt,
            allow_any_source_ip,
            latched: false,
            switches: 0,
        }
    }

    pub fn send_target(&self) -> SocketAddr { self.target }
    pub fn is_latched(&self) -> bool { self.latched }
    #[cfg(test)]
    pub fn switches(&self) -> u32 { self.switches }

    /// Call for every parsed RTP audio packet's `(source_addr, payload_type)`. Returns true if
    /// accepted as our media stream. Latches/updates destination on valid audio packets only.
    pub fn update_remote(&mut self, target: SocketAddr, sdp_ip: IpAddr, expected_pt: u8) {
        self.sdp_ip = sdp_ip;
        self.expected_pt = expected_pt;
        if !self.latched {
            self.target = target;
        }
    }

    pub fn observe(&mut self, src: SocketAddr, pt: u8) -> bool {
        if pt != self.expected_pt {
            return false;
        }
        if !self.allow_any_source_ip && src.ip() != self.sdp_ip && src.ip() != self.sip_peer_ip {
            return false;
        }
        if self.target != src {
            if self.latched {
                self.switches = self.switches.saturating_add(1);
            }
            self.target = src;
        }
        self.latched = true;
        true
    }
}

pub fn dtmf_code(ch: char) -> Option<u8> {
    match ch {
        '0'..='9' => Some(ch as u8 - b'0'),
        '*' => Some(10),
        '#' => Some(11),
        'A'..='D' => Some(12 + ch as u8 - b'A'),
        'a'..='d' => Some(12 + ch.to_ascii_uppercase() as u8 - b'A'),
        _ => None,
    }
}

pub fn dtmf_char(code: u8) -> Option<char> {
    match code {
        0..=9 => Some((b'0' + code) as char),
        10 => Some('*'),
        11 => Some('#'),
        12..=15 => Some((b'A' + (code - 12)) as char),
        _ => None,
    }
}

/// RFC 4733 telephone-event payload (4 bytes): event, E/R/volume(0x0A), duration BE16 (in 8k samples).
pub fn dtmf_payload(code: u8, end: bool, duration_samples: u32) -> [u8; 4] {
    [code & 0x1F, if end { 0x80 } else { 0x00 } | 0x0A, (duration_samples >> 8) as u8, duration_samples as u8]
}

pub fn build_answer_sdp(local_ip: IpAddr, rtp_port: u16, pt: u8, codec: SipCodec, dtmf_pt: Option<u8>, hold: bool) -> String {
    let net = if local_ip.is_ipv4() { "IP4" } else { "IP6" };
    let dir = if hold { "a=sendonly" } else { "a=sendrecv" };
    let fmtp = match codec {
        SipCodec::Opus => format!("a=rtpmap:{pt} opus/48000/2\r\na=fmtp:{pt} useinbandfec=1\r\n"),
        SipCodec::Pcma => format!("a=rtpmap:{pt} PCMA/8000\r\n"),
        SipCodec::Pcmu => format!("a=rtpmap:{pt} PCMU/8000\r\n"),
    };
    let dtmf_fmt = dtmf_pt.map(|p| format!(" {p}")).unwrap_or_default();
    let dtmf_lines = match dtmf_pt {
        Some(p) => format!("a=rtpmap:{p} telephone-event/8000\r\na=fmtp:{p} 0-16\r\n"),
        None => String::new(),
    };
    format!(
        "v=0\r\no=- 1 1 IN {net} {local_ip}\r\ns=RuneCord SIP\r\nc=IN {net} {local_ip}\r\nt=0 0\r\n\
         m=audio {rtp_port} RTP/AVP {pt}{dtmf_fmt}\r\n{fmtp}{dtmf_lines}a=ptime:20\r\n{dir}\r\n"
    )
}
