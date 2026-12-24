//! Drawers, anchored menus, emoji pickers, profile cards and settings modal.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, row, text};

use crate::{Drawer, ME, Pop, State, avatar, icon_tint, status_label};
use crate::chat::{emoji_picker, format_body};
use crate::icons;
use crate::sidebar::{badge, channel_sidebar, divider, member_sidebar, server_rail};
use crate::theme::{Palette, hx, mix_alpha};

pub fn nav_drawer(s: &State, p: Palette, w: f32, h: f32) -> El {
    let rail_w = 68.0;
    let side_w = (w - 110.0).min(248.0);
    let total_w = rail_w + side_w;
    el().absolute(0.0, 0.0).w(w).h(h).key("nav-drawer-scrim")
        .child(scrim_layer(w, h, p.scrim))
        .child(
            row().w(total_w).h(h).fill(p.bg_sidebar)
                .shadow(6.0, 24.0, mix_alpha(0, 0, 0, 0.4))
                .child(server_rail(s, p, true))
                .child(channel_sidebar(s, p, side_w, true))
                .absolute(0.0, 0.0)
                .modal(true, |s: &mut State| s.drawer = Drawer::None),
        )
}

pub fn member_drawer(s: &State, p: Palette, w: f32, h: f32) -> El {
    let dw = 280.0_f32.min(w * 0.78);
    el().absolute(0.0, 0.0).w(w).h(h).key("member-drawer-scrim")
        .child(scrim_layer(w, h, p.scrim))
        .child(
            el().w(dw).h(h).fill(p.bg_sidebar)
                .shadow(6.0, 24.0, mix_alpha(0, 0, 0, 0.4))
                .child(member_sidebar(s, p, true))
                .absolute(w - dw, 0.0)
                .modal(true, |s: &mut State| s.drawer = Drawer::None),
        )
}

fn scrim_layer(w: f32, h: f32, dim: Color) -> El {
    el().absolute(0.0, 0.0).w(w).h(h).fill(dim)
}

pub fn popover_layer(s: &State, p: Palette, w: f32, h: f32, narrow: bool, kb: f32) -> El {
    let dim = |alpha: u8| Color::srgba_u8(0, 0, 0, alpha);
    let body = match s.pop {
        Pop::None => return el().w(0.0).h(0.0),
        Pop::ServerMenu => {
            let x: f32 = if narrow { 72.0 } else { 76.0 };
            server_menu(s, p).absolute(x.min(w - 288.0).max(8.0), 52.0)
        }
        Pop::ComposerEmoji => {
            let pw = (w - 24.0).min(348.0);
            let ph = 42.0 + 5.0 * 38.0 + 24.0;
            let bottom = kb + if kb > 0.0 { 58.0 } else { 64.0 };
            let y = (h - bottom - ph - 6.0).max(60.0);
            let x = (w - pw - 12.0).max(12.0);
            emoji_picker(s, p, None, pw).absolute(x, y)
        }
        Pop::MessageEmoji(mid) => {
            let pw = (w - 24.0).min(348.0);
            let ph = 42.0 + 5.0 * 38.0 + 24.0;
            let y = (h - kb - ph - 120.0).max(70.0);
            emoji_picker(s, p, Some(mid), pw).absolute(((w - pw) * 0.5).max(12.0), y)
        }
        Pop::AttachMenu => {
            let bottom = kb + if kb > 0.0 { 58.0 } else { 64.0 };
            let y = (h - bottom - 340.0).max(70.0);
            attach_menu(s, p).absolute(12.0, y)
        }
        Pop::Pinned => {
            let cw = (w - 32.0).min(480.0);
            return modal_layer(w, h, cw, p.scrim, pinned_card(s, p, w), 40.0);
        }
        Pop::Profile(mi) => {
            let cw = (w - 32.0).min(340.0);
            return modal_layer(w, h, cw, p.scrim, profile_card(s, p, mi, w), 40.0);
        }
        Pop::Settings => {
            let cw = (w - 32.0).min(520.0);
            return modal_layer(w, h, cw, p.scrim, settings_card(s, p, w, h), 40.0);
        }
        Pop::Sip => return crate::sip::ui::sip_modal_layer(s, p, w, h, kb),
        Pop::SipAccount => return crate::sip::ui::sip_account_layer(s, p, w, h, kb),
    };
    el().absolute(0.0, 0.0).w(w).h(h)
        .child(scrim_layer(w, h, dim(0)))
        .child(body.modal(true, |s: &mut State| s.pop = Pop::None))
}

