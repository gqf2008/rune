//! Pure unit and headless UI tests for FreeSWITCH SIP + symmetric RTP.

use std::net::{IpAddr, SocketAddr};

use super::config::{SipAccountConfig, decode_config, encode_config};
use super::g711::{Downsampler48to8, G711, SipCodec, Upsampler8to48, alaw_encode_i16, ulaw_encode_i16};
use super::machine::{CallUiEffect, CallUiEvent, SipCallState, step_call_ui};
use super::sdp_rtp::{
    JitterBuffer, SymmetricTarget, build_answer_sdp, build_offer_sdp, build_rtp_packet, dtmf_char,
    dtmf_code, dtmf_payload, effective_media_ip, parse_answer_sdp, parse_rtp_packet,
};
use crate::{Pop, State};

fn ip(s: &str) -> IpAddr { s.parse().unwrap() }
fn sa(s: &str) -> SocketAddr { s.parse().unwrap() }

#[test]
fn g711_reference_silence_and_roundtrip_snr() {
    assert_eq!(alaw_encode_i16(0), 0xD5);
    assert_eq!(ulaw_encode_i16(0), 0xFF);
    assert_eq!(G711::Pcma.payload_type(), 8);
    assert_eq!(G711::Pcmu.payload_type(), 0);
    assert_eq!(G711::from_payload_type(8), Some(G711::Pcma));
    assert_eq!(G711::from_payload_type(0), Some(G711::Pcmu));
    assert_eq!(G711::from_payload_type(9), None);

    for codec in [G711::Pcma, G711::Pcmu] {
        let pcm: Vec<i16> = (0..1600)
            .map(|i| (f64::sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 8000.0) * 12000.0) as i16)
            .collect();
        let mut enc = Vec::new();
        codec.encode_i16(&pcm, &mut enc);
        assert_eq!(enc.len(), pcm.len());
        let mut dec = Vec::new();
        codec.decode_i16(&enc, &mut dec);
        assert_eq!(dec.len(), pcm.len());
        let mut sig = 0.0f64;
        let mut err = 0.0f64;
        for (a, b) in pcm.iter().zip(dec.iter()) {
            let a = *a as f64;
            let b = *b as f64;
            sig += a * a;
            err += (a - b) * (a - b);
        }
        let snr = 10.0 * (sig / err.max(1e-9)).log10();
        assert!(snr > 26.0, "{codec:?} roundtrip SNR too low: {snr:.1} dB");
    }
}

#[test]
fn resampling_ratios_and_tone_preservation() {
    let mut down = Downsampler48to8::new();
    let input: Vec<f32> = (0..4800)
        .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin() * 0.5)
        .collect();
    let mut out8k = Vec::new();
    down.process(&input, &mut out8k);
    assert!((out8k.len() as i32 - 800).abs() <= 4, "48k->8k ratio 6:1: got {}", out8k.len());
    // Settle first filter transient and check RMS ~ input RMS (low-pass passband for 1kHz).
    let tail = &out8k[40..];
    let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
    assert!((rms - 0.35).abs() < 0.06, "1kHz passband tone preserved after decimation, rms={rms}");

    let mut up = Upsampler8to48::new();
    let mut out48k = Vec::new();
    up.process(&out8k[..160], &mut out48k);
    assert_eq!(out48k.len(), 160 * 6);
}

