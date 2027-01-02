//! Offline demo data for the Feishu client (server APIs are mocked in this mode only) and the
//! timers that animate it: pending → sent, scripted replies, call countdown, incoming messages.

use std::time::Duration;

use rune::Tx;

use crate::State;
use crate::model;
use crate::model::{Chat, Contact, Department, Message, MsgKind, UserProfile};

pub const DEMO_ACCOUNT_ID: &str = "ou_demo_linxiao";

/// A demo outgoing message waiting to be marked sent and answered.
pub struct Job {
    pub thread: String,
    pub client_id: String,
    pub sent_at: f64,
    pub marked: bool,
    pub replied: bool,
}

pub fn account() -> UserProfile {
    UserProfile {
        name: "林晓".to_string(),
        en_name: Some("Lin Xiao".to_string()),
        open_id: DEMO_ACCOUNT_ID.to_string(),
        user_id: Some("demo_linxiao".to_string()),
        tenant_key: Some("demo_tenant".to_string()),
        email: Some("linxiao@example.feishu.cn".to_string()),
        mobile: Some("138****0000".to_string()),
        avatar_url: None,
        is_bot: false,
    }
}

fn chat(
    id: &str,
    kind: &str,
    name: &str,
    description: &str,
    preview: &str,
    time: &str,
    unread: u32,
    pinned: bool,
    muted: bool,
    bot: bool,
    members: u32,
) -> Chat {
    Chat {
        id: id.to_string(),
        kind: kind.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        preview: preview.to_string(),
        time: time.to_string(),
        time_ms: 0,
        unread,
        pinned,
        muted,
        bot,
        members,
        from_event: false,
    }
}

pub fn chats() -> Vec<Chat> {
    vec![
        chat("oc_feishu_helper", "p2p", "飞书助手", "飞书官方智能助手", "欢迎使用飞书，查看今日待办与日程", "09:41", 1, false, false, true, 0),
        chat("oc_product_rd", "group", "产品研发群", "产品与研发同步群", "陈默：登录页的埋点需求我来跟进", "09:32", 3, true, false, false, 28),
        chat("oc_design_review", "group", "设计评审群", "UI / UX 设计评审", "苏晴：新版图标已上传到云文档", "09:15", 0, false, false, false, 12),
        chat("oc_zhangwei", "p2p", "张伟", "产品经理", "好的，下午三点评审会见", "08:58", 0, false, false, false, 0),
        chat("oc_weekly_bot", "p2p", "周报提醒", "每周五自动提醒填写周报", "本周周报将在今天 18:00 截止", "08:30", 0, false, true, true, 0),
        chat("oc_customer", "group", "客户成功团队", "客户问题与反馈同步", "王磊：客户反馈已同步到多维表格", "昨天", 0, false, false, false, 9),
        chat("oc_approval_bot", "p2p", "审批助手", "审批消息通知", "你有 1 条请假申请待审批", "昨天", 0, false, false, true, 0),
        chat("oc_lunch", "group", "极客午餐群", "今天吃什么", "李娜：今天中午去吃牛肉面？", "12-30", 5, false, true, false, 16),
    ]
}

fn msg(chat: &str, id: &str, outgoing: bool, sender: &str, sender_name: Option<&str>, body: &str, time: &str, kind: MsgKind) -> Message {
    Message {
        id: id.to_string(),
        chat_id: chat.to_string(),
        outgoing,
        sender_id: if outgoing { DEMO_ACCOUNT_ID.to_string() } else { sender.to_string() },
        sender_name: sender_name.map(str::to_string),
        body: body.to_string(),
        time: time.to_string(),
        create_ms: 0,
        kind,
        pending: false,
        failed: false,
        image_key: None,
        file_name: None,
        duration_ms: None,
    }
}

