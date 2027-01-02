//! Demo data for the workspace apps, docs, calendar, approvals and tasks.

pub struct AppDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Resolved by `ui::common::icon_by_name`.
    pub icon: &'static str,
    pub color: &'static str,
    pub group: &'static str,
    pub desc: &'static str,
}

pub const APPS: &[AppDef] = &[
    AppDef { id: "doc", name: "云文档", icon: "doc", color: "#3370FF", group: "效率", desc: "在线协作文档、表格与思维笔记" },
    AppDef { id: "calendar", name: "日历", icon: "calendar", color: "#FF8800", group: "效率", desc: "查看和安排你的日程" },
    AppDef { id: "task", name: "任务", icon: "task", color: "#00B365", group: "效率", desc: "把待办集中到一起，团队协作跟进" },
    AppDef { id: "meeting", name: "会议", icon: "meeting", color: "#33A0FF", group: "效率", desc: "发起或加入视频会议" },
    AppDef { id: "mail", name: "邮箱", icon: "mail", color: "#5C6BFF", group: "效率", desc: "收发工作邮件" },
    AppDef { id: "wiki", name: "知识库", icon: "book", color: "#8A5CF6", group: "效率", desc: "团队知识的统一沉淀" },
    AppDef { id: "approval", name: "审批", icon: "approval", color: "#F54A45", group: "管理", desc: "请假、报销、采购等审批流程" },
    AppDef { id: "attendance", name: "考勤", icon: "attendance", color: "#FF9F0A", group: "管理", desc: "上下班打卡与考勤统计" },
    AppDef { id: "expense", name: "报销", icon: "expense", color: "#00B8A9", group: "管理", desc: "差旅和日常费用报销" },
    AppDef { id: "okr", name: "OKR", icon: "target", color: "#3370FF", group: "管理", desc: "目标与关键结果管理" },
    AppDef { id: "performance", name: "绩效", icon: "chart", color: "#9B51E0", group: "管理", desc: "周期绩效评估" },
    AppDef { id: "recruit", name: "招聘", icon: "users", color: "#F2994A", group: "管理", desc: "职位发布与候选人跟进" },
    AppDef { id: "bitable", name: "多维表格", icon: "table", color: "#00B365", group: "工具", desc: "像数据库一样管理业务数据" },
    AppDef { id: "bot", name: "机器人", icon: "robot", color: "#3370FF", group: "工具", desc: "搭建团队自定义机器人" },
    AppDef { id: "minutes", name: "妙记", icon: "doc", color: "#FF6B6B", group: "工具", desc: "会议录音自动转文字" },
    AppDef { id: "survey", name: "问卷", icon: "survey", color: "#5C6BFF", group: "工具", desc: "快速创建问卷收集反馈" },
    AppDef { id: "vote", name: "投票", icon: "approval", color: "#00B8A9", group: "工具", desc: "发起群内投票" },
    AppDef { id: "checkin", name: "打卡", icon: "attendance", color: "#FF8800", group: "工具", desc: "外勤签到与位置打卡" },
];

pub fn app_def(id: &str) -> Option<&'static AppDef> {
    APPS.iter().find(|a| a.id == id)
}

pub struct Doc {
    pub title: &'static str,
    pub owner: &'static str,
    pub updated: &'static str,
    pub body: &'static [&'static str],
}

pub const DOCS: &[Doc] = &[
    Doc {
        title: "飞书开放平台接入指南",
        owner: "林晓",
        updated: "今天 09:12",
        body: &[
            "飞书开放平台提供消息、通讯录、云文档、审批等开放接口，应用通过 App ID 和 App Secret 获取访问凭证。",
            "个人身份调用使用 user_access_token（OAuth 授权），应用身份调用使用 tenant_access_token。",
            "消息接口：GET /open-apis/im/v1/chats 获取会话列表，GET /open-apis/im/v1/messages 拉取历史消息，POST /open-apis/im/v1/messages 发送消息。",
            "通讯录接口：GET /open-apis/contact/v3/users 与 /contact/v3/departments 获取成员与部门。",
        ],
    },
    Doc {
        title: "产品需求文档 v2.3",
        owner: "张伟",
        updated: "今天 09:06",
        body: &[
            "目标：完成新版客户端登录流程与消息列表改版。",
            "范围：扫码登录、消息分组、会话置顶与免打扰、工作台常用应用。",
            "验收标准：主流程可用，关键页面响应时间小于 300ms。",
        ],
    },
    Doc {
        title: "Feishu Design Kit 2.0",
        owner: "苏晴",
        updated: "今天 09:15",
        body: &[
            "主色 #3370FF，强调色 #245BDB；圆角 6/8/12；正文字号 14/16。",
            "新版图标规范：24×24 网格、2px 描边、圆角端点。",
        ],
    },
];

pub struct Event {
    pub time: &'static str,
    pub end: &'static str,
    pub title: &'static str,
    pub place: &'static str,
}

pub const EVENTS: &[Event] = &[
    Event { time: "10:00", end: "10:30", title: "产品早会", place: "线上会议" },
    Event { time: "15:00", end: "16:00", title: "产品评审会", place: "3F 会议室" },
    Event { time: "16:30", end: "17:00", title: "设计走查", place: "线上会议" },
];

pub struct Approval {
    pub title: &'static str,
    pub applicant: &'static str,
    pub detail: &'static str,
    pub state: &'static str,
}

pub const APPROVALS: &[Approval] = &[
    Approval { title: "请假申请 · 年假", applicant: "苏晴", detail: "明天 09:00-18:00 · 共 1 天", state: "待审批" },
    Approval { title: "报销申请 · 差旅", applicant: "王磊", detail: "¥ 1,280.00 · 上海出差交通", state: "待审批" },
    Approval { title: "采购申请 · 显示器", applicant: "陈默", detail: "¥ 3,499.00 · 4K 显示器 × 1", state: "已通过" },
];

pub const TASKS: &[(&str, &str, bool)] = &[
    ("评审新版登录流程原型", "今天 15:00", false),
    ("整理客户反馈并同步多维表格", "今天 18:00", false),
    ("更新设计规范中的图标章节", "明天", true),
    ("提交本周周报", "周五 18:00", false),
];