#[test]
fn config_hex_roundtrip_redaction_and_malformed_input() {
    let cfg = SipAccountConfig {
        server_host: "fs.example.com".into(),
        sip_port: 5070,
        username: "1001".into(),
        password: "p@ss=中文🎉\nsecret".into(),
        display_name: "张三 Rune".into(),
        register_enabled: true,
        auto_answer: false,
        external_ip: "1.2.3.4".into(),
    };
    let dbg = format!("{cfg:?}");
    assert!(!dbg.contains("p@ss"), "Debug must redact SIP password: {dbg}");
    let encoded = encode_config(&cfg);
    assert!(encoded.contains("\n") && !encoded.contains("p@ss"));
    let decoded = decode_config(&encoded).expect("roundtrip decodes");
    assert_eq!(decoded, cfg);
    assert!(decoded.is_configured());
    assert_eq!(decoded.server_uri(), "sip:fs.example.com:5070");
    assert_eq!(decoded.dial_uri("3000"), "sip:3000@fs.example.com:5070");
    assert_eq!(decoded.dial_uri("1002@1.2.3.4"), "sip:1002@1.2.3.4");

    // Garbage lines and blank lines must not wipe valid keys.
    let messy = format!("\nthis line has no equals\n{encoded}unknown=7A7A\n");
    assert_eq!(decode_config(&messy), Some(cfg));
    assert_eq!(decode_config("pass=ZZZZ"), None);
}

#[test]
fn sdp_offer_answer_parsing_codecs_nat_and_bad_input() {
    let peer_ip = ip("203.0.113.10");
    let offer = build_offer_sdp(ip("192.168.1.9"), 49000, false);
    let m = parse_answer_sdp(&offer, peer_ip).expect("own offer parses");
    assert_eq!(m.port, 49000);
    assert_eq!(m.pt, 102);
    assert_eq!(m.codec, SipCodec::Opus);
    assert_eq!(m.dtmf_pt, Some(101));

    // PCMU preferred second offer with dynamic PT for telephone-event.
    let pc_mu_answer = "v=0\r\no=- 1 1 IN IP4 203.0.113.10\r\ns=Freeswitch\r\nc=IN IP4 203.0.113.10\r\nm=audio 31000 RTP/AVP 0 110\r\na=rtpmap:110 telephone-event/8000\r\n";
    let m2 = parse_answer_sdp(pc_mu_answer, peer_ip).expect("pcmu answer");
    assert_eq!(m2.codec, SipCodec::Pcmu);
    assert_eq!(m2.pt, 0);
    assert_eq!(m2.dtmf_pt, Some(110));

    // Private SDP IP behind public FreeSWITCH (NAT) falls back to SIP peer IP.
    let nat_sdp = "v=0\r\nm=audio 20000 RTP/AVP 8\r\nc=IN IP4 10.0.0.5\r\na=sendonly\r\n";
    let m3 = parse_answer_sdp(nat_sdp, peer_ip).expect("nat sdp");
    assert_eq!(m3.ip, peer_ip);
    assert!(m3.peer_send_only);
    assert_eq!(effective_media_ip(ip("10.0.0.5"), peer_ip), peer_ip);
    assert_eq!(effective_media_ip(ip("0.0.0.0"), peer_ip), peer_ip);

    // Port 0 (inactive m-line) rejected; non-ASCII garbage never panics.
    assert!(parse_answer_sdp("v=0\r\nm=audio 0 RTP/AVP 8\r\nc=IN IP4 1.2.3.4\r\n", peer_ip).is_err());
    assert!(parse_answer_sdp("中文🎉\r\n☃=🎉🎉\r\n🎉🎉🎉", peer_ip).is_err());

    let answer = build_answer_sdp(ip("192.168.1.9"), 49002, 8, SipCodec::Pcma, Some(101), false);
    assert!(answer.contains("m=audio 49002 RTP/AVP 8"));
    assert!(answer.contains("a=sendrecv"));
}

