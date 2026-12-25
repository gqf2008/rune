//! RuneCord — a Discord-style chat client built with Rune.
//! Pure Rust declarative UI, adaptive phone drawer layout and desktop 3-column layout.

#![deny(unsafe_code)]

mod chat;
mod data;
#[allow(dead_code)]
mod icons;
mod overlays;
mod periph_diag;
mod sip;
mod sidebar;
mod theme;
mod voice;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{App, AppSpec, Color, Cx, El, FileDialogOptions, Icon, PhotoPickerOptions, TextEdit, Tx, col, el, icon, text};
use theme::Palette;

pub use data::{Attachment, ChanKind, ME, Member, Message, Reaction, Status};

use data::{ServerSeed, bot_reply_for, members, seed_messages, server_seeds};
use theme::{hx, mix_alpha};

pub struct ChannelRt {
    pub name: String,
    pub id: String,
    pub kind: ChanKind,
    pub topic: String,
    pub category: String,
    pub unread: u32,
    pub msgs: Vec<Message>,
}

pub struct ServerRt {
    pub name: &'static str,
    pub short: &'static str,
    pub community: bool,
    pub c1: u32,
    pub c2: u32,
    pub icon: &'static Icon,
    pub channels: Vec<ChannelRt>,
}

/// At most one floating popover is open at a time (invalid combinations are unrepresentable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    None,
    ServerMenu,
    ComposerEmoji,
    MessageEmoji(u64),
    AttachMenu,
    Pinned,
    Profile(usize),
    Settings,
    Sip,
    SipAccount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    None,
    Nav,
    Members,
}

struct ReplyJob {
    server: usize,
    channel_id: String,
    user_text: String,
    due: f64,
}

pub struct State {
    pub servers: Vec<ServerRt>,
    pub members: Vec<Member>,
    pub server: usize,
    pub channel: usize,
    pub draft: TextEdit,
    pub search_open: bool,
    pub search: TextEdit,
    pub pop: Pop,
    pub drawer: Drawer,
    pub members_visible: bool,
    pub voice: Option<(usize, usize)>,
    pub voice_ui: voice::VoiceUi,
    pub sip: sip::SipUi,
    pub periph: periph_diag::PeriphDiag,
    pub mic_muted: bool,
    pub deafened: bool,
    pub dark: bool,
    pub compact: bool,
    pub notifs_muted: bool,
    pub copied_id: Option<u64>,
    pub copied_until: f64,
    pub toast: Option<(String, f64)>,
    pub typing_author: Option<usize>,
    pending_reply: Option<ReplyJob>,
    reply_seq: u64,
    next_id: u64,
    pub custom_chan_seq: u32,
    pub emoji_recent: Vec<&'static str>,
}

fn make_server(s: ServerSeed, msg_id: &mut u64) -> ServerRt {
    let channels = s
        .channels
        .iter()
        .map(|c| {
            let mut msgs = seed_messages(c.id);
            for m in &mut msgs {
                *msg_id += 1;
                m.id = *msg_id;
            }
            ChannelRt {
                name: c.name.to_string(),
                id: c.id.to_string(),
                kind: c.kind,
                topic: c.topic.to_string(),
                category: c.category.to_string(),
                unread: c.unread,
                msgs,
            }
        })
        .collect();
    ServerRt { name: s.name, short: s.short, community: s.community, c1: s.c1, c2: s.c2, icon: s.icon, channels }
}

impl Default for State {
    fn default() -> Self {
        let mut next_id = 100;
        let servers = server_seeds().into_iter().map(|s| make_server(s, &mut next_id)).collect::<Vec<_>>();
        let mut state = Self {
            servers,
            members: members(),
            server: 0,
            channel: 1, // open #闲聊, the liveliest channel
            draft: TextEdit::new(""),
            search_open: false,
            search: TextEdit::new(""),
            pop: Pop::None,
            drawer: Drawer::None,
            members_visible: true,
            voice: None,
            voice_ui: voice::VoiceUi::default(),
            sip: sip::SipUi::default(),
            periph: periph_diag::PeriphDiag::default(),
            mic_muted: false,
            deafened: false,
            dark: true,
            compact: false,
            notifs_muted: false,
            copied_id: None,
            copied_until: 0.0,
            toast: None,
            typing_author: None,
            pending_reply: None,
            reply_seq: 0,
            next_id: next_id + 1,
            custom_chan_seq: 0,
            emoji_recent: Vec::new(),
        };
        state.servers[0].channels[1].unread = 0;
        state
    }
}

impl State {
    pub fn palette(&self) -> Palette { Palette::new(self.dark) }

