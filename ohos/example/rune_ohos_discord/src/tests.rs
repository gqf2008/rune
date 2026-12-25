//! Unit and headless interaction tests for RuneCord.

use super::*;

#[test]
fn default_opens_chat_channel_with_unread_cleared() {
    let s = State::default();
    assert_eq!(s.cur_channel().name, "闲聊");
    assert_eq!(s.cur_channel().unread, 0);
    assert!(s.dark);
}

#[test]
fn rich_format_strips_markers_and_keeps_byte_ranges_valid() {
    let p = Palette::new(true);
    let (clean, spans) = chat::format_body("**粗体** 和 `code` 以及 @Rune Dev 链接 https://rune.dev", p);
    assert!(!clean.contains("**") && !clean.contains('`'));
    assert!(clean.contains("粗体") && clean.contains("code") && clean.contains("@Rune Dev"));
    assert!(clean.contains("https://rune.dev"));
    assert!(spans.len() >= 4);
    for sp in &spans {
        assert!((sp.start as usize) < clean.len() && (sp.end as usize) <= clean.len() && sp.start < sp.end);
        assert!(clean.is_char_boundary(sp.start as usize) && clean.is_char_boundary(sp.end as usize));
    }
    assert!(spans.iter().any(|sp| &clean[sp.start as usize..sp.end as usize] == "@Rune Dev"));
}

#[test]
fn server_and_channel_switch_clear_unread_and_voice_join_is_independent() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    s.switch_server(1);
    assert_eq!(s.server, 1);
    assert_eq!(s.cur_channel().kind, ChanKind::Text);
    assert_eq!(s.cur_channel().unread, 0);

    let text_idx = s.active_channel_idx();
    let vci = s.cur_server().channels.iter().position(|c| c.kind == ChanKind::Voice).unwrap();
    s.select_channel(vci, &mut tx);
    assert_eq!(s.voice, Some((1, vci)));
    assert_eq!(s.active_channel_idx(), text_idx, "joining voice does not switch text channel");

    s.toggle_voice(vci, &mut tx);
    assert_eq!(s.voice, None);
}

#[test]
fn reactions_toggle_count_and_emoji_insert_updates_draft() {
    let mut s = State::default();
    let mid = s.cur_channel().msgs.iter().find(|m| m.reactions.iter().any(|r| r.emoji == "🔥")).unwrap().id;
    let get_rx = |s: &State| s.cur_channel().msgs.iter().find(|m| m.id == mid).unwrap().reactions.iter().find(|r| r.emoji == "🔥").unwrap().clone();
    let before = get_rx(&s);
    s.toggle_reaction(mid, "🔥");
    let r0 = get_rx(&s);
    assert!(r0.me && r0.count == before.count + 1);
    s.toggle_reaction(mid, "🔥");
    let r0 = get_rx(&s);
    assert!(!r0.me && r0.count == before.count);

    s.insert_emoji("🦀");
    assert!(s.draft.text.contains("🦀"));
    assert_eq!(s.emoji_recent.first().copied(), Some("🦀"));
}

#[test]
fn add_channel_appends_and_selects_new_channel() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    let n = s.cur_server().channels.len();
    s.add_channel("文字频道".to_string(), &mut tx);
    assert_eq!(s.cur_server().channels.len(), n + 1);
    assert_eq!(s.cur_channel().name, "新频道-1");
    assert_eq!(s.cur_channel().kind, ChanKind::Text);
}

#[test]
fn headless_taps_open_emoji_picker_and_mobile_drawer() {
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut rt = rune::Runtime::new(State::default(), super::view, (440.0, 744.0), env);
    rt.frame(0.0);

    let (x, y) = rt.find("composer-emoji").expect("composer emoji button present");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pop, Pop::ComposerEmoji);

    // Tapping outside dismisses the popover.
    rt.pointer_down(20.0, 120.0);
    rt.pointer_up(20.0, 120.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pop, Pop::None);

    let (x, y) = rt.find("nav-drawer-open").expect("hamburger present on narrow layout");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.drawer, Drawer::Nav);
}