#[test]
fn rtp_packet_parse_handles_extensions_csrc_padding_and_rtcp() {
    let mut pkt = Vec::new();
    build_rtp_packet(8, true, 0x1234, 0xdead_beef, 0x1122_3344, &[1, 2, 3, 4], &mut pkt);
    let parsed = parse_rtp_packet(&pkt).expect("basic rtp");
    assert_eq!(parsed.pt, 8);
    assert!(parsed.marker);
    assert_eq!(parsed.seq, 0x1234);
    assert_eq!(parsed.ts, 0xdead_beef);
    assert_eq!(parsed.payload, &[1, 2, 3, 4]);

    // Build packet with 1 CSRC (CC=1), extension header (4 bytes header + 4 bytes ext data), 2 pad bytes.
    let mut ext = Vec::new();
    ext.push(0xB1); // V=2, X=1, P=1, CC=1
    ext.push(0x08);
    ext.extend_from_slice(&[0, 7]); // seq 7
    ext.extend_from_slice(&[0, 0, 0, 160]); // ts 160
    ext.extend_from_slice(&[1, 2, 3, 4]); // ssrc
    ext.extend_from_slice(&[9, 9, 9, 9]); // 1 CSRC
    ext.extend_from_slice(&[0xBE, 0xDE, 0x00, 0x01, 0xDE, 0xAD, 0xBE, 0xEF]); // ext header (1 word) + 1 word data
    ext.extend_from_slice(&[0xAA, 0x55]); // payload
    ext.extend_from_slice(&[0x00, 0x02]); // 2 bytes padding (last byte = pad count)
    let p = parse_rtp_packet(&ext).expect("csrc+ext+pad");
    assert_eq!(p.seq, 7);
    assert_eq!(p.payload, &[0xAA, 0x55]);

    // RTCP packet (SR=200 -> raw PT = 72) must be rejected by RTP parser (RFC 5761).
    let mut rtcp = pkt.clone();
    rtcp[1] = 200 & 0x7F;
    assert!(parse_rtp_packet(&rtcp).is_none());
    assert!(parse_rtp_packet(&[0x40, 8, 0, 1]).is_none());
    assert!(parse_rtp_packet(&pkt[..8]).is_none());
}

#[test]
fn jitter_buffer_reorder_loss_dedup_and_reset() {
    let silence = vec![0xD5u8; 160];
    let mut jb = JitterBuffer::new();
    assert_eq!(jb.pop_frame(&silence).1, 0);
    // Push 10, 11, 12 out of order.
    assert!(jb.push(11, &[11u8]));
    assert!(jb.push(10, &[10u8]));
    assert!(jb.push(12, &[12u8]));
    assert!(!jb.push(11, &[11u8]), "duplicate rejected");
    assert!(!jb.is_empty_hint());
    assert_eq!(jb.pop_frame(&silence).0[0], 10);
    assert_eq!(jb.pop_frame(&silence).0[0], 11);
    assert_eq!(jb.pop_frame(&silence).0[0], 12);
    assert!(jb.push(14, &[14u8]), "future seq accepted");
    // Seq 13 missing: first pop emits PLC silence (grace tick), second pop skips gap and returns 14 with lost=1.
    assert_eq!(jb.pop_frame(&silence).0, silence);
    let (got, lost) = jb.pop_frame(&silence);
    assert_eq!(got[0], 14);
    assert_eq!(lost, 1);
    assert!(!jb.push(12, &[12u8]), "late seq after playout rejected");

    jb.reset();
    assert!(jb.is_empty_hint());
    for s in [500u16, 501, 502] {
        jb.push(s, &[(s - 400) as u8]);
    }
    assert_eq!(jb.pop_frame(&silence).0[0], 100, "after reset starts cleanly at first seq 500");
}