pub fn messages(chat_id: &str) -> Vec<Message> {
    let me = DEMO_ACCOUNT_ID;
    match chat_id {
        "oc_feishu_helper" => vec![
            msg(chat_id, "h1", false, "ou_bot_helper", None, "你好，我是飞书助手。今天有 2 个会议、1 条待审批。", "09:40", MsgKind::Text),
            msg(chat_id, "h2", false, "ou_bot_helper", None, "下午 15:00 产品评审会 · 3F 会议室", "09:40", MsgKind::Card),
            msg(chat_id, "h3", false, "ou_bot_helper", None, "查看《飞书开放平台接入指南》", "09:41", MsgKind::Link),
        ],
        "oc_product_rd" => vec![
            msg(chat_id, "p1", false, "ou_chenmo", Some("陈默"), "早上好，今天下午三点评审一下新版客户端的登录流程。", "09:02", MsgKind::Text),
            msg(chat_id, "p2", false, "ou_zhangwei", Some("张伟"), "收到，我把需求文档更新到云文档了。", "09:05", MsgKind::Text),
            msg(chat_id, "p3", false, "ou_zhangwei", Some("张伟"), "产品需求文档 v2.3", "09:06", MsgKind::Link),
            msg(chat_id, "p4", true, me, None, "好的，我先看下原型，有问题群里同步。", "09:10", MsgKind::Text),
            msg(chat_id, "p5", false, "ou_suqing", Some("苏晴"), "新版图标和间距规范已经上传，评审时一起过。", "09:20", MsgKind::Text),
            msg(chat_id, "p6", true, me, None, "辛苦了，下午见。", "09:21", MsgKind::Text),
            msg(chat_id, "p7", false, "ou_chenmo", Some("陈默"), "登录页的埋点需求我来跟进", "09:32", MsgKind::Text),
        ],
        "oc_design_review" => vec![
            msg(chat_id, "d1", false, "ou_suqing", Some("苏晴"), "新版图标已经上传到云文档，大家有空帮忙看一下。", "09:15", MsgKind::Text),
            msg(chat_id, "d2", false, "ou_suqing", Some("苏晴"), "Feishu Design Kit 2.0", "09:15", MsgKind::Link),
            msg(chat_id, "d3", true, me, None, "好的，我下午评审前给反馈。", "09:18", MsgKind::Text),
        ],
        "oc_zhangwei" => vec![
            msg(chat_id, "z1", false, "ou_zhangwei", None, "下午三点评审会，我订了 3F 会议室。", "08:50", MsgKind::Text),
            msg(chat_id, "z2", true, me, None, "收到，我把接口文档带过去。", "08:52", MsgKind::Text),
            msg(chat_id, "z3", false, "ou_zhangwei", None, "好的，下午三点评审会见", "08:58", MsgKind::Text),
        ],
        "oc_weekly_bot" => vec![
            msg(chat_id, "w1", false, "ou_bot_weekly", None, "本周周报将在今天 18:00 截止，请及时提交。", "08:30", MsgKind::Text),
            msg(chat_id, "w2", false, "ou_bot_weekly", None, "填写周报", "08:30", MsgKind::Link),
        ],
        "oc_customer" => vec![
            msg(chat_id, "c1", false, "ou_wanglei", Some("王磊"), "客户反馈：希望支持批量导出会话记录。", "昨天", MsgKind::Text),
            msg(chat_id, "c2", false, "ou_wanglei", Some("王磊"), "客户反馈已同步到多维表格", "昨天", MsgKind::Text),
        ],
        "oc_approval_bot" => vec![
            msg(chat_id, "a1", false, "ou_bot_approval", None, "你有 1 条请假申请待审批", "昨天", MsgKind::Card),
            msg(chat_id, "a2", false, "ou_bot_approval", None, "申请人：苏晴 · 时间：明天 09:00-18:00 · 事由：年假", "昨天", MsgKind::Text),
        ],
        "oc_lunch" => vec![
            msg(chat_id, "l1", false, "ou_lina", Some("李娜"), "今天中午去吃牛肉面？", "12-30", MsgKind::Text),
            msg(chat_id, "l2", false, "ou_wanglei", Some("王磊"), "+1", "12-30", MsgKind::Text),
        ],
        _ => Vec::new(),
    }
}

