//! Static sample content for the offline mock pages (朋友圈, 视频号, 收藏, 扫一扫 …).
//!
//! Everything here is local sample data shown in demo mode; nothing talks to the network.

pub struct Article {
    pub title: &'static str,
    pub source: &'static str,
    pub time: &'static str,
    pub summary: &'static str,
    pub body: &'static str,
    pub color: &'static str,
}

pub struct Post {
    pub author: &'static str,
    pub author_id: &'static str,
    pub text: &'static str,
    pub images: u8,
    pub time: &'static str,
    pub likes: &'static [&'static str],
    pub comments: &'static [(&'static str, &'static str)],
}

pub struct Video {
    pub author: &'static str,
    pub title: &'static str,
    pub likes: &'static str,
    pub duration: &'static str,
    pub color: &'static str,
    pub live: bool,
}

pub struct Good {
    pub name: &'static str,
    pub price: &'static str,
    pub sales: &'static str,
    pub color: &'static str,
    pub icon: &'static str,
}

pub struct Mini {
    pub name: &'static str,
    pub desc: &'static str,
    pub color: &'static str,
}

pub struct FriendRequest {
    pub id: &'static str,
    pub name: &'static str,
    pub alias: &'static str,
    pub hello: &'static str,
}

pub struct CardItem {
    pub name: &'static str,
    pub detail: &'static str,
    pub color: &'static str,
    pub icon: &'static str,
}

pub struct Favorite {
    pub title: &'static str,
    pub kind: &'static str,
    pub source: &'static str,
    pub time: &'static str,
    pub color: &'static str,
    pub icon: &'static str,
}

pub struct StickerPack {
    pub name: &'static str,
    pub author: &'static str,
    pub count: &'static str,
    pub items: &'static [&'static str],
}

pub const ARTICLES: &[Article] = &[
    Article {
        title: "微信新功能说明：更顺手的聊天体验",
        source: "微信团队",
        time: "2天前",
        summary: "聊天记录查找更快捷，输入框支持更长文本，深色模式全面适配。",
        body: "本次更新优化了聊天页的输入体验，输入框支持更长的文本并在发送前自动换行；聊天记录支持按时间和关键词查找。\n\n深色模式下，会话列表、聊天页、发现页与「我」页的配色同步调整，夜间阅读更加舒适。\n\n（演示数据，不代表真实通知。）",
        color: "#07C160",
    },
    Article {
        title: "周末去哪儿：城市周边三日游路线推荐",
        source: "生活周刊",
        time: "昨天",
        summary: "避开人潮，三条小众路线带你感受慢节奏的周末。",
        body: "路线一：老街—博物馆—江边夜市，适合喜欢人文与美食的朋友。\n\n路线二：山间民宿—茶园徒步—星空露营，适合亲子或三五好友。\n\n路线三：海岛环线骑行，全程约 35 公里，沿途有多处观景台。\n\n（演示数据）",
        color: "#3D8BFD",
    },
    Article {
        title: "摄影技巧：用手机拍出有故事感的照片",
        source: "影像研究所",
        time: "3天前",
        summary: "构图、光线与后期的几个小习惯，让你的照片立刻不一样。",
        body: "一、寻找前景：加入一个靠近镜头的前景元素，可以让画面更有层次。\n\n二、利用光线：清晨和傍晚的侧光最适合表现质感。\n\n三、保持克制：一张照片只讲一件事，背景越干净主体越突出。\n\n（演示数据）",
        color: "#FA9D3B",
    },
    Article {
        title: "新版本设计稿已上传，欢迎提出建议",
        source: "产品讨论群",
        time: "今天",
        summary: "首页配色调整为更清爽的绿色主色调，按钮对比度提高。",
        body: "首页配色调整为更清爽的绿色主色调，按钮颜色加深一档以提升对比度。\n\n主要改动：\n· 顶部栏与底部标签栏统一为浅灰底；\n· 发出气泡使用绿色，收到气泡使用白色；\n· 深色模式下的气泡颜色同步调整。\n\n（演示数据）",
        color: "#8E44AD",
    },
    Article {
        title: "家常菜谱：零失败的红烧排骨",
        source: "美食日记",
        time: "5天前",
        summary: "焯水、炒糖色、小火慢炖，三步做出软烂入味的红烧排骨。",
        body: "食材：排骨 500 克、冰糖 15 克、生抽 2 勺、老抽半勺、姜片、葱段、八角一颗。\n\n做法：排骨冷水下锅焯水去浮沫；锅中少油小火炒冰糖至琥珀色，下排骨翻炒上色；加调料与热水没过排骨，小火炖 40 分钟，大火收汁即可。\n\n（演示数据）",
        color: "#FA5151",
    },
    Article {
        title: "OpenHarmony 应用开发入门：从 ArkTS 到跨平台界面",
        source: "开发者社区",
        time: "一周前",
        summary: "了解 HarmonyOS NEXT 的应用形态与常见开发路径。",
        body: "HarmonyOS NEXT 应用以 ArkTS / ArkUI 编写界面，也可以像本示例一样通过 Native 层接入自绘 UI 框架。\n\n本应用使用 Rust 编写的 Rune 界面框架，经由 OpenHarmony 宿主入口渲染同一套移动端布局，并内嵌 agent-wechat 协议库完成本地回环通信。\n\n（演示数据）",
        color: "#0A59F7",
    },
];