#[test]
fn symmetric_rtp_latches_and_rebinds_on_nat_rebinding() {
    let mut sym = SymmetricTarget::new(sa("203.0.113.10:30000"), ip("203.0.113.10"), ip("203.0.113.10"), 8, false);
    assert!(!sym.is_latched());
    assert_eq!(sym.send_target(), sa("203.0.113.10:30000"));
    // Wrong payload type (DTMF PT 101) must not latch destination.
    assert!(!sym.observe(sa("203.0.113.10:41234"), 101));
    assert!(!sym.is_latched());
    // Foreign IP rejected unless allow_any_source_ip.
    assert!(!sym.observe(sa("198.51.100.99:30000"), 8));
    // Expected audio PT from server IP (different source port than SDP advertised) -> latch.
    assert!(sym.observe(sa("203.0.113.10:41234"), 8));
    assert!(sym.is_latched());
    assert_eq!(sym.send_target(), sa("203.0.113.10:41234"));
    assert_eq!(sym.switches(), 0);
    // NAT rebinding (new source port) re-latches and counts switch.
    assert!(sym.observe(sa("203.0.113.10:41999"), 8));
    assert_eq!(sym.send_target(), sa("203.0.113.10:41999"));
    assert_eq!(sym.switches(), 1);
    // SDP update while latched does not clobber learned port; before latch it updates target.
    sym.update_remote(sa("203.0.113.10:55555"), ip("203.0.113.10"), 0);
    assert_eq!(sym.send_target(), sa("203.0.113.10:41999"));
    assert!(!sym.observe(sa("203.0.113.10:41999"), 8), "old PT 8 no longer expected after update to PT 0");
    assert!(sym.observe(sa("203.0.113.10:41999"), 0));
}

#[test]
fn dtmf_codes_and_payload_format() {
    assert_eq!(dtmf_code('0'), Some(0));
    assert_eq!(dtmf_code('9'), Some(9));
    assert_eq!(dtmf_code('*'), Some(10));
    assert_eq!(dtmf_code('#'), Some(11));
    assert_eq!(dtmf_code('A'), Some(12));
    assert_eq!(dtmf_code('d'), Some(15));
    assert_eq!(dtmf_code('x'), None);
    assert_eq!(dtmf_char(11), Some('#'));
    assert_eq!(dtmf_char(16), None);
    assert_eq!(dtmf_payload(5, true, 800), [5, 0x8A, 0x03, 0x20]);
    assert_eq!(dtmf_payload(5, false, 160), [5, 0x0A, 0x00, 0xA0]);
}

#[test]
fn call_ui_state_machine_transitions_and_busy_guard() {
    let mut st = SipCallState::Idle;
    assert!(step_call_ui(&mut st, CallUiEvent::Dial { target: " 3000 ".into() })
        == vec![CallUiEffect::StartInvite { target: "3000".into() }]);
    assert_eq!(st, SipCallState::Dialing { target: "3000".into() });
    // Busy: second dial and extra incoming both ignored.
    assert!(step_call_ui(&mut st, CallUiEvent::Dial { target: "1001".into() }).is_empty());
    assert!(step_call_ui(&mut st, CallUiEvent::Incoming { from_uri: "sip:1002@fs".into(), from_display: "Bob".into() }).is_empty());

    step_call_ui(&mut st, CallUiEvent::OutgoingEarlyMedia { peer: "3000".into() });
    assert!(st.is_active_audio(), "183 early media enables speaker/mic stats");
    step_call_ui(&mut st, CallUiEvent::OutgoingAnswered { peer: "3000".into() });
    assert!(matches!(st, SipCallState::Active { outgoing: true, early_media_only: false, .. }));
    assert!(step_call_ui(&mut st, CallUiEvent::HangupRequested) == vec![CallUiEffect::Hangup]);
    assert!(matches!(st, SipCallState::Ending { .. }));
    step_call_ui(&mut st, CallUiEvent::Ended { reason: "本端挂断".into(), now: 100.0 });
    assert!(matches!(st, SipCallState::Failed { .. }));
    step_call_ui(&mut st, CallUiEvent::DismissBanner);
    assert_eq!(st, SipCallState::Idle);

    // Incoming call flow: ring -> answer -> hangup and ring -> reject.
    assert!(step_call_ui(&mut st, CallUiEvent::Incoming { from_uri: "sip:1002@fs".into(), from_display: "Bob".into() }).is_empty());
    assert!(matches!(st, SipCallState::IncomingRinging { .. }));
    assert_eq!(st.peer_label(), "Bob");
    assert_eq!(step_call_ui(&mut st, CallUiEvent::AnswerRequested { peer: "Bob".into() }), vec![CallUiEffect::Answer]);
    assert!(matches!(st, SipCallState::Active { outgoing: false, .. }));

    let mut st2 = SipCallState::Idle;
    step_call_ui(&mut st2, CallUiEvent::Incoming { from_uri: "sip:1003@fs".into(), from_display: String::new() });
    assert_eq!(step_call_ui(&mut st2, CallUiEvent::RejectRequested), vec![CallUiEffect::Reject, CallUiEffect::ReleaseMedia]);
    assert_eq!(st2, SipCallState::Idle);
    // Stale Ended on Idle is a no-op.
    assert!(step_call_ui(&mut st2, CallUiEvent::Ended { reason: "x".into(), now: 1.0 }).is_empty());
    assert_eq!(st2, SipCallState::Idle);
}

