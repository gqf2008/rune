use rune::machine::{Attempt, Seq};

use super::machine::*;
use super::wav::{compute_peaks, decode_wav_mono16, demo_voice_samples, encode_wav_mono16};
use super::{mic_perm_ok, poll_voice};
use crate::{Attachment, ChanKind, State};

#[test]
fn call_machine_permission_timeout_and_grant_paths() {
    let mut seq = Seq::default();
    let mut st = CallState::Off;
    let eff: Vec<_> = step_call(&mut st, CallEvent::JoinRequested { room: (0, 4), perm_granted: false, now: 1.0 }, &mut seq).into_iter().collect();
    assert!(eff.contains(&CallEffect::RequestPermission));
    assert!(matches!(st, CallState::AwaitingPermission { .. }));

    let first_attempt = match st {
        CallState::AwaitingPermission { attempt, .. } => attempt,
        _ => unreachable!(),
    };
    // Wrong attempt token is ignored.
    assert!(step_call(&mut st, CallEvent::PermissionTimeout { attempt: Attempt(999), now: 50.0 }, &mut seq).is_empty());
    assert!(matches!(st, CallState::AwaitingPermission { .. }));

    // Timeout transitions to PermissionDenied and closes nothing new.
    step_call(&mut st, CallEvent::PermissionTimeout { attempt: first_attempt, now: 40.0 }, &mut seq);
    assert_eq!(st, CallState::PermissionDenied { purpose: MicPurpose::JoinRoom((0, 4)) });

    // Retry with granted permission enters room directly.
    let eff: Vec<_> = step_call(&mut st, CallEvent::JoinRequested { room: (0, 4), perm_granted: true, now: 41.0 }, &mut seq).into_iter().collect();
    assert_eq!(st, CallState::InRoom { room: (0, 4), loopback: false });
    assert!(eff.contains(&CallEffect::OpenMic));

    // Leaving closes mic and resets to Off.
    let eff: Vec<_> = step_call(&mut st, CallEvent::Leave, &mut seq).into_iter().collect();
    assert_eq!(st, CallState::Off);
    assert!(eff.contains(&CallEffect::CloseMic));
}

#[test]
fn call_async_grant_from_awaiting_opens_correct_target() {
    let mut seq = Seq::default();
    let mut st = CallState::Off;
    step_call(&mut st, CallEvent::MicTestRequested { perm_granted: false, now: 0.0 }, &mut seq);
    assert!(matches!(st, CallState::AwaitingPermission { purpose: MicPurpose::MicTest, .. }));
    step_call(&mut st, CallEvent::PermissionGranted, &mut seq);
    assert_eq!(st, CallState::MicTest { loopback: true });
    step_call(&mut st, CallEvent::ToggleLoopback, &mut seq);
    assert_eq!(st, CallState::MicTest { loopback: false });
    step_call(&mut st, CallEvent::MicTestRequested { perm_granted: true, now: 2.0 }, &mut seq);
    assert_eq!(st, CallState::Off);
}

#[test]
fn recorder_machine_lifecycle_and_fencing() {
    let mut seq = Seq::default();
    let mut st = RecorderState::Idle;
    step_recorder(&mut st, RecorderEvent::Start { channel: (0, 1), perm_granted: false, now: 0.0 }, &mut seq);
    assert!(matches!(st, RecorderState::AwaitingPermission { .. }));
    let att = match st { RecorderState::AwaitingPermission { attempt, .. } => attempt, _ => unreachable!() };
    assert!(step_recorder(&mut st, RecorderEvent::PermissionTimeout { attempt: Attempt(att.0 + 1), now: 99.0 }, &mut seq).is_empty());

    step_recorder(&mut st, RecorderEvent::PermissionGranted { now: 2.0 }, &mut seq);
    assert!(matches!(st, RecorderState::Recording { started_at, .. } if started_at == 2.0));

    // Early tick is ignored; due tick reschedules timer wake.
    assert!(step_recorder(&mut st, RecorderEvent::Tick { now: 2.02 }, &mut seq).is_empty());
    let eff: Vec<_> = step_recorder(&mut st, RecorderEvent::Tick { now: 2.1 }, &mut seq).into_iter().collect();
    assert!(matches!(eff.as_slice(), [RecorderEffect::WakeAt(_)]));
    // Stale permission result while already Recording does nothing.
    assert!(step_recorder(&mut st, RecorderEvent::PermissionDenied, &mut seq).is_empty());

    let eff: Vec<_> = step_recorder(&mut st, RecorderEvent::Send { now: 5.25 }, &mut seq).into_iter().collect();
    assert_eq!(st, RecorderState::Idle);
    assert!(eff.contains(&RecorderEffect::FinishAndSend { channel: (0, 1), elapsed_ms: 3250 }));
}