pub const POSTS: &[Post] = &[
    Post {
        author: "张伟",
        author_id: "wxid_zhangwei",
        text: "周末的晚霞，随手一拍就是壁纸。",
        images: 3,
        time: "25分钟前",
        likes: &["李娜", "王强", "赵敏"],
        comments: &[("李娜", "好美！在哪里拍的？"), ("张伟", "回复李娜：滨江公园")],
    },
    Post {
        author: "李娜",
        author_id: "wxid_lina",
        text: "新版本首页的设计稿终于定稿啦，感谢大家的建议 🎉",
        images: 1,
        time: "2小时前",
        likes: &["王强", "孙丽"],
        comments: &[("王强", "绿色主色调很清爽")],
    },
    Post {
        author: "妈妈",
        author_id: "wxid_mama",
        text: "今天的红烧排骨，周末回家吃饭的举手～",
        images: 2,
        time: "昨天 18:30",
        likes: &["爸爸", "我"],
        comments: &[("爸爸", "我先报名 🙋")],
    },
    Post {
        author: "王强",
        author_id: "wxid_wangqiang",
        text: "周末骑行 35 公里打卡，坚持就是胜利 💪",
        images: 0,
        time: "昨天 09:12",
        likes: &["张伟"],
        comments: &[],
    },
    Post {
        author: "赵敏",
        author_id: "wxid_zhaomin",
        text: "分享一首最近单曲循环的歌，很适合通勤路上听。",
        images: 1,
        time: "2天前",
        likes: &[],
        comments: &[],
    },
];

pub const VIDEOS: &[Video] = &[
    Video { author: "城市漫步", title: "航拍清晨的老城区，烟火气扑面而来", likes: "1.2万", duration: "00:58", color: "#3D8BFD", live: false },
    Video { author: "山野日记", title: "徒步三小时，只为这一片云海", likes: "8632", duration: "01:24", color: "#07C160", live: false },
    Video { author: "厨房小帮手", title: "三分钟学会红烧排骨，新手也能零失败", likes: "2.4万", duration: "03:10", color: "#FA9D3B", live: false },
    Video { author: "科技前沿", title: "一分钟看懂 OpenHarmony 应用是怎么跑起来的", likes: "5621", duration: "01:02", color: "#8E44AD", live: false },
];

pub const LIVES: &[Video] = &[
    Video { author: "晚间新闻直播间", title: "正在直播 · 今日要闻速览", likes: "3.1万在看", duration: "LIVE", color: "#FA5151", live: true },
    Video { author: "晚间电台", title: "深夜陪伴电台 · 聊聊你的城市", likes: "8420在看", duration: "LIVE", color: "#8E44AD", live: true },
    Video { author: "球赛直播间", title: "周末联赛焦点战 · 下半场", likes: "12.6万在看", duration: "LIVE", color: "#07C160", live: true },
];