    pub fn cur_server(&self) -> &ServerRt { &self.servers[self.server] }

    pub fn active_channel_idx(&self) -> usize {
        let srv = self.cur_server();
        if self.channel < srv.channels.len() && srv.channels[self.channel].kind != ChanKind::Voice {
            self.channel
        } else {
            srv.channels.iter().position(|c| c.kind != ChanKind::Voice).unwrap_or(0)
        }
    }

    pub fn cur_channel(&self) -> &ChannelRt {
        let srv = self.cur_server();
        &srv.channels[self.active_channel_idx()]
    }

    pub fn switch_server(&mut self, si: usize) {
        if si >= self.servers.len() { return; }
        self.server = si;
        self.channel = self.active_channel_idx();
        let ci = self.channel;
        self.servers[si].channels[ci].unread = 0;
        self.pop = Pop::None;
        self.search.clear();
        self.search_open = false;
    }

    pub fn select_channel(&mut self, ci: usize, tx: &mut Tx) {
        if ci >= self.cur_server().channels.len() { return; }
        let kind = self.servers[self.server].channels[ci].kind;
        if kind == ChanKind::Voice {
            self.join_or_focus_voice(ci, tx);
            self.drawer = Drawer::None;
            return;
        }
        self.voice_ui.room_view = false;
        self.channel = ci;
        self.servers[self.server].channels[ci].unread = 0;
        self.drawer = Drawer::None;
        self.pop = Pop::None;
        self.search.clear();
        self.search_open = false;
    }

    pub fn add_channel(&mut self, category: String, tx: &mut Tx) {
        self.custom_chan_seq += 1;
        let idx = self.servers[self.server].channels.len();
        self.servers[self.server].channels.push(ChannelRt {
            name: format!("新频道-{}", self.custom_chan_seq),
            id: format!("custom-{}", idx),
            kind: ChanKind::Text,
            topic: "刚刚创建的新频道，来发第一条消息吧".to_string(),
            category,
            unread: 0,
            msgs: Vec::new(),
        });
        self.select_channel(idx, tx);
        self.pop = Pop::None;
    }

    pub fn start_file_upload(&mut self, tx: &mut Tx) {
        self.pop = Pop::None;
        let opts = FileDialogOptions { title: "选择要发送的文件".to_string(), ..Default::default() };
        tx.open_files(opts, |s: &mut State, res, tx| on_files_picked(s, res, tx));
    }

    pub fn start_photo_pick(&mut self, tx: &mut Tx) {
        self.pop = Pop::None;
        let opts = PhotoPickerOptions::new();
        tx.pick_photos(opts, |s: &mut State, res, tx| on_photos_picked(s, res, tx));
    }