#[test]
fn sip_modal_and_incoming_banner_mount_and_respond_in_headless_ui() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut s = State::default();
    s.sip_open_modal();
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    for key in ["sip-quick-echo", "sip-quick-conf", "sip-call-btn", "sip-pad-5", "sip-pad-star", "sip-pad-hash", "sip-close", "sip-open-account"] {
        assert!(rt.find(key).is_some(), "expected SIP dialer key {key} mounted");
    }
    for absent in ["sip-server-input", "sip-port-input", "sip-user-input", "sip-pass-input", "sip-save-btn"] {
        assert!(rt.find(absent).is_none(), "clean dialer must not mount account field {absent} (avoids IME popup)");
    }

    // Dial pad tap while idle appends to target input.
    let (x, y) = rt.find("sip-pad-5").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sip.target_edit.text.ends_with('5'), "pad digit appended: {}", rt.state.sip.target_edit.text);

    // Gear opens secondary SIP account page which carries the account fields.
    let (x, y) = rt.find("sip-open-account").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_eq!(rt.state.pop, Pop::SipAccount);
    for key in ["sip-server-input", "sip-port-input", "sip-user-input", "sip-pass-input", "sip-save-btn", "sip-account-back"] {
        assert!(rt.find(key).is_some(), "account page key {key} mounted");
    }
    let (x, y) = rt.find("sip-close").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pop, Pop::None);

    // Incoming call while on chat screen mounts global banner and reject works.
    let mut s2 = State::default();
    s2.sip.call = SipCallState::IncomingRinging { from_uri: "sip:1002@fs.example.com".into(), from_display: "1002".into() };
    let mut rt2 = rune::Runtime::new(s2, crate::view, (440.0, 744.0), env);
    rt2.frame(0.0);
    assert!(rt2.find("sip-incoming-banner").is_some());
    let (x, y) = rt2.find("sip-reject-btn").unwrap();
    rt2.pointer_down(x, y);
    rt2.pointer_up(x, y);
    rt2.frame(1.0 / 60.0);
    assert_eq!(rt2.state.sip.call, SipCallState::Idle);

    // Active P2P call shows floating pill on chat screen; tapping restores full-screen P2P stage.
    let mut s3 = State::default();
    s3.sip.call = SipCallState::Active { peer: "sip:3000@203.0.113.10:5060".into(), outgoing: true, early_media_only: false };
    let mut rt3 = rune::Runtime::new(s3, crate::view, (440.0, 744.0), env);
    rt3.frame(0.0);
    let (x, y) = rt3.find("sip-active-pill").expect("active pill mounted").into();
    rt3.pointer_down(x, y);
    rt3.pointer_up(x, y);
    rt3.frame(1.0 / 60.0);
    assert_eq!(rt3.state.pop, Pop::None);
    assert!(rt3.state.sip.p2p_stage);
    assert!(rt3.find("sip-p2p-stage").is_some());
}