fn modal_layer(w: f32, h: f32, card_w: f32, dim_color: Color, card: El, top: f32) -> El {
    el().absolute(0.0, 0.0).w(w).h(h).key("modal-layer")
        .child(scrim_layer(w, h, dim_color))
        .child(
            card.absolute(((w - card_w) * 0.5).max(12.0), top)
                .modal(true, |s: &mut State| s.pop = Pop::None),
        )
}

fn menu_row(label: &str, ic: &'static rune::Icon, p: Palette, tint: Color, key: &str) -> El {
    row().key(key.to_string()).w_full().h(38.0).px(10.0).center_y().gap(10.0).radius(5.0)
        .hover_fill(p.blurp)
        .child(icon_tint(ic, 18.0, tint))
        .child(text(label.to_string()).font(TextStyle::new(13.5, 500.0)).color(p.text).grow(1.0).max_lines(1))
}

fn server_menu(s: &State, p: Palette) -> El {
    let srv = s.cur_server();
    col().w(272.0).fill(p.bg_floating).radius(10.0).clip_rounded(10.0).border(1.0, p.divider)
        .shadow(8.0, 24.0, mix_alpha(0, 0, 0, 0.45))
        .child(
            el().w_full().h(58.0).linear_gradient(1.0, [(0.0, hx(&format!("{:06X}", srv.c1))), (1.0, hx(&format!("{:06X}", srv.c2)))])
                .child(text("✨ 社区专属菜单").font(TextStyle::new(14.0, 700.0)).color(Color::WHITE).absolute(14.0, 18.0)),
        )
        .child(
            col().w_full().padding(6.0).gap(3.0)
                .child(
                    el().w_full().h(40.0).radius(5.0).fill(p.blurp).center_y().px(10.0).hover_fill(p.blurp_hover)
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            tx.copy("https://discord.gg/rune-hq");
                            s.pop = Pop::None;
                            s.show_toast("🔗 邀请链接已复制到剪贴板", tx);
                        })
                        .child(
                            row().w_full().center_y().justify_between()
                                .child(text("邀请朋友").font(TextStyle::new(13.5, 600.0)).color(Color::WHITE))
                                .child(icon_tint(&icons::USER_PLUS, 17.0, Color::WHITE)),
                        ),
                )
                .child(divider(p).my(3.0))
                .child(menu_row("服务器设置", &icons::SETTINGS, p, p.text_muted, "srv-set").on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.pop = Pop::None;
                    s.show_toast("⚙️ 服务器设置面板（演示）", tx);
                }))
                .child(menu_row("创建新频道", &icons::PLUS, p, p.text_muted, "srv-newchan").on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.add_channel("文字频道".to_string(), tx);
                }))
                .child(menu_row(if s.notifs_muted { "开启消息通知" } else { "屏蔽消息通知" }, &icons::BELL, p, p.text_muted, "srv-notif").on_press(|s: &mut State, _tx: &mut rune::Tx| {
                    s.notifs_muted = !s.notifs_muted;
                    s.pop = Pop::None;
                }))
                .child(divider(p).my(3.0))
                .child(menu_row("离开服务器", &icons::CLOSE, p, p.red, "srv-leave").on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.pop = Pop::None;
                    s.show_toast("舍不得你走！不能离开 Rune 社区 😝", tx);
                })),
        )
}