    pub fn export_chat_log(&mut self, tx: &mut Tx) {
        self.pop = Pop::None;
        let ch_name = self.cur_channel().name.clone();
        let mut transcript = format!("RuneCord #{ch_name} 聊天记录\n\n");
        for m in &self.cur_channel().msgs {
            let author = self.members.get(m.author).map(|mm| mm.name).unwrap_or("成员");
            transcript.push_str(&format!("[{}] {}: {}\n", m.time, author, m.body));
        }
        let opts = FileDialogOptions {
            title: "导出聊天记录".to_string(),
            file_name: Some(format!("runecord-{}.txt", self.channel)),
            ..Default::default()
        };
        tx.save_file(opts, move |s: &mut State, res, tx| match res {
            Ok(Some(path)) => {
                // One-shot explicit user export to the URI-backed destination selected by user.
                match std::fs::write(&path, transcript.as_bytes()) {
                    Ok(()) => {
                        let verified = std::fs::read(&path).map(|b| b.len()).unwrap_or(0);
                        s.show_toast(&format!("✅ 导出成功并校验读取 {verified} 字节"), tx);
                        tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
                    }
                    Err(e) => {
                        s.show_toast(&format!("⚠️ 保存文件写入失败：{e}"), tx);
                        tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Error));
                    }
                }
            }
            Ok(None) => s.show_toast("已取消保存", tx),
            Err(e) => s.show_toast(&format!("保存失败：{e}"), tx),
        });
    }

    pub fn show_toast(&mut self, msg: &str, tx: &mut Tx) {
        let until = tx.clock + 2.0;
        self.toast = Some((msg.to_string(), until));
        tx.wake_at(until);
    }

    pub fn toggle_pop(&mut self, pop: Pop) {
        self.pop = if self.pop == pop { Pop::None } else { pop };
    }

    pub(crate) fn next_message_id_for_local(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn send_message(&mut self, tx: &mut Tx) {
        let body = self.draft.text.trim().to_string();
        if body.is_empty() { return; }
        let ci = self.active_channel_idx();
        self.channel = ci;
        let id = self.next_id;
        self.next_id += 1;
        self.servers[self.server].channels[ci].msgs.push(Message {
            id,
            author: ME,
            time: "刚刚".to_string(),
            body: body.clone(),
            reply_to: None,
            attachment: None,
            reactions: Vec::new(),
            highlight: false,
            pinned: false,
        });
        self.draft.clear();
        self.pop = Pop::None;
        self.reply_seq += 1;
        let due = tx.clock + 1.6;
        self.pending_reply = Some(ReplyJob { server: self.server, channel_id: self.servers[self.server].channels[ci].id.clone(), user_text: body, due });
        self.typing_author = Some(2);
        tx.wake_at(due);
    }

    pub fn send_attach(&mut self, kind: u8, tx: &mut Tx) {
        let ci = self.active_channel_idx();
        let id = self.next_id;
        self.next_id += 1;
        let att = match kind {
            0 => Some(Attachment::File { name: "rune-demo-release.zip", size: "14.2 MB", ext: "ZIP" }),
            1 => Some(Attachment::Art {
                title: "blurple-nebula-render.png",
                size: "1920 × 1080 · 1.8 MB",
                c1: 0x5865F2,
                c2: 0xEC4899,
                caption: "Nebula Bloom · 刚刚生成",
            }),
            _ => None,
        };
        if let Some(a) = att {
            self.servers[self.server].channels[ci].msgs.push(Message {
                id, author: ME, time: "刚刚".to_string(), body: "分享一个刚做的小东西 👀".to_string(),
                reply_to: None, attachment: Some(a), reactions: Vec::new(), highlight: false, pinned: false,
            });
            self.pop = Pop::None;
            tx.wake_after(std::time::Duration::from_millis(1));
        }
    }

    pub fn toggle_reaction(&mut self, msg_id: u64, emoji: &'static str) {
        let ci = self.active_channel_idx();
        if let Some(m) = self.servers[self.server].channels[ci].msgs.iter_mut().find(|m| m.id == msg_id) {
            if let Some(r) = m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                if r.me { r.me = false; r.count = r.count.saturating_sub(1); } else { r.me = true; r.count += 1; }
            } else {
                m.reactions.push(Reaction { emoji, count: 1, me: true });
            }
            m.reactions.retain(|r| r.count > 0);
        }
    }

    pub fn insert_emoji(&mut self, emoji: &'static str) {
        self.draft.insert_user(emoji);
        self.emoji_recent.retain(|e| *e != emoji);
        self.emoji_recent.insert(0, emoji);
        if self.emoji_recent.len() > 8 { self.emoji_recent.truncate(8); }
    }
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.copied_until > 0.0 && now >= s.copied_until {
        s.copied_until = 0.0;
        s.copied_id = None;
        changed = true;
    }
    if let Some((_, due)) = &s.toast {
        if now >= *due { s.toast = None; changed = true; }
    }
    if let Some(job) = &s.pending_reply {
        if now >= job.due {
            let ci = s.servers[job.server].channels.iter().position(|c| c.id == job.channel_id);
            if let Some(ci) = ci {
                let seq = s.reply_seq + s.servers[job.server].channels[ci].msgs.len() as u64;
                let (author, text_body) = bot_reply_for(s.servers[job.server].channels[ci].name.as_str(), &job.user_text, seq);
                s.next_id += 1;
                s.servers[job.server].channels[ci].msgs.push(Message {
                    id: s.next_id, author, time: "刚刚".to_string(), body: text_body,
                    reply_to: None, attachment: None,
                    reactions: vec![Reaction { emoji: "💜", count: 1, me: false }],
                    highlight: false, pinned: false,
                });
            }
            s.pending_reply = None;
            s.typing_author = None;
            changed = true;
        }
    }
    changed |= voice::poll_voice(s, now, tx);
    changed |= sip::poll_sip(s, now, tx);
    changed |= s.periph.poll(tx);
    changed
}