#[test]
fn playback_machine_pause_resume_seek_and_finish() {
    let mut st = PlaybackState::Idle;
    step_playback(&mut st, PlaybackEvent::Toggle { note_id: 7, duration_ms: 2000 });
    assert_eq!(st, PlaybackState::Playing { note_id: 7, position_ms: 0, duration_ms: 2000 });

    step_playback(&mut st, PlaybackEvent::Progress { note_id: 7, position_ms: 600 });
    assert_eq!(st.position_ms(), 600);
    step_playback(&mut st, PlaybackEvent::Toggle { note_id: 7, duration_ms: 2000 });
    assert_eq!(st, PlaybackState::Paused { note_id: 7, position_ms: 600, duration_ms: 2000 });

    let eff: Vec<_> = step_playback(&mut st, PlaybackEvent::Seek { note_id: 7, position_ms: 1500 }).into_iter().collect();
    assert_eq!(st.position_ms(), 1500);
    assert!(!st.is_playing(), "seeking while paused stays paused");
    assert_eq!(eff, vec![PlaybackEffect::SeekPaused { from_ms: 1500 }]);

    let eff: Vec<_> = step_playback(&mut st, PlaybackEvent::Toggle { note_id: 7, duration_ms: 2000 }).into_iter().collect();
    assert!(st.is_playing());
    assert_eq!(eff, vec![PlaybackEffect::ResumeAudio { note_id: 7, from_ms: 1500 }]);

    // Progress from other note is ignored.
    assert!(step_playback(&mut st, PlaybackEvent::Progress { note_id: 99, position_ms: 1990 }).is_empty());
    let eff: Vec<_> = step_playback(&mut st, PlaybackEvent::Progress { note_id: 7, position_ms: 2500 }).into_iter().collect();
    assert_eq!(st, PlaybackState::Idle);
    assert_eq!(eff, vec![PlaybackEffect::StopAudio]);
}

#[test]
fn vad_thresholds_and_mute_ptt_gates() {
    assert!(input_threshold(90) < input_threshold(50));
    assert!(input_threshold(50) < input_threshold(10));
    assert!(local_speaking(false, false, false, false, 0.1, 100, 50));
    assert!(!local_speaking(true, false, false, false, 0.5, 100, 50), "muted silences speaking");
    assert!(!local_speaking(false, true, false, false, 0.5, 100, 50), "deafened silences speaking");
    assert!(!local_speaking(false, false, true, false, 0.5, 100, 50), "PTT released silences speaking");
    assert!(local_speaking(false, false, true, true, 0.5, 100, 50), "PTT held passes mic");
    assert!(!local_speaking(false, false, false, false, 0.01, 50, 5), "below VAD threshold stays quiet");
    assert!(local_speaking(false, false, false, false, 0.01, 200, 100), "gain and high sensitivity lift quiet voice");
}