fn attach_menu(s: &State, p: Palette) -> El {
    let ch_name = s.cur_channel().name.clone();
    col().w(276.0).fill(p.bg_floating).radius(10.0).clip_rounded(10.0).border(1.0, p.divider)
        .shadow(8.0, 24.0, mix_alpha(0, 0, 0, 0.45))
        .child(
            col().w_full().padding(10.0).gap(4.0)
                .child(text(format!("添加到 #{ch_name}")).font(TextStyle::new(11.5, 600.0)).color(p.text_dim).padding(4.0))
                .child(attach_item("📎", "上传文件", "系统文件选择器选择附件", p.blurp, p).key("attach-upload").on_press(|s: &mut State, tx: &mut rune::Tx| s.start_file_upload(tx)))
                .child(attach_item("🖼️", "从相册选图", "调用系统相册选择照片", hx("#EC4899"), p).key("attach-photos").on_press(|s: &mut State, tx: &mut rune::Tx| s.start_photo_pick(tx)))
                .child(attach_item("💾", "导出聊天记录", "保存为文本文件到本地", p.green, p).key("attach-export").on_press(|s: &mut State, tx: &mut rune::Tx| s.export_chat_log(tx)))
                .child(attach_item("🎨", "生成分享图片", "插入一张精美渐变卡片", hx("#8B5CF6"), p).on_press(|s: &mut State, tx: &mut rune::Tx| s.send_attach(1, tx)))
                .child(attach_item("😆", "发个 emoji", "快速插入 🔥 到输入框", hx("#F0B232"), p).on_press(|s: &mut State, _tx: &mut rune::Tx| {
                    s.insert_emoji("🔥");
                    s.pop = Pop::None;
                }))
                .child(attach_item("🎙️", "加入语音房", "和频道里的朋友语音聊天", p.green, p).on_press(|s: &mut State, tx: &mut rune::Tx| {
                    if let Some(vci) = s.cur_server().channels.iter().position(|c| c.kind == crate::ChanKind::Voice) {
                        if s.voice != Some((s.server, vci)) { s.toggle_voice(vci, tx); }
                    }
                    s.pop = Pop::None;
                })),
        )
}

fn attach_item(emoji: &str, title: &str, sub: &str, c: Color, p: Palette) -> El {
    row().w_full().h(44.0).px(8.0).center_y().gap(10.0).radius(6.0).hover_fill(p.bg_hover)
        .child(el().size(32.0, 32.0).radius(16.0).fill(c.alpha(0.2)).center().child(text(emoji).font(TextStyle::new(16.0, 400.0))))
        .child(
            col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(title.to_string()).font(TextStyle::new(13.5, 600.0)).color(p.text))
                .child(text(sub.to_string()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim)),
        )
}

fn pinned_card(s: &State, p: Palette, w: f32) -> El {
    let cw = (w - 32.0).min(480.0);
    let ch = s.cur_channel();
    let pins: Vec<&crate::Message> = ch.msgs.iter().filter(|m| m.pinned).collect();

    let mut list = col().w_full().gap(10.0).padding(14.0);
    for m in pins {
        let m_author = &s.members[m.author];
        let (clean, spans) = format_body(&m.body, p);
        list = list.child(
            col().w_full().radius(8.0).fill(p.bg_embed).padding(12.0).gap(8.0).border(1.0, p.divider)
                .child(
                    row().center_y().gap(8.0)
                        .child(avatar(s, p, m.author, 30.0, p.bg_embed, false))
                        .child(text(m_author.name).font(TextStyle::new(13.0, 600.0)).color(p.text))
                        .child(text(m.time.clone()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim)),
                )
                .child(rune::rich(clean, spans).font(TextStyle::new(13.5, 400.0).lh(20.0)).color(p.text).wrap().w_full()),
        );
    }

    col().w(cw).fill(p.bg_modal).radius(12.0).clip_rounded(12.0).shadow(12.0, 36.0, mix_alpha(0, 0, 0, 0.5))
        .child(
            row().w_full().h(52.0).px(16.0).center_y().justify_between().border(1.0, p.border)
                .child(
                    row().center_y().gap(8.0)
                        .child(icon_tint(&icons::PIN_PUSH, 18.0, p.text))
                        .child(text(format!("#{} 中的已置顶消息", ch.name)).font(TextStyle::new(15.0, 650.0)).color(p.text)),
                )
                .child(close_btn(p)),
        )
        .child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).h(320.0).min_h(0.0).w_full())
}