/// Avatar circle with gradient fill, monogram/emoji glyph and status dot.
pub fn avatar(s: &State, p: Palette, member_idx: usize, size: f32, status_ring: Color, with_dot: bool) -> El {
    let m = &s.members[member_idx.min(s.members.len() - 1)];
    let c1 = hx(&format!("{:06X}", m.av1));
    let c2 = hx(&format!("{:06X}", m.av2));
    let is_emoji = !m.glyph.is_ascii() && m.glyph.chars().count() == 1;
    let font_size = if is_emoji { size * 0.50 } else { size * 0.44 };
    let inner = el()
        .size(size, size)
        .radius(size / 2.0)
        .gradient(c1, c2)
        .center()
        .child(text(m.glyph).font(rune::TextStyle::new(font_size, 700.0)).color(Color::WHITE));
    if !with_dot {
        return inner;
    }
    let dot_c = match m.status {
        Status::Online => p.green,
        Status::Idle => hx("#F0B232"),
        Status::Dnd => p.red,
        Status::Offline => p.text_dim,
    };
    let ring_w = (size * 0.13).max(2.0);
    let ds = (size * 0.29).max(9.0);
    let outer = el()
        .size(size, size)
        .child(inner.absolute(0.0, 0.0))
        .child(
            el().size(ds + ring_w * 2.0, ds + ring_w * 2.0).radius(ds).fill(status_ring)
                .absolute(size - ds - ring_w, size - ds - ring_w)
                .center()
                .child(el().size(ds, ds).radius(ds).fill(dot_c)),
        );
    outer
}

pub fn status_label(st: Status) -> &'static str {
    match st {
        Status::Online => "在线",
        Status::Idle => "空闲",
        Status::Dnd => "请勿打扰",
        Status::Offline => "离线",
    }
}

fn push_local_message(s: &mut State, body: String) {
    let ci = s.active_channel_idx();
    let id = s.next_id;
    s.next_id += 1;
    s.servers[s.server].channels[ci].msgs.push(Message {
        id, author: ME, time: "刚刚".to_string(), body, reply_to: None,
        attachment: None, reactions: Vec::new(), highlight: false, pinned: false,
    });
    s.pop = Pop::None;
}

fn format_bytes(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

pub fn on_files_picked(s: &mut State, res: Result<Option<Vec<PathBuf>>, rune::FileDialogError>, tx: &mut Tx) {
    match res {
        Ok(Some(paths)) if !paths.is_empty() => {
            let mut lines = Vec::new();
            for p in &paths {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
                let size = std::fs::metadata(p).ok().map(|m| format_bytes(m.len())).unwrap_or_else(|| "本地缓存".into());
                lines.push(format!("• {name} ({size})"));
            }
            let count = paths.len();
            push_local_message(s, format!("📎 通过系统文件选择器添加了 {count} 个附件：\n{}", lines.join("\n")));
            tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
        }
        Ok(_) => s.show_toast("已取消文件选择", tx),
        Err(e) => s.show_toast(&format!("文件选择失败：{e}"), tx),
    }
}

pub fn on_photos_picked(s: &mut State, res: rune::PhotoPickerResult, tx: &mut Tx) {
    match res {
        Ok(Some(handles)) if !handles.is_empty() => {
            let mut lines = Vec::new();
            for h in &handles {
                let pstr = h.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let path = PathBuf::from(&pstr);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "photo".into());
                let size = std::fs::metadata(&path).ok().map(|m| format_bytes(m.len())).unwrap_or_else(|| "本地缓存".into());
                lines.push(format!("• {name} ({size})"));
            }
            let count = handles.len();
            push_local_message(s, format!("🖼️ 从系统相册选择了 {count} 张图片：\n{}", lines.join("\n")));
            tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
        }
        Ok(_) => s.show_toast("已取消相册选择", tx),
        Err(e) => s.show_toast(&format!("相册选择失败：{e}"), tx),
    }
}

/// Incoming deep link from `EntryAbility` (`want.uri` -> Rust `App::on_open_url`).
/// Posts a local system notification carrying a deep-link URL that switches theme on tap.
pub(crate) fn post_demo_notification() -> bool {
    rune_notify::post(
        &rune_notify::Notification::new("rune-ohos-demo", "Rune on HarmonyOS")
            .body("通知桥已就绪，点击本条通知可切换浅色主题")
            .group("rune-demo")
            .sound(true)
            .info("url", "rune://theme/light"),
    )
}

pub fn handle_open_url(s: &mut State, url: &str, tx: &mut Tx) {
    let short: String = url.chars().take(34).collect();
    let ellipsis = if url.chars().count() > 34 { "…" } else { "" };
    s.drawer = Drawer::None;
    if url.contains("sip-account") || url.contains("sip-settings") {
        s.pop = Pop::SipAccount;
        s.show_toast(&format!("🔗 深链打开 SIP 设置：{short}{ellipsis}"), tx);
    } else if url.contains("sip") {
        s.pop = if matches!(s.sip.call, sip::machine::SipCallState::IncomingRinging { .. }) { Pop::None } else { Pop::Sip };
        s.show_toast(&format!("🔗 深链打开 SIP 电话：{short}{ellipsis}"), tx);
    } else if url.contains("settings") {
        s.pop = Pop::Settings;
        s.show_toast(&format!("🔗 深链打开设置：{short}{ellipsis}"), tx);
    } else if url.contains("light") {
        s.pop = Pop::None;
        s.dark = false;
        s.show_toast("🔗 深链切换浅色主题", tx);
    } else if url.contains("dark") {
        s.pop = Pop::None;
        s.dark = true;
        s.show_toast("🔗 深链切换深色主题", tx);
    } else {
        s.show_toast(&format!("🔗 收到链接：{short}{ellipsis}"), tx);
    }
}