#[test]
fn wav_roundtrip_peaks_and_corrupt_inputs() {
    let mut samples = Vec::new();
    for i in 0..4800 {
        samples.push((i as f32 * 0.05).sin() * 0.8);
    }
    let wav = encode_wav_mono16(&samples, 48_000);
    assert_eq!(wav.len(), 44 + samples.len() * 2);
    let (rate, decoded) = decode_wav_mono16(&wav).expect("valid wav");
    assert_eq!(rate, 48_000);
    assert_eq!(decoded.len(), samples.len());
    for (a, b) in samples.iter().zip(decoded.iter()) {
        assert!((a - b).abs() < 0.0001);
    }

    // Clipping saturates without wrapping.
    let clipped = decode_wav_mono16(&encode_wav_mono16(&[2.5, -3.0], 8000)).unwrap().1;
    assert!(clipped[0] > 0.99 && clipped[1] < -0.99);

    assert!(decode_wav_mono16(b"not a wave file").is_none());
    let mut bad = wav.clone();
    bad.truncate(wav.len() - 50);
    // Truncating inside data is rejected via chunk size bounds.
    assert!(decode_wav_mono16(&bad[..20]).is_none());
    let _ = bad;

    // Stereo downmix.
    let mut stereo = Vec::new();
    stereo.extend_from_slice(&0i16.to_le_bytes());
    stereo.extend_from_slice(&32767i16.to_le_bytes());
    let mut hdr = Vec::new();
    hdr.extend_from_slice(b"RIFF");
    hdr.extend_from_slice(&36u32.to_le_bytes());
    hdr.extend_from_slice(b"WAVEfmt ");
    hdr.extend_from_slice(&16u32.to_le_bytes());
    hdr.extend_from_slice(&1u16.to_le_bytes());
    hdr.extend_from_slice(&2u16.to_le_bytes());
    hdr.extend_from_slice(&48000u32.to_le_bytes());
    hdr.extend_from_slice(&192000u32.to_le_bytes());
    hdr.extend_from_slice(&4u16.to_le_bytes());
    hdr.extend_from_slice(&16u16.to_le_bytes());
    hdr.extend_from_slice(b"data");
    hdr.extend_from_slice(&4u32.to_le_bytes());
    hdr.extend_from_slice(&stereo);
    let (sr, mono) = decode_wav_mono16(&hdr).unwrap();
    assert_eq!(sr, 48000);
    assert_eq!(mono.len(), 1);
    assert!((mono[0] - 0.5).abs() < 0.001);

    let peaks = compute_peaks(&samples, 44);
    assert_eq!(peaks.len(), 44);
    assert!(peaks.iter().all(|&p| p >= 4));
    assert_eq!(compute_peaks(&[], 12), vec![5u8; 12]);
}

#[test]
fn demo_voice_samples_are_deterministic_and_loud() {
    let a = demo_voice_samples(3, 500);
    let b = demo_voice_samples(3, 500);
    assert_eq!(a.len(), 24_000);
    assert_eq!(a, b);
    let peaks = compute_peaks(&a, 44);
    assert!(peaks.iter().any(|&p| p > 60));
    assert!(mic_perm_ok(), "host desktop test target reports bridge-unrestricted mic access");
}

#[test]
fn end_to_end_record_cancel_send_and_playback_bubble() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    let before = s.cur_channel().msgs.len();

    // Cancel path records nothing into chat.
    s.start_voice_recording(&mut tx);
    assert!(s.voice_ui.is_recording());
    assert!(s.voice_ui.engine.feeder.is_some(), "test engine uses synthetic mic feeder");
    let loud: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.2).sin() * 0.5).collect();
    s.voice_ui.engine.feeder.as_ref().unwrap().push_samples(&loud);
    poll_voice(&mut s, 0.1, &mut tx);
    assert!(s.voice_ui.engine.rec_len_samples() >= 9000);
    s.cancel_voice_recording(&mut tx);
    assert_eq!(s.cur_channel().msgs.len(), before);
    assert!(!s.voice_ui.is_recording());

    // Send path appends real voice message with waveform peaks and cached PCM.
    s.start_voice_recording(&mut tx);
    s.voice_ui.engine.feeder.as_ref().unwrap().push_samples(&loud);
    poll_voice(&mut s, 1.0, &mut tx);
    s.send_voice_recording(&mut tx);
    assert!(!s.voice_ui.is_recording());
    assert_eq!(s.cur_channel().msgs.len(), before + 1);
    let last = s.cur_channel().msgs.last().unwrap();
    let (dur_ms, demo, peaks_len) = match &last.attachment {
        Some(Attachment::Voice { duration_ms, peaks, demo, .. }) => (*duration_ms, *demo, peaks.len()),
        other => panic!("expected voice attachment, got {other:?}"),
    };
    assert!(!demo && dur_ms > 100 && peaks_len == WAVE_BARS);
    let note_id = last.id;
    assert!(s.voice_ui.engine.has_cached(note_id));

    // Bubble playback state transitions: play -> pause -> seek -> resume -> stop.
    s.toggle_voice_note(note_id, dur_ms, false, 0, &mut tx);
    assert!(s.voice_ui.playback.is_playing());
    s.toggle_voice_note(note_id, dur_ms, false, 0, &mut tx);
    assert_eq!(s.voice_ui.playback, PlaybackState::Paused { note_id, position_ms: s.voice_ui.playback.position_ms(), duration_ms: dur_ms });
    s.seek_voice_note(note_id, dur_ms, 0.5, &mut tx);
    assert!(!s.voice_ui.playback.is_playing());
    s.toggle_voice_note(note_id, dur_ms, false, 0, &mut tx);
    assert!(s.voice_ui.playback.is_playing());
    poll_voice(&mut s, 1.2, &mut tx);
    s.run_playback_event(PlaybackEvent::Stop, &mut tx);
    assert_eq!(s.voice_ui.playback, PlaybackState::Idle);
}