pub fn contacts() -> Vec<Contact> {
    let c = |id: &str, name: &str, en: &str, dept: &str, title: &str, email: &str, mobile: &str| Contact {
        id: id.to_string(),
        name: name.to_string(),
        en_name: Some(en.to_string()),
        department: dept.to_string(),
        title: title.to_string(),
        email: Some(email.to_string()),
        mobile: Some(mobile.to_string()),
        avatar_url: None,
    };
    vec![
        c("ou_zhangwei", "张伟", "Zhang Wei", "产品研发部", "产品经理", "zhangwei@example.feishu.cn", "138****1001"),
        c("ou_chenmo", "陈默", "Chen Mo", "产品研发部", "前端负责人", "chenmo@example.feishu.cn", "138****1002"),
        c("ou_lina", "李娜", "Li Na", "产品研发部", "客户端工程师", "lina@example.feishu.cn", "138****1003"),
        c("ou_suqing", "苏晴", "Su Qing", "设计部", "视觉设计师", "suqing@example.feishu.cn", "138****1004"),
        c("ou_wanglei", "王磊", "Wang Lei", "客户成功部", "客户成功经理", "wanglei@example.feishu.cn", "138****1005"),
        c("ou_zhaomin", "赵敏", "Zhao Min", "设计部", "交互设计师", "zhaomin@example.feishu.cn", "138****1006"),
        c("ou_liuyang", "刘洋", "Liu Yang", "市场部", "市场运营", "liuyang@example.feishu.cn", "138****1007"),
        c("ou_zhoujie", "周杰", "Zhou Jie", "人力资源部", "HRBP", "zhoujie@example.feishu.cn", "138****1008"),
        c("ou_bot_helper", "飞书助手", "Feishu Helper", "机器人", "官方智能助手", "helper@example.feishu.cn", ""),
        c("ou_bot_approval", "审批助手", "Approval Bot", "机器人", "审批通知", "approval@example.feishu.cn", ""),
    ]
}

pub fn departments() -> Vec<Department> {
    ["产品研发部", "设计部", "市场部", "客户成功部", "人力资源部", "机器人"]
        .iter()
        .map(|d| Department { id: format!("od_{d}"), name: d.to_string() })
        .collect()
}

/// Scripted incoming demo messages (chat id, sender id, sender name, body).
pub const INCOMING: &[(&str, &str, &str, &str)] = &[
    ("oc_product_rd", "ou_chenmo", "陈默", "评审会议纪要我已经整理好了，稍后发群里。"),
    ("oc_design_review", "ou_suqing", "苏晴", "大家看下新的配色方案，有问题随时提。"),
    ("oc_zhangwei", "ou_zhangwei", "张伟", "对了，明天的迭代计划记得同步一下。"),
    ("oc_lunch", "ou_lina", "李娜", "楼下新开了一家面馆，明天可以试试。"),
];

pub fn reply_sender(chat: &str) -> (String, Option<String>) {
    match chat {
        "oc_product_rd" => ("ou_chenmo".to_string(), Some("陈默".to_string())),
        "oc_design_review" => ("ou_suqing".to_string(), Some("苏晴".to_string())),
        "oc_customer" => ("ou_wanglei".to_string(), Some("王磊".to_string())),
        "oc_lunch" => ("ou_lina".to_string(), Some("李娜".to_string())),
        "oc_weekly_bot" => ("ou_bot_weekly".to_string(), None),
        "oc_approval_bot" => ("ou_bot_approval".to_string(), None),
        "oc_feishu_helper" => ("ou_bot_helper".to_string(), None),
        _ => ("oc_zhangwei".to_string(), None),
    }
}

pub fn reply_text(chat: &str, ordinal: u64) -> &'static str {
    let pool: &[&str] = match chat {
        "oc_feishu_helper" => &["已记录，有新的待办我会提醒你。", "收到，需要我帮你查看今天的日程吗？"],
        "oc_product_rd" => &["收到。", "好的，评审会上一起过一下。", "没问题，我同步到需求文档里。"],
        "oc_design_review" => &["收到，辛苦啦。", "好的，设计稿我更新一下。"],
        "oc_weekly_bot" => &["已收到，祝工作顺利。"],
        "oc_customer" => &["收到，我这边同步给客户。", "好的，感谢反馈。"],
        "oc_approval_bot" => &["审批状态已更新。"],
        "oc_lunch" => &["好嘞，算你一个。", "走起！"],
        _ => &["好的。", "收到～", "没问题，下午见。", "哈哈，可以。"],
    };
    pool[(ordinal as usize) % pool.len()]
}

