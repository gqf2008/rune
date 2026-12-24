//! Seed members, servers, channels and messages for the RuneCord client.

use rune::Icon;

use crate::icons;

pub const ME: usize = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Online,
    Idle,
    Dnd,
    Offline,
}

pub struct Member {
    pub name: &'static str,
    pub handle: &'static str,
    pub glyph: &'static str,
    pub av1: u32,
    pub av2: u32,
    pub role_color: Option<u32>,
    pub badge: Option<&'static str>,
    pub status: Status,
    pub activity: &'static str,
}

pub fn members() -> Vec<Member> {
    vec![
        Member { name: "Rune Dev", handle: "rune_dev", glyph: "R", av1: 0x5865F2, av2: 0x3730A3, role_color: Some(0x5865F2), badge: None, status: Status::Online, activity: "Making GUIs fly ✨" },
        Member { name: "RuneBot", handle: "runebot", glyph: "🦀", av1: 0x5865F2, av2: 0x3B49C8, role_color: Some(0x5865F2), badge: Some("BOT"), status: Status::Online, activity: "Watching #闲聊" },
        Member { name: "luna", handle: "luna.rs", glyph: "🌙", av1: 0x7C5CFF, av2: 0x4A3BD9, role_color: Some(0x9BA8FF), badge: None, status: Status::Online, activity: "Playing Rune · 120 fps" },
        Member { name: "阿凯", handle: "akai", glyph: "凯", av1: 0x1DB86A, av2: 0x0F7B43, role_color: Some(0x4ADE80), badge: None, status: Status::Online, activity: "写 WGSL shader 中" },
        Member { name: "kagami", handle: "kagami", glyph: "🦊", av1: 0xFF7A59, av2: 0xE0485B, role_color: None, badge: None, status: Status::Idle, activity: "摸鱼 / 咖啡续命中 ☕" },
        Member { name: "Mochi", handle: "mochi", glyph: "🌸", av1: 0xEC4899, av2: 0xA21CAF, role_color: Some(0xF472B6), badge: None, status: Status::Online, activity: "Listening to Lo-fi beats" },
        Member { name: "crab_ferris", handle: "crab_ferris", glyph: "🦀", av1: 0xF97316, av2: 0xC2410C, role_color: None, badge: None, status: Status::Online, activity: "Fighting lifetimes" },
        Member { name: "像素猫", handle: "pixelcat", glyph: "猫", av1: 0x06B6D4, av2: 0x0E7490, role_color: None, badge: None, status: Status::Dnd, activity: "画稿中，勿扰" },
        Member { name: "Nova", handle: "nova", glyph: "N", av1: 0x64748B, av2: 0x334155, role_color: None, badge: None, status: Status::Offline, activity: "离线 · 2 小时前活跃" },
        Member { name: "ZeroCool", handle: "zerocool", glyph: "Z", av1: 0x71717A, av2: 0x3F3F46, role_color: None, badge: None, status: Status::Offline, activity: "离线" },
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChanKind {
    Text,
    Announcement,
    Voice,
}

pub struct ChannelSeed {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: ChanKind,
    pub topic: &'static str,
    pub category: &'static str,
    pub unread: u32,
}

pub struct ServerSeed {
    pub name: &'static str,
    pub short: &'static str,
    pub community: bool,
    pub c1: u32,
    pub c2: u32,
    pub icon: &'static Icon,
    pub channels: &'static [ChannelSeed],
}

const RUNE_CHANNELS: &[ChannelSeed] = &[
    ChannelSeed { id: "announce", name: "公告", kind: ChanKind::Announcement, topic: "Rune 框架最新动态、版本发布与路线图公告", category: "信息", unread: 3 },
    ChannelSeed { id: "chat", name: "闲聊", kind: ChanKind::Text, topic: "随便聊聊 Rust、GPU 渲染和日常 · 友善第一 💜", category: "文字频道", unread: 2 },
    ChannelSeed { id: "help", name: "rune-求助", kind: ChanKind::Text, topic: "提问前先搜历史消息，记得附上最小复现代码", category: "文字频道", unread: 0 },
    ChannelSeed { id: "showcase", name: "作品展示", kind: ChanKind::Text, topic: "晒出你用 Rune 做的炫酷界面与动效 ✨", category: "文字频道", unread: 5 },
    ChannelSeed { id: "vc-tea", name: "摸鱼茶水间", kind: ChanKind::Voice, topic: "语音 · 茶水间闲聊", category: "语音频道", unread: 0 },
    ChannelSeed { id: "vc-pair", name: "结对编程", kind: ChanKind::Voice, topic: "语音 · 一起写代码", category: "语音频道", unread: 0 },
];

const RUST_CHANNELS: &[ChannelSeed] = &[
    ChannelSeed { id: "hello", name: "新手报到", kind: ChanKind::Text, topic: "新来的 Rustacean 在这里打个招呼 👋", category: "社区", unread: 1 },
    ChannelSeed { id: "borrow", name: "所有权与借用", kind: ChanKind::Text, topic: "跟 borrow checker 斗智斗勇的日常", category: "文字频道", unread: 0 },
    ChannelSeed { id: "async", name: "异步与-tokio", kind: ChanKind::Text, topic: "Future、Pin、运行时调度与性能调优", category: "文字频道", unread: 2 },
    ChannelSeed { id: "crates", name: "crates-推荐", kind: ChanKind::Text, topic: "分享好用的 Rust  crate", category: "文字频道", unread: 0 },
    ChannelSeed { id: "vc-async", name: "异步夜谈", kind: ChanKind::Voice, topic: "语音 · 夜猫子专场", category: "语音频道", unread: 0 },
];

const GAME_CHANNELS: &[ChannelSeed] = &[
    ChannelSeed { id: "lounge", name: "日常吹水", kind: ChanKind::Text, topic: "游戏、引擎和独立开发日常", category: "文字频道", unread: 0 },
    ChannelSeed { id: "shader", name: "shader-实验室", kind: ChanKind::Text, topic: "WGSL 光照、后处理与 procedural 材质", category: "文字频道", unread: 4 },
    ChannelSeed { id: "teamup", name: "独立游戏组队", kind: ChanKind::Text, topic: "找程序、美术、音效队友", category: "文字频道", unread: 0 },
    ChannelSeed { id: "vc-party", name: "开黑语音 A", kind: ChanKind::Voice, topic: "语音 · 开黑", category: "语音频道", unread: 0 },
    ChannelSeed { id: "vc-duo", name: "开黑语音 B", kind: ChanKind::Voice, topic: "语音 · 双排", category: "语音频道", unread: 0 },
];

const DESIGN_CHANNELS: &[ChannelSeed] = &[
    ChannelSeed { id: "moodboard", name: "灵感收集", kind: ChanKind::Text, topic: "UI 设计灵感、排版与像素美学", category: "文字频道", unread: 0 },
    ChannelSeed { id: "palette", name: "配色讨论", kind: ChanKind::Text, topic: "色彩体系、对比度与暗色模式", category: "文字频道", unread: 2 },
    ChannelSeed { id: "motion", name: "动效研究", kind: ChanKind::Text, topic: "弹簧曲线、物理动效与 120Hz 手感", category: "文字频道", unread: 0 },
    ChannelSeed { id: "vc-crit", name: "设计评审语音", kind: ChanKind::Voice, topic: "语音 · 看图评稿", category: "语音频道", unread: 0 },
];

pub fn server_seeds() -> Vec<ServerSeed> {
    vec![
        ServerSeed { name: "Rune 官方社区", short: "Rune", community: true, c1: 0x5865F2, c2: 0x8B5CF6, icon: &icons::CLYDE, channels: RUNE_CHANNELS },
        ServerSeed { name: "Rust 中文社区", short: "Rust", community: true, c1: 0xE67E22, c2: 0xC0392B, icon: &icons::CRAB, channels: RUST_CHANNELS },
        ServerSeed { name: "Game Lab 游戏开发", short: "Game", community: false, c1: 0x8B5CF6, c2: 0xEC4899, icon: &icons::GAMEPAD, channels: GAME_CHANNELS },
        ServerSeed { name: "Design Lab 设计美学", short: "Design", community: false, c1: 0xEC4899, c2: 0xF59E0B, icon: &icons::PALETTE, channels: DESIGN_CHANNELS },
    ]
}

#[derive(Clone, Debug)]
pub struct Reaction {
    pub emoji: &'static str,
    pub count: u32,
    pub me: bool,
}

#[derive(Clone, Debug)]
pub enum Attachment {
    Code { lang: &'static str, code: &'static str },
    Link { site: &'static str, title: &'static str, desc: &'static str, accent: u32, url: &'static str },
    Art { title: &'static str, size: &'static str, c1: u32, c2: u32, caption: &'static str },
    File { name: &'static str, size: &'static str, ext: &'static str },
    Voice { duration_ms: u64, peaks: Vec<u8>, demo: bool, seed: u64 },
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: u64,
    pub author: usize,
    pub time: String,
    pub body: String,
    pub reply_to: Option<(usize, String)>,
    pub attachment: Option<Attachment>,
    pub reactions: Vec<Reaction>,
    pub highlight: bool,
    pub pinned: bool,
}

fn r(emoji: &'static str, count: u32, me: bool) -> Reaction {
    Reaction { emoji, count, me }
}

impl Message {
    fn new(id: u64, author: usize, time: &'static str, body: &str) -> Self {
        Self {
            id,
            author,
            time: time.to_string(),
            body: body.to_string(),
            reply_to: None,
            attachment: None,
            reactions: Vec::new(),
            highlight: false,
            pinned: false,
        }
    }

    fn reacts(mut self, rs: Vec<Reaction>) -> Self { self.reactions = rs; self }
    fn reply(mut self, author: usize, snippet: &str) -> Self { self.reply_to = Some((author, snippet.to_string())); self }
    fn attach(mut self, a: Attachment) -> Self { self.attachment = Some(a); self }
    fn pin(mut self) -> Self { self.pinned = true; self }
    fn hl(mut self) -> Self { self.highlight = true; self }
}


fn voice_demo_attachment(author: usize, duration_ms: u64) -> Attachment {
    let seed = (author as u64) + 1;
    let samples = crate::voice::wav::demo_voice_samples(seed, duration_ms);
    let peaks = crate::voice::wav::compute_peaks(&samples, crate::voice::machine::WAVE_BARS);
    Attachment::Voice { duration_ms, peaks, demo: true, seed }
}

pub fn seed_messages(ch_id: &str) -> Vec<Message> {
    match ch_id {
        "chat" => vec![
            Message::new(1, 2, "21:12", "晚上好各位！刚把 **Rune** 跑在鸿蒙手机上，120Hz 滑动真的丝滑到离谱 😭✨"),
            Message::new(2, 3, "21:13", "是吗！！我昨天也在 Pura X 上试了，圆角和模糊渲染好细腻，`glyph` 渲染完全没有锯齿 👏").reacts(vec![r("🔥", 6, false), r("❤️", 3, true)]),
            Message::new(3, 5, "21:14", "欢迎来看看我们整理的组件清单和示例仓库：").attach(
                Attachment::Link {
                    site: "Rune GitHub",
                    title: "anomalyco/rune — GPU UI framework in Rust",
                    desc: "SwiftUI-like declarative views in pure Rust, running at 120 Hz across macOS, Windows, Linux, Web and mobile.",
                    accent: 0x5865F2,
                    url: "https://github.com/anomalyco/rune",
                },
            ),
            Message::new(4, 1, "21:15", "📌 置顶提醒：欢迎新同学！提问前可以先看看 `AppSpec` 和 `El` 的 API 索引文档，或直接 @RuneBot 让我帮忙查。")
                .reacts(vec![r("✅", 9, false), r("👀", 4, false)]).pin(),
            Message::new(5, 6, "21:18", "分享一个今天在用的弹簧参数，回弹手感超级舒服：")
                .attach(Attachment::Code {
                    lang: "rust",
                    code: "let spring = Spring::new(0.42, 0.22);\nel().key(\"card\").motion(spring)\n    .on_press(|s: &mut State| s.open = !s.open);",
                })
                .reacts(vec![r("🦀", 7, false), r("🚀", 5, false)]),
            Message::new(6, 2, "21:21", "刚试了鸿蒙版输入法，中文实时上屏和 emoji 都正常了！@Rune Dev 有空试试 `.enter_key_hint(EnterKeyHint::Send)`，键盘回车直接发消息 💜")
                .hl(),
            Message::new(7, 0, "21:23", "@luna 太强了，连 emoji 都能渲染 🎉😂🔥 这还原度我真的惊了").reply(2, "刚试了鸿蒙版输入法，中文实时上屏和 emoji 都正常了…"),
            Message::new(8, 4, "21:25", "随手拍一张今天的晚霞 🌇 感觉这个配色拿来做主题也不错").attach(
                Attachment::Art {
                    title: "sunset-over-hangzhou.png",
                    size: "1920 × 1280 · 2.4 MB",
                    c1: 0x4C1D95,
                    c2: 0xF97316,
                    caption: "Neon dusk · 紫橙渐变晚霞",
                },
            ).reacts(vec![r("😍", 11, true), r("🌆", 4, false)]),
            Message::new(9, 3, "21:27", "确实好看！偷走了当壁纸 🐱"),
            Message::new(10, 1, "21:28", "今晚 22:00 语音房有 GPU 帧调度小分享，感兴趣的同学可以直接进 **摸鱼茶水间** 🎙️").pin(),
            Message::new(11, 2, "21:29", "刚生成了一段和弦旋律 demo，点开听听真实扬声器播放 🎵").attach(voice_demo_attachment(2, 2600)),
            Message::new(12, 3, "21:30", "点输入框最右边的麦克风也能录你自己的声音发语音消息 🎙️").attach(voice_demo_attachment(3, 1900)),
        ],
        "announce" => vec![
            Message::new(20, 1, "10:00", "🎉 **RuneCord 内测版发布啦！**\n这是一款用纯 Rust + Rune 构建的 Discord 风格客户端 UI，支持深色/浅色双主题、语音状态、表情回复、代码块与实时消息。").reacts(vec![r("🎉", 42, true), r("💜", 18, false)]).pin(),
            Message::new(21, 1, "10:05", "📢 **更新要点**\n• 全新矢量 Discord 图标与启动界面\n• 支持服务器切换、频道未读红点、成员资料卡\n• 移动端抽屉式导航 + 桌面端三栏自适应布局").pin(),
            Message::new(22, 2, "10:12", "内测群已经开放啦，欢迎大家多在 #闲聊 提建议！🙌"),
        ],
        "help" => vec![
            Message::new(30, 4, "20:40", "请问一下，`text_input` 在安卓/鸿蒙上怎么把键盘的确认键改成发送呀？"),
            Message::new(31, 3, "20:42", "加一行 `.enter_key_hint(EnterKeyHint::Send)` 和 `.on_submit(...)` 就行，我刚踩过这个坑 😂").reply(4, "请问一下，text_input 在安卓/鸿蒙上怎么把键盘的确认键改成发送呀？").attach(
                Attachment::Code { lang: "rust", code: "text_input(&s.draft, TextStyle::new(15.0, 400.0))\n    .enter_key_hint(EnterKeyHint::Send)\n    .on_submit(|s: &mut State, _tx| s.send_message())\n    .on_edit(|s: &mut State| &mut s.draft)" },
            ),
            Message::new(32, 4, "20:45", "成了！！谢谢大佬，顺滑得一匹 🎉").reacts(vec![r("❤️", 3, false)]),
            Message::new(33, 7, "21:02", "再请教下 `ScrollSpec::stick_bottom()` 是啥场景用的呀？"),
            Message::new(34, 2, "21:05", "聊天列表专用：新消息进来时自动吸底，但用户往上翻历史消息时不会强行把视图拽下去～"),
        ],
        "showcase" => vec![
            Message::new(40, 5, "19:30", "用 Rune 画了一个霓虹渐变卡片，纯声明式布局不到 60 行！✨").attach(
                Attachment::Art { title: "aurora-ui-card.png", size: "1440 × 900 · 1.1 MB", c1: 0x06B6D4, c2: 0x8B5CF6, caption: "Aurora Glass · 极光毛玻璃面板" },
            ).reacts(vec![r("🔥", 19, true), r("🤩", 8, false), r("✨", 5, false)]),
            Message::new(41, 3, "19:35", "这渐变过渡也太干净了，完全没有色带断层！求开源 😭"),
            Message::new(42, 5, "19:36", "已经传仓库啦：https://github.com/anomalyco/rune 欢迎 star ⭐").reply(3, "这渐变过渡也太干净了，完全没有色带断层！求开源 😭"),
        ],
        "hello" => vec![
            Message::new(50, 6, "14:20", "大家好！刚学完 Rust Book 前 10 章，第一次来报到 👋🦀").reacts(vec![r("👋", 12, true), r("🦀", 6, false)]),
            Message::new(51, 2, "14:22", "欢迎欢迎！熬过所有权和生命周期就海阔天空了 💪"),
            Message::new(52, 3, "14:25", "建议早点上手写点小工具，实战比看书记得牢～"),
        ],
        "borrow" => vec![
            Message::new(60, 6, "18:11", "今天又和 `&mut` 借用冲突搏斗了半小时……最后发现是循环里多借了一次引用 😅"),
            Message::new(61, 4, "18:13", "经典 NLL 卡点！把临时 borrow 用大括号包起来或者提前 `clone` 成局部变量经常能救急"),
            Message::new(62, 3, "18:15", "也可以试试 Rust 新的 `let ... else` 或者调整迭代器写法，尽量少共享可变引用 👌").attach(
                Attachment::Code { lang: "rust", code: "let found = items.iter().find(|x| x.id == id)\n    else { return; };\nlet name = found.name.clone();" },
            ).reacts(vec![r("💡", 5, false)]),
        ],
        "async" => vec![
            Message::new(70, 2, "22:05", "把 `tokio::spawn` 的任务全部加了超时取消，内存泄漏直接降了一半，舒服"),
            Message::new(71, 3, "22:07", "强烈建议配 `tokio::time::timeout` 和 `CancellationToken` 一起用，谁用谁知道"),
            Message::new(72, 6, "22:09", "蹲一个取消安全的最佳实践链接 🔗"),
        ],
        "crates" => vec![
            Message::new(80, 5, "16:30", "最近写工具链用 `rayon` 并行处理目录，速度直接翻了 8 倍 🚀"),
            Message::new(81, 6, "16:32", "`rayon` + `walkdir` 真的是 Rust 数据处理黄金搭档！"),
        ],
        "lounge" => vec![
            Message::new(90, 4, "21:00", "今晚有没有人一起打两把？🎮"),
            Message::new(91, 5, "21:01", "来！我刚吃完饭，上语音房 A 🙋"),
            Message::new(92, 6, "21:02", "等我 5 分钟，编译完这一把就来……Rust 编译是真慢 😂"),
        ],
        "shader" => vec![
            Message::new(100, 3, "20:10", "试了一个不用 blit 的后处理写法，改走 `textureLoad` 直接采样，帧耗时掉了 1.8ms 🔥").attach(
                Attachment::Code { lang: "wgsl", code: "@fragment\nfn fs_main(in: VsOut) -> @location(0) vec4<f32> {\n    let uv = in.pos.xy / uniforms.resolution;\n    return textureSample(tex, samp, uv) * tint;\n}" },
            ).reacts(vec![r("🔥", 14, true), r("🤯", 3, false)]),
            Message::new(101, 2, "20:12", "卧槽，这提升可以！改天把金属苹果后端的 blit pool 内存也治一治"),
        ],
        "teamup" => vec![
            Message::new(110, 5, "17:00", "准备组队做个 2D 横版动作小游戏，差一个会画像素角色的美术 🎨"),
            Message::new(111, 7, "17:05", "我可以负责像素美术！不过工作日晚上才有空画"),
        ],
        "moodboard" => vec![
            Message::new(120, 7, "11:00", "收集了一些暗色界面的配色灵感：深灰底 #1E1F22 配 Blurple #5865F2 真的太经典了 💜").attach(
                Attachment::Art { title: "blurple-palette-board.png", size: "1600 × 1000 · 980 KB", c1: 0x5865F2, c2: 0x1E1F22, caption: "Discord-inspired dark palette study" },
            ).reacts(vec![r("💜", 9, false), r("✨", 4, true)]),
        ],
        "palette" => vec![
            Message::new(130, 7, "15:00", "暗色模式里纯白文字记得稍微降一点点亮度，`#F2F3F5` 比 `#FFFFFF` 舒服很多"),
            Message::new(131, 5, "15:03", "没错！还有分割线别用死黑，用低透明度的中性灰会高级很多 ✨"),
        ],
        "motion" => vec![
            Message::new(140, 2, "16:40", "物理弹簧比固定时长曲线难调，但是一旦调对就回不去了，跟手度完全是质变"),
            Message::new(141, 6, "16:42", "阻尼比在 0.7~0.8 附近最稳，回弹既利落又不晃眼"),
        ],
        _ => vec![
            Message::new(900, 1, "21:30", "这里还没有太多消息，来发第一条吧！👋"),
        ],
    }
}

/// Friendly simulated reply after the user sends a message.
pub fn bot_reply_for(channel_name: &str, user_text: &str, seq: u64) -> (usize, String) {
    let trimmed = user_text.trim();
    if trimmed.contains("图标") || trimmed.to_lowercase().contains("icon") {
        return (1, "新图标是手绘渐变 + 矢量描边做的，桌面上的 Clyde 图标也换好了！✨".to_string());
    }
    if trimmed.contains("?") || trimmed.contains("？") {
        return (3, format!("在 #{channel_name} 看到这个问题啦！把代码片段发出来大家一起看看 🙌"));
    }
    const POOL: [&str; 8] = [
        "收到！👍 这条消息的动效过渡好顺滑～",
        "哈哈哈哈哈这个确实可以 🔥",
        "点赞！Discord 的质感拿捏住了 💜",
        "大佬带带我！今晚语音房一起聊聊？🎙️",
        "好耶！🎉 我觉得还可以加一个毛玻璃效果～",
        "同感！🦀 Rust + Rune 写 UI 真的太爽了",
        "看到了看到了 👀 刚打开 Discord 就刷到你消息",
        "这 UI 还原度，不说还以为是官方客户端 😂",
    ];
    let pick = POOL[(seq as usize) % POOL.len()];
    let author = [2, 4, 5, 3, 6, 7][(seq as usize) % 6];
    let _ = trimmed;
    (author, pick.to_string())
}