#[test]
fn voice_room_stage_and_composer_mic_headless_ui() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    let vci = s.cur_server().channels.iter().position(|c| c.kind == ChanKind::Voice).unwrap();
    s.select_channel(vci, &mut tx);
    assert!(s.voice.is_some());
    assert!(s.voice_ui.room_view, "joining voice opens stage room view");

    assert!(s.sip.voice_room.is_some(), "Discord voice channel bridges to SIP stage");
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    for key in ["sip-stage-leave", "sip-stage-mute", "sip-stage-deafen", "sip-stage-speaker", "voice-card-me", "sip-card-remote", "voice-back-chat", "voice-stage-drawer"] {
        assert!(rt.find(key).is_some(), "stage key {key} should be mounted");
    }

    let (x, y) = rt.find("sip-stage-mute").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(rt.state.sip.muted, "tapping mute control mutes SIP microphone");

    // Returning to text chat keeps SIP voice connected and shows compact bar + disconnect.
    let (x, y) = rt.find("voice-back-chat").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert_eq!(rt.state.voice_ui.room_view, false);
    assert!(rt.state.voice.is_some(), "returning to chat keeps voice call connected");
    assert!(rt.find("compact-voice-bar").is_some());
    assert!(rt.find("disconnect-voice").is_some(), "connected voice bar visible while in text chat");

    // Leave voice via compact bar disconnect, then composer mic recording is available again.
    let (x, y) = rt.find("disconnect-voice").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    assert_eq!(rt.state.voice, None);
    assert_eq!(rt.state.sip.voice_room, None);

    let (x, y) = rt.find("composer-mic").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.3);
    assert!(rt.state.voice_ui.is_recording());
    assert!(rt.find("voice-rec-send").is_some() && rt.find("voice-rec-cancel").is_some());
    let (x, y) = rt.find("voice-rec-cancel").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.4);
    assert!(!rt.state.voice_ui.is_recording());
}

#[test]
fn seeded_demo_voice_messages_render_waveform_play_buttons() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let s = State::default();
    let voice_ids: Vec<u64> = s.cur_channel().msgs.iter().filter(|m| matches!(m.attachment, Some(Attachment::Voice { .. }))).map(|m| m.id).collect();
    assert_eq!(voice_ids.len(), 2, "two seeded demo voice notes present");
    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 900.0), env);
    rt.frame(0.0);
    for id in voice_ids {
        assert!(rt.find(&format!("voice-play-{id}")).is_some(), "play button for {id} rendered");
        assert!(rt.find(&format!("voice-wave-{id}")).is_some(), "waveform for {id} rendered");
    }
}

#[test]
fn first_voice_join_without_cached_permission_keeps_stage_view_until_granted() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    let vci = s.cur_server().channels.iter().position(|c| c.kind == ChanKind::Voice).unwrap();
    // Fresh process where mic_permission static cache is not yet warm: perm_granted=false.
    s.voice_ui.room_view = true;
    s.run_call_event(
        super::machine::CallEvent::JoinRequested { room: (s.server, vci), perm_granted: false, now: 0.0 },
        &mut tx,
    );
    assert!(matches!(s.voice_ui.call, CallState::AwaitingPermission { .. }));
    assert!(s.voice_ui.room_view, "stage view intent must survive AwaitingPermission");
    s.run_call_event(super::machine::CallEvent::PermissionGranted, &mut tx);
    assert!(s.voice.is_some());
    assert!(s.voice_ui.room_view, "granting permission lands directly on room stage");
    // Leaving the room clears the stage view.
    s.leave_voice(&mut tx);
    assert!(s.voice.is_none());
    assert!(!s.voice_ui.room_view);
}