fn close_btn(p: Palette) -> El {
    el().size(30.0, 30.0).radius(6.0).center().hover_fill(p.bg_hover)
        .child(icon_tint(&icons::CLOSE, 18.0, p.text_dim))
        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::None)
}

fn profile_card(s: &State, p: Palette, mi: usize, w: f32) -> El {
    let cw = (w - 32.0).min(340.0);
    let mi = mi.min(s.members.len() - 1);
    let m = &s.members[mi];

    let mut role_row = row().flex_wrap().gap(6.0)
        .child(
            el().px(8.0).py(4.0).radius(4.0).fill(p.bg_active)
                .child(text(if mi == ME { "群主" } else { "Rustacean" }).font(TextStyle::new(11.0, 600.0)).color(p.text)),
        );
    if m.role_color.is_some() {
        role_row = role_row.child(el().px(8.0).py(4.0).radius(4.0).fill(p.blurp_soft).child(text("核心贡献者").font(TextStyle::new(11.0, 600.0)).color(p.mention_text)));
    }

    col().w(cw).fill(p.bg_modal).radius(12.0).clip_rounded(12.0).shadow(12.0, 36.0, mix_alpha(0, 0, 0, 0.5))
        .child(
            el().w_full().h(134.0)
                .child(el().w_full().h(86.0).linear_gradient(0.9, [(0.0, hx(&format!("{:06X}", m.av1))), (1.0, hx(&format!("{:06X}", m.av2)))]).absolute(0.0, 0.0))
                .child(el().size(88.0, 88.0).radius(44.0).fill(p.bg_modal).center().child(avatar(s, p, mi, 80.0, p.bg_modal, true)).absolute(14.0, 40.0))
                .child(
                    el().size(30.0, 30.0).radius(15.0).fill(mix_alpha(0, 0, 0, 0.45)).center().absolute(cw - 42.0, 10.0)
                        .child(icon_tint(&icons::CLOSE, 16.0, Color::WHITE))
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::None),
                ),
        )
        .child(
            col().w_full().px(16.0).pb(16.0).gap(12.0)
                .child(
                    col().gap(2.0)
                        .child(text(m.name).font(TextStyle::new(20.0, 750.0)).color(p.text))
                        .child(text(format!("@{}", m.handle)).font(TextStyle::new(13.0, 500.0)).color(p.text_muted)),
                )
                .child(
                    col().w_full().fill(p.bg_card).radius(8.0).padding(12.0).gap(10.0)
                        .child(
                            col().gap(4.0)
                                .child(text("成员").font(TextStyle::new(11.0, 700.0).tracking(0.5)).color(p.text))
                                .child(role_row),
                        )
                        .child(divider(p))
                        .child(
                            row().center_y().gap(6.0)
                                .child(el().size(9.0, 9.0).radius(5.0).fill(p.green))
                                .child(text(status_label(m.status)).font(TextStyle::new(12.0, 600.0)).color(p.text)),
                        )
                        .child(
                            col().gap(3.0)
                                .child(text("自定义状态").font(TextStyle::new(11.0, 700.0)).color(p.text_dim))
                                .child(text(m.activity).font(TextStyle::new(12.5, 500.0)).color(p.text_muted).wrap()),
                        ),
                )
                .child(
                    row().w_full().gap(10.0)
                        .child(
                            el().grow(1.0).h(38.0).radius(6.0).fill(p.blurp).center().hover_fill(p.blurp_hover)
                                .child(text("发起聊天").font(TextStyle::new(13.0, 600.0)).color(Color::WHITE))
                                .on_press(move |s: &mut State, _tx: &mut rune::Tx| {
                                    let mention = format!("@{} ", s.members[mi].name);
                                    s.draft.insert_user(&mention);
                                    s.pop = Pop::None;
                                    s.drawer = Drawer::None;
                                }),
                        )
                        .child(
                            el().w(104.0).h(38.0).radius(6.0).fill(p.bg_active).center().hover_fill(p.bg_hover)
                                .child(text("复制 ID").font(TextStyle::new(13.0, 500.0)).color(p.text))
                                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                    let handle = s.members[mi].handle.to_string();
                                    tx.copy(handle);
                                    s.pop = Pop::None;
                                    s.show_toast("用户 ID 已复制", tx);
                                }),
                        ),
                ),
        )
}