pub const GOODS: &[Good] = &[
    Good { name: "无线蓝牙耳机 降噪版", price: "¥199.00", sales: "已售 2.3万", color: "#3D8BFD", icon: "♪" },
    Good { name: "不锈钢保温杯 500ml", price: "¥69.00", sales: "已售 1.1万", color: "#07C160", icon: "☕" },
    Good { name: "护眼台灯 三档调光", price: "¥129.00", sales: "已售 8560", color: "#FA9D3B", icon: "☀" },
    Good { name: "便携充电宝 20000mAh", price: "¥89.00", sales: "已售 3.4万", color: "#8E44AD", icon: "⚡" },
];

pub const GAMES: &[Good] = &[
    Good { name: "跳一跳", price: "小游戏", sales: "4.8 分 · 休闲", color: "#07C160", icon: "⛹" },
    Good { name: "欢乐消消乐", price: "小游戏", sales: "4.6 分 · 益智", color: "#FA9D3B", icon: "🎯" },
    Good { name: "全民象棋", price: "小游戏", sales: "4.7 分 · 棋牌", color: "#FA5151", icon: "♟" },
    Good { name: "城市飞车", price: "小游戏", sales: "4.5 分 · 竞速", color: "#3D8BFD", icon: "🏎" },
];

pub const MINIS: &[Mini] = &[
    Mini { name: "乘车码", desc: "公交地铁一码通行", color: "#07C160" },
    Mini { name: "美团外卖", desc: "点餐外卖 送上门", color: "#FA9D3B" },
    Mini { name: "快递查询", desc: "查快递 寄快递", color: "#3D8BFD" },
    Mini { name: "天气助手", desc: "实时天气与预警", color: "#0A59F7" },
    Mini { name: "记账本", desc: "简单好用的日常记账", color: "#FA5151" },
    Mini { name: "翻译工具", desc: "多语言即时翻译", color: "#8E44AD" },
    Mini { name: "音乐播放器", desc: "发现好听的歌", color: "#07C160" },
    Mini { name: "阅读时光", desc: "每日精选好文", color: "#FA9D3B" },
];

pub const NEARBY: &[Mini] = &[
    Mini { name: "科技园咖啡", desc: "距离 300m · 咖啡 · 好评 4.8", color: "#FA9D3B" },
    Mini { name: "滨江公园", desc: "距离 1.2km · 公园 · 免费", color: "#07C160" },
    Mini { name: "城市图书馆", desc: "距离 2.4km · 文化 · 周一闭馆", color: "#3D8BFD" },
    Mini { name: "夜宵小吃街", desc: "距离 1.8km · 美食 · 营业到 02:00", color: "#FA5151" },
    Mini { name: "张伟", desc: "距离 500m · 最近活跃 10 分钟前", color: "#8E44AD" },
];

pub const FRIEND_REQUESTS: &[FriendRequest] = &[
    FriendRequest { id: "wxid_new_1", name: "林小雨", alias: "xiaoyu_lin", hello: "我是设计组的小雨～" },
    FriendRequest { id: "wxid_new_2", name: "何川", alias: "hechuan", hello: "王强推荐我加你的" },
    FriendRequest { id: "wxid_new_3", name: "杨帆", alias: "yangfan_dev", hello: "同行，想交流一下 OpenHarmony 开发" },
];

pub const TAGS: &[(&str, &[&str])] = &[
    ("家人", &["爸爸", "妈妈"]),
    ("同事", &["张伟", "李娜", "王强"]),
    ("同学", &["赵敏", "周杰", "孙丽"]),
    ("设计组", &["李娜", "陈静"]),
];

pub const OFFICIALS: &[(&str, &str, &str)] = &[
    ("微信团队", "微信新功能说明：更顺手的聊天体验", "#07C160"),
    ("生活周刊", "周末去哪儿：城市周边三日游路线推荐", "#3D8BFD"),
    ("影像研究所", "摄影技巧：用手机拍出有故事感的照片", "#FA9D3B"),
    ("开发者社区", "OpenHarmony 应用开发入门", "#0A59F7"),
];