#[test]
fn codec_and_rtp_buffers_overwrite_without_growing_across_500_frames() {
    for codec in [G711::Pcma, G711::Pcmu] {
        let pcm = [1234i16; 160];
        let mut g711 = Vec::new();
        let mut pkt = Vec::new();
        for i in 0..500u16 {
            codec.encode_i16(&pcm, &mut g711);
            assert_eq!(g711.len(), 160, "g711 buffer must overwrite, not append");
            build_rtp_packet(codec.payload_type(), i == 0, i, (i as u32) * 160, 0x1234, &g711, &mut pkt);
            assert_eq!(pkt.len(), 172, "RTP datagram must stay 172 bytes (OS MTU safe)");
        }
    }
}

#[test]
fn opus_rs_encode_decode_roundtrip_and_sdp_preference() {
    use opus_rs::{Application, OpusDecoder, OpusEncoder};
    let mut enc = OpusEncoder::new(48_000, 1, Application::Voip).expect("opus encoder");
    enc.bitrate_bps = 32_000;
    enc.use_cbr = false;
    let mut dec = OpusDecoder::new(48_000, 1).expect("opus decoder");
    let mut out_bytes = [0u8; 4000];
    let mut pcm = vec![0.0f32; 5760];
    let mut last_corr_rms = 0.0f32;
    for f in 0..50usize {
        let input: Vec<f32> = (0..960)
            .map(|i| ((2.0 * std::f32::consts::PI * 1000.0 * (f * 960 + i) as f32 / 48_000.0).sin()) * 0.3)
            .collect();
        let n_bytes = enc.encode(&input, 960, &mut out_bytes).expect("encode frame");
        assert!(n_bytes > 10 && n_bytes < 400);
        let decoded = dec.decode(&out_bytes[..n_bytes], 5760, &mut pcm).expect("decode frame");
        if f >= 5 {
            assert_eq!(decoded, 960, "20ms 48k frame decodes to 960 samples");
            let mut dot = 0.0f32;
            let mut e_in = 0.0f32;
            let mut e_out = 0.0f32;
            for i in 0..960 {
                dot += input[i] * pcm[i];
                e_in += input[i] * input[i];
                e_out += pcm[i] * pcm[i];
            }
            let corr = dot / (e_in * e_out).sqrt().max(1e-6);
            assert!(corr.abs() > 0.85, "decoded signal correlates with source tone, got {corr}");
            last_corr_rms = corr.abs();
        }
    }
    assert!(last_corr_rms > 0.85);

    // Answer listing PCMA first and Opus later still selects Opus (offerer preference).
    let fs_answer = "v=0\r\no=- 1 1 IN IP4 203.0.113.10\r\ns=FreeSWITCH\r\nc=IN IP4 203.0.113.10\r\nt=0 0\r\n\
        m=audio 5140 RTP/AVP 8 102 101\r\na=rtpmap:8 PCMA/8000\r\na=rtpmap:102 opus/48000/2\r\na=rtpmap:101 telephone-event/8000\r\n";
    let m = parse_answer_sdp(fs_answer, ip("203.0.113.10")).expect("opus answer parse");
    assert_eq!(m.codec, SipCodec::Opus);
    assert_eq!(m.pt, 102);
    assert_eq!(m.dtmf_pt, Some(101));

    let ans_opus = build_answer_sdp(ip("192.168.1.9"), 49002, 102, SipCodec::Opus, Some(101), false);
    assert!(ans_opus.contains("a=rtpmap:102 opus/48000/2"));
    assert!(ans_opus.contains("m=audio 49002 RTP/AVP 102 101"));
}

#[test]
fn opus_standard_silence_frame_decodes_cleanly() {
    use opus_rs::OpusDecoder;
    let mut dec = OpusDecoder::new(48_000, 1).expect("dec");
    let mut pcm = vec![0.0f32; 5760];
    let sil = [0xF8u8, 0xFF, 0xFE];
    let n = dec.decode(&sil, 5760, &mut pcm).expect("standard opus silence decodes");
    assert!(n == 960 || n == 480 || n == 240, "unexpected decoded samples {n}");
}

