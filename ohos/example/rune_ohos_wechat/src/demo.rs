//! Offline demo data so the full UI can be explored without signing in to WeChat.
//!
//! Nothing here talks to the network or the embedded hub: threads, messages and
//! auto-replies are local sample data shown only while `State::demo` is set.

use chrono::{Duration, Local};

use crate::backend::{AccountInfo, ContactInfo, MessageInfo, MsgKind, ThreadInfo};

pub const DEMO_ACCOUNT_ID: &str = "demo";

pub struct Job {
    pub thread: String,
    pub client_id: String,
    pub sent_at: f64,
    pub marked: bool,
    pub replied: bool,
}

pub fn account() -> AccountInfo {
    AccountInfo {
        id: DEMO_ACCOUNT_ID.to_string(),
        alias: Some("演示账号".to_string()),
        authenticated: true,
        connection: "online".to_string(),
        own_username: Some("wxid_demo".to_string()),
    }
}

fn hm_ago(mins: i64) -> String {
    (Local::now() - Duration::minutes(mins)).format("%H:%M").to_string()
}

fn date_ago(days: i64, mins: i64) -> String {
    (Local::now() - Duration::days(days) - Duration::minutes(mins)).format("%m-%d").to_string()
}

fn thread(id: &str, kind: &str, name: &str, preview: &str, time: String, unread: u32, pinned: bool, muted: bool) -> ThreadInfo {
    ThreadInfo {
        id: id.to_string(),
        kind: kind.to_string(),
        name: name.to_string(),
        preview: preview.to_string(),
        time,
        unread,
        pinned,
        muted,
    }
}

pub fn threads() -> Vec<ThreadInfo> {
    vec![
        thread("filehelper", "system", "文件传输助手", "[图片]", hm_ago(3), 0, true, false),
        thread("wxid_zhangwei", "direct", "张伟", "好的，明天上午十点见 👍", hm_ago(12), 2, true, false),
        thread("group_product@chatroom", "group", "产品讨论群", "李娜：新版本的设计稿已上传", hm_ago(34), 12, false, false),
        thread("group_family@chatroom", "group", "家人群", "妈妈：[表情]", hm_ago(125), 3, false, true),
        thread("wxid_lina", "direct", "李娜", "文件已收到，谢谢！", date_ago(1, 0), 0, false, false),
        thread("wx_team", "system", "微信团队", "微信新功能说明", date_ago(2, 0), 1, false, false),
        thread("wxid_wangqiang", "direct", "王强", "[语音] 00:12", date_ago(3, 0), 0, false, false),
    ]
}

pub fn contacts() -> Vec<ContactInfo> {
    let list: [(&str, &str, &str); 13] = [
        ("wxid_baba", "爸爸", "baba"),
        ("wxid_chenjing", "陈静", "chenjing"),
        ("filehelper", "文件传输助手", ""),
        ("wxid_lina", "李娜", "lina_88"),
        ("wxid_liuyang", "刘洋", "liuyang"),
        ("wxid_mama", "妈妈", "mama"),
        ("wxid_sunli", "孙丽", "sunli"),
        ("wxid_wangqiang", "王强", "wq_1990"),
        ("wx_team", "微信团队", ""),
        ("wxid_wuhao", "吴昊", "wuhao"),
        ("wxid_zhangwei", "张伟", "zhangwei"),
        ("wxid_zhaomin", "赵敏", "zhaomin"),
        ("wxid_zhoujie", "周杰", "zhoujie"),
    ];
    list.iter()
        .map(|(id, name, alias)| ContactInfo {
            id: id.to_string(),
            name: name.to_string(),
            alias: if alias.is_empty() { None } else { Some(alias.to_string()) },
        })
        .collect()
}

fn msg(thread: &str, id: &str, outgoing: bool, sender: Option<&str>, sender_name: Option<&str>, kind: MsgKind, body: &str, time: String) -> MessageInfo {
    MessageInfo {
        id: format!("demo-{thread}-{id}"),
        thread: thread.to_string(),
        outgoing,
        sender: sender.map(str::to_owned),
        sender_name: sender_name.map(str::to_owned),
        body: body.to_string(),
        time,
        kind,
        pending: false,
        failed: false,
    }
}