pub fn icon_tint(ic: &'static Icon, size: f32, color: Color) -> El {
    icon(ic, size).color(color)
}

pub fn build_app() -> App<State> {
    App::new(AppSpec {
        on_key: Some(|s: &mut State, k: &rune::KeyEvent, _tx: &mut Tx| {
            if k.key == rune::Key::Escape && (s.pop != Pop::None || s.drawer != Drawer::None) {
                s.pop = Pop::None;
                s.drawer = Drawer::None;
                return true;
            }
            false
        }),
        scenes: &[
            ("drawer", |s: &mut State| s.drawer = Drawer::Nav),
            ("members", |s: &mut State| { s.drawer = Drawer::Members; }),
            ("emoji", |s: &mut State| s.pop = Pop::ComposerEmoji),
            ("profile", |s: &mut State| s.pop = Pop::Profile(2)),
            ("settings", |s: &mut State| s.pop = Pop::Settings),
            ("sip", |s: &mut State| s.sip_open_modal()),
            ("pinned", |s: &mut State| s.pop = Pop::Pinned),
            ("light", |s: &mut State| s.dark = false),
        ],
        poll: Some(poll),
        ..AppSpec::new("RuneCord", (440.0, 744.0), State::default, view)
    })
    .on_open_url(handle_open_url)
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = s.palette();
    publish_system_bar(s.dark);
    let (w, h) = cx.window_size();
    let kb = if cx.keyboard_resizes_viewport() { 0.0 } else { cx.keyboard_inset() };
    let narrow = w < 840.0;

    let mut root = col().w_full().h_full().fill(p.bg_chat).key("runcord-root");
    if narrow {
        root = root.child(chat::channel_column(s, cx, p, true, kb));
        if s.drawer == Drawer::Nav {
            root = root.child(overlays::nav_drawer(s, p, w, h));
        } else if s.drawer == Drawer::Members {
            root = root.child(overlays::member_drawer(s, p, w, h));
        }
    } else {
        let show_members = s.members_visible && w >= 1120.0;
        let mut body = rune::row()
            .w_full().grow(1.0).min_h(0.0)
            .child(sidebar::server_rail(s, p, false))
            .child(sidebar::channel_sidebar(s, p, 236.0, false))
            .child(chat::channel_column(s, cx, p, false, kb));
        if show_members {
            body = body.child(sidebar::member_sidebar(s, p, false));
        }
        root = root.child(body);
    }

    root = sip::ui::append_overlays(s, root, p, w, h, kb);
    if s.pop != Pop::None {
        root = root.child(overlays::popover_layer(s, p, w, h, narrow, kb));
    }
    if let Some((msg, _)) = &s.toast {
        let tw = (w - 32.0).min(340.0);
        root = root.child(
            col().absolute(((w - tw) * 0.5).max(8.0), 62.0).w(tw).items_center()
                .child(
                    el().px(16.0).py(10.0).radius(8.0).fill(p.bg_floating)
                        .shadow(4.0, 16.0, mix_alpha(0, 0, 0, 0.35))
                        .center()
                        .child(text(msg.clone()).font(rune::TextStyle::new(13.0, 500.0)).color(p.text)),
                ),
        );
    }
    root
}


/// Packed status-bar style consumed by the OHOS host bridge (`libentry.so`):
/// low 32 bits = `0xFFRRGGBB` bar background, bit 32 = dark status-bar icons.
static BAR_STYLE: AtomicU64 = AtomicU64::new(0x0000_0000_FF31_3338);

fn publish_system_bar(dark: bool) {
    let argb: u32 = if dark { 0xFF31_3338 } else { 0xFFFF_FFFF };
    let dark_icons: u64 = u64::from(!dark);
    BAR_STYLE.store((dark_icons << 32) | u64::from(argb), Ordering::Relaxed);
}

#[cfg(target_env = "ohos")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_app_status_bar_style() -> u64 {
    BAR_STYLE.load(Ordering::Relaxed)
}

pub fn start() {
    build_app().run();
}

rune::rune_ohos_main!(start);