#[test]
fn sip_modal_ringing_incoming_shows_answer_and_reject_buttons() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut s = State::default();
    s.sip_open_modal();
    s.sip.call = SipCallState::IncomingRinging { from_uri: "sip:1002@fs.example.com".into(), from_display: "1002".into() };
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    assert!(rt.find("sip-panel-answer-btn").is_some(), "in-modal answer button mounted");
    assert!(rt.find("sip-panel-reject-btn").is_some(), "in-modal reject button mounted");
    let (x, y) = rt.find("sip-panel-reject-btn").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sip.call, SipCallState::Idle);
}

#[test]
fn terminated_reason_maps_bye_direction_from_our_role() {
    use rsipstack::dialog::dialog::TerminatedReason as R;
    assert_eq!(super::call_flow::reason_cn(&R::UacBye, false), "对方挂断");
    assert_eq!(super::call_flow::reason_cn(&R::UasBye, true), "对方挂断");
    assert_eq!(super::call_flow::reason_cn(&R::UacBye, true), "本端挂断");
    assert_eq!(super::call_flow::reason_cn(&R::UasBye, false), "本端挂断");
    assert_eq!(super::call_flow::reason_cn(&R::UacCancel, false), "对方取消呼叫");
}

#[test]
fn friendly_labels_and_voice_channel_mapping() {
    assert_eq!(super::friendly_peer_label("sip:9196@203.0.113.10:8050"), "回声测试");
    assert_eq!(super::friendly_peer_label("<sip:3000@203.0.113.10>"), "电话会议室");
    assert_eq!(super::friendly_peer_label("sip:1001@203.0.113.10:8050;transport=udp"), "分机 1001");
    assert_eq!(super::friendly_peer_label("sip:1002@203.0.113.10:5060"), "1002");
    assert_eq!(super::friendly_peer_label(""), "SIP 联系人");
    assert_eq!(super::voice_channel_sip_target("vc-pair"), "1001");
    assert_eq!(super::voice_channel_sip_target("vc-tea"), "3000");
    assert_eq!(super::p2p_target_for_channel("ch-general"), "1001");
}

#[test]
fn header_phone_opens_p2p_stage_and_controls_work() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let s = State::default();
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    let (x, y) = rt.find("header-call-btn").expect("header phone icon mounted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sip.p2p_stage && rt.state.sip.call.is_busy());
    assert_eq!(rt.state.pop, Pop::None, "P2P call goes straight to stage, not SIP modal");
    for key in ["sip-p2p-stage", "sip-stage-leave", "sip-stage-mute", "sip-stage-deafen", "sip-stage-speaker", "sip-stage-more"] {
        assert!(rt.find(key).is_some(), "P2P stage key {key} mounted");
    }

    // Deafen toggles deafen flag without permanently overwriting manual mute flag.
    let (x, y) = rt.find("sip-stage-deafen").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(rt.state.sip.deafened && !rt.state.sip.muted);
    let (x, y) = rt.find("sip-stage-deafen").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.06);
    assert!(!rt.state.sip.deafened);

    // Speaker / earpiece route toggle.
    let (x, y) = rt.find("sip-stage-speaker").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.07);
    assert!(!rt.state.sip.speaker_on);

    // Hold lives in secondary More menu.
    assert!(rt.find("sip-menu-hold").is_none());
    let (x, y) = rt.find("sip-stage-more").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.08);
    assert!(rt.find("sip-menu-hold").is_some());
    let (x, y) = rt.find("sip-menu-hold").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.09);
    assert!(rt.state.sip.hold);

    // Hangup returns to chat and resets stage flags.
    let (x, y) = rt.find("sip-stage-leave").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert!(!rt.state.sip.p2p_stage && rt.state.sip.voice_room.is_none());
    assert!(rt.find("chat-column-root").is_some());
}