fn switch_visual(p: Palette, on: bool) -> El {
    let knob = el().size(18.0, 18.0).radius(9.0).fill(Color::WHITE).motion(rune::tok::motion::SNAPPY).absolute(if on { 20.0 } else { 2.0 }, 2.0);
    el().size(40.0, 22.0).radius(11.0).fill(if on { p.green } else { p.text_dim })
        .child(knob)
}

fn setting_toggle(label: &str, sub: &str, on: bool, p: Palette, f: fn(&mut State)) -> El {
    row().key(format!("setting-{label}")).w_full().py(12.0).center_y().gap(12.0)
        .on_press(move |s: &mut State, _tx: &mut rune::Tx| f(s))
        .child(
            col().grow(1.0).min_w(0.0).gap(3.0)
                .child(text(label.to_string()).font(TextStyle::new(14.0, 600.0)).color(p.text))
                .child(text(sub.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim).wrap()),
        )
        .child(switch_visual(p, on))
}

fn settings_card(s: &State, p: Palette, w: f32, h: f32) -> El {
    let cw = (w - 32.0).min(520.0);
    let ch_h = (h - 64.0).min(640.0).max(380.0);

    let me = &s.members[ME];
    let body = col().w_full().padding(18.0).gap(16.0)
        .child(
            col().w_full().radius(10.0).clip_rounded(10.0).fill(p.bg_card).border(1.0, p.divider)
                .child(el().w_full().h(58.0).gradient(p.blurp, hx("#8B5CF6")))
                .child(
                    row().w_full().px(14.0).pb(14.0).items_end().gap(12.0)
                        .child(avatar(s, p, ME, 62.0, p.bg_card, true).mt(-24.0))
                        .child(
                            col().grow(1.0).min_w(0.0).gap(1.0).pb(4.0)
                                .child(text(me.name).font(TextStyle::new(16.0, 700.0)).color(p.text))
                                .child(text(format!("@{}", me.handle)).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                        )
                        .child(badge("ONLINE", p.green)),
                ),
        )
        .child(
            col().w_full().radius(10.0).padding(14.0).gap(10.0)
                .linear_gradient(1.2, [(0.0, hx("#5865F2")), (1.0, hx("#A855F7"))])
                .child(text("🚀 RuneCord Nitro").font(TextStyle::new(16.0, 800.0)).color(Color::WHITE))
                .child(text("解锁 4K 投屏、超大表情与专属渐变身份徽章").font(TextStyle::new(12.5, 400.0)).color(mix_alpha(255, 255, 255, 0.88)).wrap())
                .child(
                    el().h(34.0).w_full().radius(6.0).fill(Color::WHITE).center().hover_fill(hx("#F3F4F6"))
                        .child(text("立即体验").font(TextStyle::new(13.0, 700.0)).color(p.blurp))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.show_toast("✨ Nitro 体验资格已激活！", tx)),
                ),
        )
        .child(section_title("界面外观", p))
        .child(
            col().w_full()
                .child(setting_toggle("深色主题", "Discord 标志性的深灰 + Blurple 配色", s.dark, p, |s| s.dark = !s.dark))
                .child(divider(p))
                .child(setting_toggle("紧凑消息模式", "收紧消息间距，单屏容纳更多聊天内容", s.compact, p, |s| s.compact = !s.compact)),
        )
        .child(section_title("语音与通知", p))
        .child(
            col().w_full()
                .child(setting_toggle("麦克风静音", "切换底部麦克风开关状态", s.mic_muted, p, |s| s.mic_muted = !s.mic_muted))
                .child(divider(p))
                .child(setting_toggle("消息免打扰", "屏蔽服务器红点通知提醒", s.notifs_muted, p, |s| s.notifs_muted = !s.notifs_muted))
                .child(divider(p))
                .child(
                    row().key("settings-open-sip").w_full().py(12.0).px(4.0).center_y().justify_between()
                        .hover_fill(p.bg_hover)
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::SipAccount)
                        .child(
                            col().gap(2.0)
                                .child(text("📞 SIP 电话服务").font(TextStyle::new(13.5, 600.0)).color(p.text))
                                .child(text("FreeSWITCH 服务器、分机账号、自动注册与密码设置").font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                        )
                        .child(text(if s.sip.reg_ok { "已注册 ›" } else { "去配置 ›" }).font(TextStyle::new(12.0, 600.0)).color(if s.sip.reg_ok { p.green } else { p.text_dim })),
                )
                .child(crate::voice::ui::voice_settings_extra(s, p)),
        )
        .child(section_title("系统与关于", p))
        .child(
            col().w_full().child(
                row().key("settings-open-github").w_full().py(12.0).px(4.0).center_y().justify_between()
                    .hover_fill(p.bg_hover)
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        tx.haptic(rune::Haptic::Selection);
                        match tx.open_url("https://github.com/anomalyco/rune/issues/11855") {
                            Ok(()) => s.show_toast("🌐 正在通过系统打开 GitHub 页面", tx),
                            Err(e) => s.show_toast(&format!("无法打开链接：{e}"), tx),
                        }
                    })
                    .child(text("🔗 在浏览器打开 Rune 进展页").font(TextStyle::new(13.5, 600.0)).color(p.text))
                    .child(text("github.com ›").font(TextStyle::new(11.5, 500.0)).color(p.text_dim))
            )
            .child(divider(p))
            .child(
                row().key("settings-test-notify").w_full().py(12.0).px(4.0).center_y().justify_between()
                    .hover_fill(p.bg_hover)
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        let ok = crate::post_demo_notification();
                        tx.haptic(if ok { rune::Haptic::Notify(rune::HapticOutcome::Success) } else { rune::Haptic::Notify(rune::HapticOutcome::Warning) });
                        if ok {
                            s.show_toast("🔔 已发送系统通知（下拉通知栏点击可切浅色主题）", tx);
                        } else {
                            s.show_toast("🔔 通知权限未开启，已弹出系统授权请求", tx);
                        }
                    })
                    .child(text("🔔 发送系统测试通知").font(TextStyle::new(13.5, 600.0)).color(p.text))
                    .child(text("notificationManager ›").font(TextStyle::new(11.5, 500.0)).color(p.text_dim))
            ),
        )
        .child(
            col().w_full().items_center().pt(8.0).pb(10.0).gap(4.0)
                .child(icon_tint(&icons::CLYDE, 26.0, p.blurp))
                .child(text("RuneCord v0.1 · 由纯 Rust + Rune 构建").font(TextStyle::new(11.5, 500.0)).color(p.text_dim)),
        );

    col().w(cw).h(ch_h).fill(p.bg_modal).radius(12.0).clip_rounded(12.0).shadow(12.0, 36.0, mix_alpha(0, 0, 0, 0.5))
        .child(
            row().w_full().h(52.0).px(18.0).center_y().justify_between().border(1.0, p.border).fill(p.bg_sidebar)
                .child(text("用户设置").font(TextStyle::new(16.0, 700.0)).color(p.text))
                .child(close_btn(p)),
        )
        .child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full())
}

fn section_title(label: &str, p: Palette) -> El {
    text(label.to_string()).font(TextStyle::new(12.0, 700.0).tracking(0.6)).color(p.text_muted)
}