pub fn messages(thread: &str) -> Vec<MessageInfo> {
    match thread {
        "filehelper" => vec![
            msg(thread, "1", false, None, None, MsgKind::Text, "这是一份发给自己备忘的示例内容。", hm_ago(70)),
            msg(thread, "2", true, None, None, MsgKind::Text, "设计稿 v2 已定稿，周五前交付。", hm_ago(66)),
            msg(thread, "3", true, None, None, MsgKind::Image, "设计稿截图.png", hm_ago(3)),
        ],
        "wxid_zhangwei" => vec![
            msg(thread, "1", false, Some("wxid_zhangwei"), None, MsgKind::Text, "周末有空吗？想约你一起去看新上映的电影。", hm_ago(74)),
            msg(thread, "2", true, None, None, MsgKind::Text, "有空啊，看什么片？", hm_ago(72)),
            msg(thread, "3", false, Some("wxid_zhangwei"), None, MsgKind::Text, "《星际远航》口碑不错，周六下午场怎么样？", hm_ago(71)),
            msg(thread, "4", true, None, None, MsgKind::Text, "可以，那就周六下午三点，电影院门口见。", hm_ago(69)),
            msg(thread, "5", false, Some("wxid_zhangwei"), None, MsgKind::Text, "好，我提前买票。", hm_ago(18)),
            msg(thread, "6", false, Some("wxid_zhangwei"), None, MsgKind::Text, "好的，明天上午十点见 👍", hm_ago(12)),
            msg(thread, "7", false, Some("wxid_zhangwei"), None, MsgKind::Image, "滨江公园的晚霞.jpg", hm_ago(11)),
        ],
        "group_product@chatroom" => vec![
            msg(thread, "1", false, None, None, MsgKind::System, "你邀请 李娜、王强 加入了群聊", hm_ago(300)),
            msg(thread, "2", false, Some("lina"), Some("李娜"), MsgKind::Text, "大家看看新版首页的配色，绿色主色调是不是更清爽？", hm_ago(40)),
            msg(thread, "3", false, Some("wangqiang"), Some("王强"), MsgKind::Text, "我觉得可以，气泡的对比度再调一下就行。", hm_ago(38)),
            msg(thread, "4", true, None, None, MsgKind::Text, "同意，我把按钮颜色加深一档，下午出个新版本。", hm_ago(36)),
            msg(thread, "5", false, Some("lina"), Some("李娜"), MsgKind::File, "首页设计稿-v3.pdf", hm_ago(34)),
            msg(thread, "6", false, Some("lina"), Some("李娜"), MsgKind::Text, "新版本的设计稿已上传，大家有空过一下～", hm_ago(34)),
            msg(thread, "7", false, Some("wangqiang"), Some("王强"), MsgKind::Video, "首页交互演示", hm_ago(33)),
            msg(thread, "8", false, Some("lina"), Some("李娜"), MsgKind::Location, "深圳市南山区科技园", hm_ago(32)),
        ],
        "group_family@chatroom" => vec![
            msg(thread, "1", false, Some("mom"), Some("妈妈"), MsgKind::Text, "周末回家吃饭吗？给你做红烧排骨。", hm_ago(150)),
            msg(thread, "2", true, None, None, MsgKind::Text, "回！周六中午到家。", hm_ago(140)),
            msg(thread, "3", false, Some("dad"), Some("爸爸"), MsgKind::Voice, "8″", hm_ago(128)),
            msg(thread, "4", false, Some("mom"), Some("妈妈"), MsgKind::Sticker, "[表情]", hm_ago(125)),
        ],
        "wxid_lina" => vec![
            msg(thread, "1", true, None, None, MsgKind::Text, "李娜你好，设计稿的源文件方便发我一份吗？", date_ago(1, 180)),
            msg(thread, "2", false, Some("wxid_lina"), None, MsgKind::Text, "没问题，我马上整理一下发你。", date_ago(1, 176)),
            msg(thread, "3", false, Some("wxid_lina"), None, MsgKind::File, "设计源文件.zip", date_ago(1, 170)),
            msg(thread, "4", true, None, None, MsgKind::Text, "已下载，排版很清晰，辛苦啦！", date_ago(1, 168)),
            msg(thread, "5", false, Some("wxid_lina"), None, MsgKind::Text, "文件已收到，谢谢！", date_ago(1, 0)),
        ],
        "wx_team" => vec![
            msg(thread, "1", false, Some("wx_team"), None, MsgKind::Link, "微信新功能说明：更顺手的聊天体验", date_ago(2, 240)),
            msg(thread, "2", false, Some("wx_team"), None, MsgKind::System, "这是演示用的示例消息，不代表真实通知。", date_ago(2, 239)),
        ],
        "wxid_wangqiang" => vec![
            msg(thread, "1", false, Some("wxid_wangqiang"), None, MsgKind::Text, "项目文档发你了，有空看一下。", date_ago(3, 200)),
            msg(thread, "2", false, Some("wxid_wangqiang"), None, MsgKind::Voice, "12″", date_ago(3, 0)),
        ],
        _ => Vec::new(),
    }
}

/// A canned reply for the demo conversation, as if the peer answered.
pub fn reply_text(thread: &str, ordinal: u64) -> &'static str {
    if thread.ends_with("@chatroom") {
        const GROUP: [&str; 4] = ["收到，我这边同步一下 👍", "这个想法不错，回头细说", "好的，没问题", "明白了，我来跟进～"];
        GROUP[(ordinal as usize) % GROUP.len()]
    } else if thread == "wxid_zhangwei" {
        const ZW: [&str; 3] = ["好嘞，到时候见！", "哈哈，没问题 👌", "收到～"];
        ZW[(ordinal as usize) % ZW.len()]
    } else if thread == "wxid_lina" {
        const LN: [&str; 3] = ["好的，我看看～", "嗯嗯，明白啦", "收到，谢谢！"];
        LN[(ordinal as usize) % LN.len()]
    } else if thread == "wxid_wangqiang" {
        const WQ: [&str; 3] = ["好，稍等我回你。", "行，就这么办 👍", "了解～"];
        WQ[(ordinal as usize) % WQ.len()]
    } else {
        "好的，收到！"
    }
}

/// Demo-only auto reply: who sends it and under what display name.
pub fn reply_sender(thread: &str) -> (String, Option<String>) {
    match thread {
        "group_product@chatroom" => ("lina".to_string(), Some("李娜".to_string())),
        "group_family@chatroom" => ("mom".to_string(), Some("妈妈".to_string())),
        "filehelper" | "wx_team" => ("peer".to_string(), None),
        other => (other.to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_threads_all_have_messages() {
        let ts = threads();
        assert!(ts.len() >= 5);
        for t in &ts {
            assert!(!messages(&t.id).is_empty(), "thread {} has no demo messages", t.id);
        }
    }

    #[test]
    fn demo_messages_have_unique_ids() {
        let mut ids = std::collections::HashSet::new();
        for t in threads() {
            for m in messages(&t.id) {
                assert!(ids.insert(m.id.clone()), "duplicate id {}", m.id);
                assert_eq!(m.thread, t.id);
                assert!(!m.body.is_empty());
            }
        }
    }
}