#[test]
fn local_call_record_bubble_and_ringtone_cycle() {
    let mut s = State::default();
    super::push_local_call_record(&mut s, true, 75, "电话会议室", true, "本端挂断");
    let last = s.cur_channel().msgs.last().unwrap();
    assert!(last.body.contains("本地通话记录") && last.body.contains("01:15") && last.body.contains("电话会议室"));

    super::push_local_call_record(&mut s, false, 0, "分机 1001", false, "无人接听");
    let last = s.cur_channel().msgs.last().unwrap();
    assert!(last.body.contains("未接听") && last.body.contains("分机 1001"));

    let cycle = super::ringtone::build_ring_cycle(48_000);
    assert_eq!(cycle.len(), (48_000.0 * 2.4) as usize * 2);
    let peak = cycle.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
    assert!(peak > 0.1 && peak <= 1.0, "ringtone peak {peak}");
}

#[test]
fn settings_page_exposes_sip_account_entry() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut s = State::default();
    s.pop = Pop::Settings;
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 1400.0), env);
    rt.frame(0.0);
    assert!(rt.find("settings-open-sip").is_some(), "SIP account settings row mounted in settings card");
    let mut s2 = State::default();
    s2.pop = Pop::SipAccount;
    let mut rt2 = rune::Runtime::new(s2, crate::view, (440.0, 900.0), env);
    rt2.frame(0.0);
    for key in ["sip-server-input", "sip-pass-input", "sip-save-btn", "sip-account-back"] {
        assert!(rt2.find(key).is_some(), "account page key {key} mounted");
    }
}

#[test]
fn leave_and_answer_voice_stage_state_cleanup() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    s.sip_join_voice_channel(0, &mut tx);
    assert!(s.sip.voice_room.is_some() && s.voice.is_some() && s.sip.call.is_busy());
    assert_eq!(s.pop, Pop::None);

    // Simulate incoming call resetting stage flags and landing on P2P stage after answer.
    s.sip.call = SipCallState::IncomingRinging { from_uri: "sip:1002@203.0.113.10".into(), from_display: String::new() };
    s.sip_answer_call(&mut tx);
    assert!(s.sip.p2p_stage && s.sip.voice_room.is_none() && s.pop == Pop::None);

    s.sip_leave_stage(&mut tx);
    assert_eq!(s.sip.voice_room, None);
    assert_eq!(s.voice, None);
    assert!(!s.sip.p2p_stage && !s.voice_ui.room_view);
    assert!(!s.sip.call.is_busy());
}

#[test]
fn compact_voice_bar_suppresses_duplicate_active_pill() {
    let env = rune::Env::default();
    let make_voice_state = |room_view: bool| {
        let mut s = State::default();
        let mut tx = rune::Tx::at(0.0);
        s.sip_join_voice_channel(0, &mut tx);
        s.voice_ui.room_view = room_view;
        assert!(s.voice.is_some() && s.sip.voice_room.is_some());
        s
    };

    // Inside the voice room stage: full stage controls only, no floating pill.
    let mut rt = rune::Runtime::new(make_voice_state(true), crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    assert!(rt.find("voice-stage-root").is_some());
    assert!(rt.find("sip-active-pill").is_none());

    // Back in text chat with a live voice room: compact bar only, no overlapping floating pill.
    let mut rt2 = rune::Runtime::new(make_voice_state(false), crate::view, (440.0, 744.0), env);
    rt2.frame(0.0);
    assert!(rt2.find("compact-voice-bar").is_some(), "compact voice bar shown in text chat");
    assert!(rt2.find("sip-active-pill").is_none(), "no duplicate floating pill over chat text");

    // P2P calls (no voice room) still expose the minimized floating pill.
    let mut p2p = State::default();
    p2p.sip.call = SipCallState::Active { peer: "sip:1001@203.0.113.10:5060".into(), outgoing: true, early_media_only: false };
    let mut rt3 = rune::Runtime::new(p2p, crate::view, (440.0, 744.0), env);
    rt3.frame(0.0);
    assert!(rt3.find("sip-active-pill").is_some());
}