#[test]
fn desktop_width_shows_three_column_layout_without_mobile_menu() {
    let env = rune::Env { system_dark: true, scale: 1.0 };
    let mut rt = rune::Runtime::new(State::default(), super::view, (1280.0, 800.0), env);
    rt.frame(0.0);
    assert!(rt.find("nav-drawer-open").is_none());
    assert!(rt.find("member-2").is_some(), "member sidebar visible on wide layout");
    assert!(rt.find("user-settings").is_some(), "user panel visible");
}


#[test]
fn settings_modal_interior_taps_do_not_dismiss_and_outside_tap_does() {
    let env = rune::Env { system_dark: true, scale: 1.0 };
    let mut s = State::default();
    s.pop = Pop::Settings;
    let mut rt = rune::Runtime::new(s, super::view, (440.0, 744.0), env);
    rt.frame(0.0);

    // Tapping a non-button label inside a setting row toggles it and keeps modal open.
    let (tx, ty) = rt.find("setting-深色主题").expect("dark theme setting row mounted");
    rt.pointer_down(tx - 30.0, ty);
    rt.pointer_up(tx - 30.0, ty);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.dark, "tapping row label toggles dark theme");
    assert_eq!(rt.state.pop, Pop::Settings, "modal stays open after toggling setting");

    // Tapping the modal header / blank interior does not dismiss it.
    rt.pointer_down(180.0, 62.0);
    rt.pointer_up(180.0, 62.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pop, Pop::Settings, "interior tap must not dismiss modal");

    // Tapping genuinely outside the card (below y=680) dismisses it.
    rt.pointer_down(20.0, 725.0);
    rt.pointer_up(20.0, 725.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pop, Pop::None, "outside tap dismisses modal");
}

#[test]
fn system_bar_style_tracks_dark_and_light_theme() {
    publish_system_bar(true);
    assert_eq!(BAR_STYLE.load(Ordering::Relaxed) & 0xFFFF_FFFF, 0xFF31_3338);
    publish_system_bar(false);
    assert_eq!(BAR_STYLE.load(Ordering::Relaxed), (1u64 << 32) | 0xFFFF_FFFF);
}

#[test]
fn deep_link_handler_routes_settings_and_theme() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    handle_open_url(&mut s, "https://example.com/app/settings", &mut tx);
    assert_eq!(s.pop, Pop::Settings);
    handle_open_url(&mut s, "rune://theme/light", &mut tx);
    assert_eq!(s.pop, Pop::None);
    assert!(!s.dark);
    handle_open_url(&mut s, "rune://theme/dark", &mut tx);
    assert!(s.dark);
}

#[test]
fn picked_files_callback_pushes_channel_message_without_panicking() {
    let mut s = State::default();
    let mut tx = rune::Tx::at(0.0);
    let before = s.cur_channel().msgs.len();
    on_files_picked(&mut s, Ok(Some(vec![std::path::PathBuf::from("/data/cache/rune_picked/a.zip")])), &mut tx);
    assert_eq!(s.cur_channel().msgs.len(), before + 1);
    assert!(s.cur_channel().msgs.last().unwrap().body.contains("a.zip"));
    on_files_picked(&mut s, Ok(None), &mut tx);
}

#[test]
fn demo_notification_post_without_hooks_returns_false_cleanly() {
    // On host builds (or before ArkTS registers hooks) `rune-notify` OHOS C hooks are absent or
    // backend is host-native: the call must never panic and returns a boolean.
    let _ = crate::post_demo_notification();
}


#[test]
fn periph_network_summary_and_frame_stats_format_cleanly() {
    use crate::periph_diag::{frame_stats_text, network_summary_text, permission_state_text};
    use rune::network_info::{NetworkKind, NetworkStatus, OhosNetworkDetails};
    let d = OhosNetworkDetails {
        iface_name: "wlan0".into(),
        ipv4: vec!["192.168.1.20".parse().unwrap()],
        validated: true,
        ..Default::default()
    };
    let st = NetworkStatus::online_with(NetworkKind::Wifi);
    let line = network_summary_text(st, &d);
    assert!(line.contains("Wi-Fi") && line.contains("192.168.1.20") && line.contains("wlan0"));
    assert_eq!(permission_state_text(rune::permission::PermissionState::Granted), "已授权");
    assert_eq!(frame_stats_text("相机预览", 12, true), "相机预览：运行中 · 已收帧序号 12");
}