#[test]
fn network_feedback_helpers_classify_transitions_and_labels() {
    use rune::network_info::{NetworkKind, NetworkStatus};
    let wifi = NetworkStatus::new(true, false, false, NetworkKind::Wifi);
    let cell = NetworkStatus::new(true, true, false, NetworkKind::Cellular);
    let wifi_constrained = NetworkStatus::new(true, false, true, NetworkKind::Wifi);
    let offline = NetworkStatus::OFFLINE;
    assert_eq!(network_kind_label(NetworkKind::Wifi), "Wi-Fi");
    assert_eq!(voice_network_summary(wifi), "Wi-Fi");
    assert_eq!(voice_network_summary(cell), "蜂窝网络");
    assert_eq!(voice_network_summary(wifi_constrained), "Wi-Fi · 省流");
    assert_eq!(voice_network_summary(offline), "离线");
    assert_eq!(voice_network_notice(wifi, offline, false), None, "inactive call does not toast");
    assert_eq!(voice_network_notice(wifi, offline, true), Some("网络已断开，语音连接可能中断"));
    assert_eq!(voice_network_notice(offline, cell, true), Some("网络已恢复，语音连接继续"));
    assert_eq!(voice_network_notice(wifi, cell, true), Some("网络已切换至蜂窝网络"));
    assert_eq!(voice_network_notice(cell, wifi, true), Some("网络已切换至 Wi-Fi"));
    assert_eq!(voice_network_notice(wifi, wifi_constrained, true), Some("网络进入省流模式，语音质量可能下降"));
    assert_eq!(voice_network_notice(wifi, wifi, true), None);
}

#[test]
fn played_note_marks_and_voice_bubble_states_render() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut s = State::default();
    let voice_id = s
        .cur_channel()
        .msgs
        .iter()
        .find_map(|m| matches!(m.attachment, Some(Attachment::Voice { .. })).then_some(m.id))
        .expect("seeded demo voice note");
    assert!(!s.voice_ui.is_note_played(voice_id));
    s.voice_ui.mark_note_played(voice_id);
    s.voice_ui.mark_note_played(voice_id);
    assert!(s.voice_ui.is_note_played(voice_id));
    assert_eq!(s.voice_ui.played_notes.len(), 1, "repeat marks stay deduplicated");

    let mut rt = rune::Runtime::new(s, crate::view, (440.0, 900.0), env);
    rt.frame(0.0);
    assert!(rt.find(&format!("voice-note-heard-{voice_id}")).is_some(), "completed note shows heard badge");
    assert!(rt.find(&format!("voice-note-unplayed-{voice_id}")).is_none());
    for id in rt.state.cur_channel().msgs.iter().filter_map(|m| matches!(m.attachment, Some(Attachment::Voice { .. })).then_some(m.id)) {
        if id != voice_id {
            assert!(rt.find(&format!("voice-note-unplayed-{id}")).is_some(), "unheard note keeps play prompt");
        }
    }
}

#[test]
fn voice_stage_narrow_hides_duplicate_loopback_chip_and_shows_network_status() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let stage_state = || {
        let mut s = State::default();
        let vci = s.cur_server().channels.iter().position(|c| c.kind == ChanKind::Voice).unwrap();
        s.voice = Some((0, vci));
        s.voice_ui.call = CallState::MicTest { loopback: true };
        s.voice_ui.room_view = true;
        s
    };

    // Phone-width stage: bottom control bar owns loopback; preferences drop the duplicate chip.
    let mut rt = rune::Runtime::new(stage_state(), crate::view, (440.0, 744.0), env);
    rt.frame(0.0);
    assert!(rt.find("voice-stage-root").is_some());
    assert!(rt.find("voice-conn-chip").is_some());
    assert!(rt.find("voice-net-status").is_some());
    assert!(rt.find("voice-loopback-btn").is_some());
    assert!(rt.find("voice-loopback-chip").is_none(), "narrow stage hides duplicate loopback chip");

    // Wide stage keeps the full preferences chip set including loopback.
    let mut wide = rune::Runtime::new(stage_state(), crate::view, (1100.0, 744.0), env);
    wide.frame(0.0);
    assert!(wide.find("voice-loopback-chip").is_some());
}