pub const FAVORITES: &[Favorite] = &[
    Favorite { title: "设计稿 v2 已定稿，周五前交付", kind: "聊天记录", source: "文件传输助手", time: "今天", color: "#07C160", icon: "chat" },
    Favorite { title: "周末去哪儿：城市周边三日游路线推荐", kind: "链接", source: "生活周刊", time: "昨天", color: "#3D8BFD", icon: "link" },
    Favorite { title: "摄影技巧：用手机拍出有故事感的照片", kind: "文章", source: "影像研究所", time: "3天前", color: "#FA9D3B", icon: "star" },
    Favorite { title: "首页设计稿-v3.pdf", kind: "文件", source: "产品讨论群", time: "4天前", color: "#FA5151", icon: "file" },
    Favorite { title: "滨江公园晚霞", kind: "图片", source: "张伟", time: "一周前", color: "#8E44AD", icon: "image" },
];

pub const CARDS: &[CardItem] = &[
    CardItem { name: "星巴克会员卡", detail: "余额 ¥128.00 · 星星 6 颗", color: "#07C160", icon: "card" },
    CardItem { name: "城市公交卡", detail: "余额 ¥42.50", color: "#3D8BFD", icon: "wallet" },
    CardItem { name: "影院优惠券", detail: "满 50 减 15 · 有效期至月底", color: "#FA5151", icon: "card" },
    CardItem { name: "奶茶店买一送一券", detail: "限指定门店使用", color: "#FA9D3B", icon: "card" },
];

pub const STICKER_PACKS: &[StickerPack] = &[
    StickerPack { name: "经典小黄脸", author: "微信表情", count: "40 个", items: &["😀", "😂", "😍", "😎", "😭", "😡", "👍", "👏", "🙏", "❤️", "🎉", "🌹"] },
    StickerPack { name: "打工人日常", author: "演示工作室", count: "12 个", items: &["💼", "💻", "☕", "⏰", "😪", "🙃", "💪", "📈", "🧋", "🚇", "🗓", "😂"] },
    StickerPack { name: "小动物乐园", author: "演示工作室", count: "12 个", items: &["🐱", "🐶", "🐰", "🐼", "🦊", "🐻", "🐨", "🐯", "🦁", "🐸", "🐧", "🦉"] },
    StickerPack { name: "美食时间", author: "演示工作室", count: "12 个", items: &["🍜", "🍚", "🍗", "🍰", "🍵", "🧋", "🍔", "🍕", "🍣", "🍎", "🍉", "🍺"] },
];

pub const SERVICES: &[(&str, &str, &str)] = &[
    ("收付款", "wallet", "#07C160"),
    ("钱包", "card", "#07C160"),
    ("信用卡还款", "card", "#3D8BFD"),
    ("手机充值", "wallet", "#3D8BFD"),
    ("出行服务", "location", "#3D8BFD"),
    ("生活缴费", "wallet", "#FA9D3B"),
    ("医疗健康", "shield", "#FA5151"),
    ("火车票机票", "location", "#3D8BFD"),
    ("电影演出", "play", "#FA5151"),
    ("酒店民宿", "location", "#FA9D3B"),
    ("美团外卖", "shopping", "#FA9D3B"),
    ("更多服务", "mini", "#8E44AD"),
];

/// Scripted incoming messages that make the offline demo feel alive.
pub const INCOMING: &[(&str, &str, &str, &str)] = &[
    ("wxid_zhangwei", "wxid_zhangwei", "张伟", "对了，晚上可能有雨，记得带伞。"),
    ("group_product@chatroom", "lina", "李娜", "新图标我重新导出了一下，一会儿发到群里。"),
    ("group_family@chatroom", "mom", "妈妈", "到家了吗？路上注意安全。"),
    ("wxid_lina", "wxid_lina", "李娜", "文件看了吗？排版有没有要调整的？"),
    ("wxid_wangqiang", "wxid_wangqiang", "王强", "语音收到没？需要我再发一遍吗？"),
    ("wxid_zhangwei", "wxid_zhangwei", "张伟", "哈哈哈好的😂"),
];

pub fn find_article(title_or_summary: &str) -> usize {
    ARTICLES
        .iter()
        .position(|a| title_or_summary.contains(a.title) || a.title.contains(title_or_summary))
        .unwrap_or(0)
}