/// Demo-mode timers: pending → sent, scripted replies, call countdown and incoming messages.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut wake_at: Option<f64> = None;
    for job in &mut s.demo_jobs {
        let sent_done = job.sent_at + 0.45;
        if !job.marked && now >= sent_done {
            job.marked = true;
            if let Some(m) = s.messages.iter_mut().find(|m| m.id == job.client_id && m.pending) {
                m.pending = false;
                changed = true;
            }
        }
        if !job.marked {
            wake_at = Some(wake_at.map_or(sent_done, |t: f64| t.min(sent_done)));
        }
        let reply_done = job.sent_at + 1.6;
        if !job.replied && now >= reply_done {
            job.replied = true;
            if s.selected.as_deref() == Some(job.thread.as_str()) {
                let (sender, sender_name) = reply_sender(&job.thread);
                let ordinal = s.pending_seq;
                let body = reply_text(&job.thread, ordinal);
                let now_ms = model::now_ms();
                s.messages.push(Message {
                    id: format!("demo-reply-{}", job.client_id),
                    chat_id: job.thread.clone(),
                    outgoing: false,
                    sender_id: sender,
                    sender_name,
                    body: body.to_string(),
                    time: model::hm_from_ms(now_ms),
                    create_ms: now_ms,
                    kind: MsgKind::Text,
                    pending: false,
                    failed: false,
                    image_key: None,
                    file_name: None,
                    duration_ms: None,
                });
                changed = true;
            }
        }
        if !job.replied {
            wake_at = Some(wake_at.map_or(reply_done, |t: f64| t.min(reply_done)));
        }
    }
    if s.demo_jobs.iter().all(|j| j.marked && j.replied) {
        s.demo_jobs.clear();
    }
    if let Some(call) = s.mock.call.clone() {
        if let Some(c) = s.mock.call.as_mut() {
            if c.connected_at.is_none() && now >= call.started_at + 1.8 {
                c.connected_at = Some(now);
            }
            if let Some(t0) = c.connected_at {
                c.elapsed = (now - t0).max(0.0) as u32;
            }
        }
        changed = true;
        wake_at = Some(wake_at.map_or(now + 0.25, |t: f64| t.min(now + 0.25)));
    }
    if s.mock.next_incoming_at <= 0.0 {
        s.mock.next_incoming_at = now + 14.0;
    } else if now >= s.mock.next_incoming_at {
        s.mock.incoming_seq += 1;
        let idx = ((s.mock.incoming_seq - 1) as usize) % INCOMING.len();
        let (chat_id, sender, sname, body) = INCOMING[idx];
        let chat_id = chat_id.to_string();
        let viewing = s.selected.as_deref() == Some(chat_id.as_str()) && s.page.is_none();
        let mut muted = false;
        let now_ms = model::now_ms();
        if let Some(c) = s.chats.iter_mut().find(|c| c.id == chat_id) {
            c.preview = body.to_string();
            c.time = model::clock_hm(now_ms);
            c.time_ms = now_ms;
            muted = c.muted;
            if !muted && !viewing {
                c.unread += 1;
            }
        }
        if viewing {
            s.messages.push(Message {
                id: format!("demo-in-{}", s.mock.incoming_seq),
                chat_id: chat_id.clone(),
                outgoing: false,
                sender_id: sender.to_string(),
                sender_name: Some(sname.to_string()),
                body: body.to_string(),
                time: model::hm_from_ms(now_ms),
                create_ms: now_ms,
                kind: MsgKind::Text,
                pending: false,
                failed: false,
                image_key: None,
                file_name: None,
                duration_ms: None,
            });
            changed = true;
        } else if !muted {
            s.show_toast(format!("{sname} 发来一条消息"), tx);
        }
        s.mock.next_incoming_at = now + 30.0;
    }
    wake_at = Some(wake_at.map_or(s.mock.next_incoming_at, |t: f64| t.min(s.mock.next_incoming_at)));
    if let Some(t) = wake_at {
        tx.wake_after(Duration::from_secs_f64((t - now).clamp(0.05, 2.0)));
    }
    changed
}
