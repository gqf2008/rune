# 飞书（Rune · 全平台示例）

用 [Rune](../../..) 写的飞书风格客户端示例：手机端四标签页（消息 / 通讯录 / 工作台 / 我的）、会话列表、
聊天气泡与输入面板、通讯录分组、工作台应用（云文档、日历、任务、审批、考勤、多维表格等）、设置与深色模式；
同一份代码既能作为 OpenHarmony 应用（`--lib` cdylib + `rune_ohos_main!`）运行，也有桌面宿主可执行文件
（`feishu-host`，Windows / macOS / Linux）。

**服务器接口走 [飞书开放平台](https://open.feishu.cn)（`https://open.feishu.cn/open-apis`）**：
填写 User Access Token（个人身份）或 App ID + App Secret（应用身份，换取 `tenant_access_token`）
即可连接真实接口；也可以进入离线演示模式预览完整界面（演示模式下除设备能力外的数据为本地示例）。

## 界面

- **桌面版自适应布局 + 自定义标题栏**：桌面宿主使用应用自绘标题栏（`App::titlebar`：品牌、当前账号、身份标签，
  Rune 绘制最小化/最大化/关闭按钮，整条可拖动窗口），窗口默认 1040×700；内容区宽度 ≥ 700pt 时切换为飞书桌面版
  三栏布局：左侧导航栏
  （头像、搜索、加号、消息 / 通讯录 / 日历 / 云文档 / 多维表格 / 工作台 / 我的）、中间列表栏（随导航切换会话列表 /
  通讯录 / 工作台 / 我的）、右侧内容栏（聊天或页面，未选中时显示占位提示）；手机端（OHOS，412pt）保持底部四标签
  的移动版布局。
- **多 bot 登录**：登录过的 bot 保存在应用数据目录 `accounts.json`，登录页显示已保存的机器人列表，点选要登录的 bot
  即可（支持多个 bot 账号保存与一键切换：我的 → 账号与连接 → 切换 / 添加机器人；同一时刻一个 bot 在线）。
  「添加 / 授权新 bot」在当前会话之上打开登录表单（当前 bot 保持在线，只有新登录成功才切换过去；连接失败不影响当前
  会话），「返回」回到账号页（这个入口的表单不提供「先体验演示界面」）；未登录时「返回已保存的机器人」回到选择列表，
  系统返回手势同样退出表单。
  注意：`accounts.json` 目前明文保存在应用私有沙箱，正式分发应改用系统安全存储
  （鸿蒙 Asset Store Kit / Keychain / DPAPI / libsecret）或把 App Secret 放到服务端。
- **飞书授权登录（OAuth 设备流，个人身份，无需回调地址）**：与 lark-cli 相同的 RFC 8628 设备授权流程。
  在登录表单的「飞书授权登录（设备流 · 个人身份）」卡片里，点选要授权哪个 bot 的 App ID / App Secret
  （已保存的 bot 以胶囊列出，也可手动填写），点「获取授权码」；客户端用 Basic 认证调用
  `POST https://accounts.feishu.cn/oauth/v1/device_authorization` 拿到 `user_code` 与 `verification_uri_complete`
  并显示验证码，后台用 `POST https://open.feishu.cn/open-apis/authen/v2/oauth/token`
  （`grant_type=urn:ietf:params:oauth:grant-type:device_code`）轮询；点「在浏览器打开授权页」在浏览器 / 飞书 App
  中确认验证码后自动完成登录（不需要配置重定向 URL，也不需要粘贴 code）。成功后调用 `authen/v1/user_info`
  获取个人资料，`refresh_token` 失效时用 `POST https://accounts.feishu.cn/oauth/v3/token` 续期并轮换保存。
  OAuth 账号以个人身份读取会话 / 消息 / 通讯录，受开放平台已开通的用户身份权限限制（实时接收仍依赖机器人长连接，
  OAuth 账号使用定时刷新；以用户身份发送消息需在开放平台开通 `im:message` 与 `im:message.send_as_user`）。
- **后台状态提示**：通讯录无权限（如 `40004`）、会话 / 消息刷新失败、长连接中断等中间态错误不再弹 toast，
  而是显示为桌面自定义标题栏右侧一行浅色提示（移动端为顶部细条，8 秒后自动消失），完整错误只写到 stderr；
  界面文案转为简短友好的说明（如「通讯录不可用：当前应用未开通通讯录权限」），不展示原始 HTTP 状态码 / 错误码。
- **登录页**：已保存的 bot 选择列表（点选即登录），「添加 / 授权新 bot」进入表单（可从主界面「我的 → 账号与连接 →
  切换 / 添加机器人」进入，当前会话不中断）；表单含 App ID、App Secret、
  User Access Token 三个输入框（App Secret / User Access Token 默认掩码显示，点输入框右侧「显示」可查看，
  离开登录页后自动重新掩码）、「连接飞书开放平台（Bot）」按钮（调用 `authen/v1/user_info` 或
  `auth/v3/tenant_access_token/internal` + `bot/v3/info`）以及「飞书授权登录（设备流）」卡片（选 bot 凭证 →
  获取授权码 → 浏览器确认）；「先体验演示界面（无需登录）」进入离线示例；连接错误直接显示在卡片内。
- **消息**：标题 + 扫一扫 / `+` 弹出菜单（发起群聊、添加联系人、扫一扫、我的日程）；搜索栏；筛选胶囊
  （全部 / 未读 / 单聊 / 群组）；会话列表（渐变首字头像、机器人标识、置顶、免打扰、未读数、置顶/静音图标）。
- **聊天页**：返回、会话名称（群聊显示成员数）、`···` 会话信息页；时间分隔、系统提示、左右气泡
  （自己一侧为蓝色气泡）；文本、图片（真实照片气泡，点击全屏查看）、视频（真实时长，点击交给系统播放器）、
  语音条（真实录音，点击真实回放）、文件、云文档 / 链接卡片、AI/审批/日程卡片、表情；输入栏左侧麦克风
  （按住说话、松开发送、上滑取消）、输入框、表情面板、加号面板（相册、拍摄、录像、语音通话、视频通话、
  语音输入、文件、日程）。
- **通讯录**：搜索、组织架构卡片、按部门分组的成员列表（真实接口 `contact/v3/users` 与 `contact/v3/departments`，
  演示模式使用示例成员）；点击成员打开个人名片（部门、职位、邮箱、手机、Open ID，发消息 / 音视频通话）。
- **工作台**：连接状态卡片（当前身份与接口基址）、常用应用、按「效率 / 管理 / 工具」分组的应用宫格：
  云文档、日历、任务、会议、邮箱、知识库、审批、考勤、报销、OKR、绩效、招聘、多维表格、机器人、妙记、问卷、投票、打卡。
  其中日历（日程列表）、任务（可勾选待办）、审批（可通过 / 拒绝）、考勤（点击打卡）、多维表格（客户商机表）、
  云文档（最近文档 → 文档详情）有独立页面，其余展示应用介绍并可跳转飞书网页版。
- **我的**：个人资料卡片、账号与连接（名称、邮箱、手机、Open ID、User ID、Tenant Key、连接方式）、设置、
  通用（跟随系统 / 浅色 / 深色，通知开关）、关于飞书、退出登录。
- **全局搜索**：会话、联系人、工作台应用、云文档；空输入时显示热门搜索。
- **扫一扫**：进入即打开系统扫码相机（OpenHarmony 上为 ScanKit 真实取景），「从相册选取」从系统相册选图并识别
  二维码 / 条码，结果页可打开链接或再扫一次。

## 飞书开放平台接入

基址：`https://open.feishu.cn/open-apis`，请求头 `Authorization: Bearer <access_token>`。

| 用途 | 接口 |
| --- | --- |
| 应用身份换取 tenant_access_token | `POST /auth/v3/tenant_access_token/internal` |
| 机器人信息 | `GET /bot/v3/info` |
| 个人身份用户信息 | `GET /authen/v1/user_info` |
| 会话列表 | `GET /im/v1/chats?page_size=50&sort_type=ByCreateTimeAsc&user_id_type=open_id` |
| 会话历史消息 | `GET /im/v1/messages?container_id_type=chat&container_id={chat_id}&page_size=30&sort_type=ByCreateTimeDesc` |
| 发送文本消息 | `POST /im/v1/messages?receive_id_type=chat_id`（`receive_id` / `msg_type` / `content` / `uuid`） |
| 群成员 | `GET /im/v1/chats/{chat_id}/members?page_size=100&member_id_type=open_id` |
| 通讯录成员 | `GET /contact/v3/users?department_id=0&department_id_type=open_department_id&page_size=50&user_id_type=open_id` |
| 部门列表 | `GET /contact/v3/departments?parent_department_id=0&department_id_type=open_department_id&page_size=50` |
| 事件长连接 | `POST /callback/ws/endpoint`（`{"AppID","AppSecret"}`）→ `wss://…`；`pbbp2.Frame` protobuf 二进制帧（ping / event / ack），接收 `im.message.receive_v1` |
| 设备授权（OAuth） | `POST https://accounts.feishu.cn/oauth/v1/device_authorization`（Basic `AppID:AppSecret`，form `client_id` / `scope`）→ `device_code` / `user_code` / `verification_uri_complete` / `interval` / `expires_in` |
| 设备令牌轮询 | `POST https://open.feishu.cn/open-apis/authen/v2/oauth/token`（`grant_type=urn:ietf:params:oauth:grant-type:device_code`、`device_code`、`client_id`、`client_secret`）；`authorization_pending` / `slow_down` 继续轮询，成功后返回 `access_token` + `refresh_token` |

- **User Access Token**（`u-...`）：由登录页的设备流授权（或开放平台其他 OAuth 流程）获取，代表个人身份；
  示例请求的 scope 为应用已开通的用户身份权限：`im:message`、`im:message.send_as_user`、`im:message:readonly`、
  `im:chat:read`、`im:chat.members:read`、`im:message.p2p_msg:get_as_user`、`im:message.group_msg:get_as_user`、`offline_access`
  （以开放平台实际开通为准）。也可以手动粘贴已有的 User Access Token。
- **App ID / App Secret**：仅填写这两项时，示例获取 `tenant_access_token`，以应用（机器人）身份调用接口；
  只能看到机器人所在的会话，发送消息以应用身份发出。
- 消息类型解析：`text`、`post`（富文本，含 `@` 提及替换与富文本段落展平）、`image`、`file`、`audio`、
  `media`、`sticker`、`interactive`（卡片标题摘要）、`system`；其他类型显示为 `[类型]`。
- **消息接收**：配置了 App ID / App Secret 时建立飞书事件长连接（WebSocket + `pbbp2.Frame` 二进制帧，
  含 ping、分片合并与 200 回执），收到 `im.message.receive_v1` 事件后把消息写入对应会话（机器人私聊不在
  `im/v1/chats` 列表中，会在本地生成会话并保留），并弹出未读提示；需要在开放平台「事件与回调」里选择
  **长连接** 方式并订阅 `im.message.receive_v1`、开通 `im:message.p2p_msg:readonly` 等权限。
- 机器人私聊的会话标题与发言人姓名：事件只带发送者 `open_id`，收到后通过 `GET /im/v1/chats/{chat_id}/members`
  （`im:chat.members:read`）把成员 `open_id` 解析为真实姓名，并用成员姓名作为私聊会话标题；事件会话会写到应用数据目录
  `event_chats.json`，重启后保留。
- 真实模式暂只支持发送文本消息；图片 / 语音 / 视频等媒体消息在演示模式（以及示例通话）中可用。

## 演示模式（无需登录）

登录页底部「先体验演示界面（无需登录）」进入;数据来自 `src/demo.rs` 与 `src/mock_data.rs`
（飞书助手、产品研发群、设计评审群、张伟、周报提醒、客户成功团队、审批助手、极客午餐群等 8 个会话，
10 位联系人、6 个部门、18 个工作台应用、3 篇云文档、日程 / 审批 / 任务 / 多维表格示例）。
发送消息约 0.5 秒变为已发送、约 1.6 秒收到示例回复；每隔约 30 秒有模拟成员发来新消息。演示模式不连飞书服务器。

桌面宿主可以直接进入演示模式：

```bash
FEISHU_DEMO=1 cargo run --bin feishu-host
```

桌面宿主也可以用环境变量预填登录信息：`FEISHU_APP_ID`、`FEISHU_APP_SECRET`、`FEISHU_USER_TOKEN`，
加上 `FEISHU_AUTOCONNECT=1` 启动后自动连接飞书开放平台（仅从进程环境读取，不写入代码或日志）。
本地构建时设置 `FEISHU_APP_ID` / `FEISHU_APP_SECRET`（或 `FEISHU_USER_TOKEN`）可以把凭证编译进产物并自动连接，
凭证不会写入仓库或日志；不设置时登录页保持手动输入。

`FEISHU_DEMO_VIEW` 可指定起始界面：`chat`、`p2p`、`contacts`、`workspace`、`me`、`scan`、`settings`、`about`、
`approval`、`calendar`、`doc`、`search`、`chatinfo`、`plus`、`emoji`、`login`、`dark`。

### 真实设备能力（OpenHarmony）

设备能力通过共享模板的 `HostServices.deviceRequest` / `NativeBridge.completeDevice` 桥接，**用到的都是真机设备**：

- **扫一扫**：ScanKit 系统扫码相机 + 相册选图识别（`detectBarcode`）。
- **相册 / 拍摄 / 录像**：系统照片选择器、系统相机拍照与录像（`cameraPicker`），照片以真实图片气泡显示，
  视频显示真实时长并可交给系统播放器打开。
- **语音消息 / 语音输入**：真实麦克风录音（`Recorder`，内存 WAV），按住说话或点击开始 / 结束，
  点击语音条用真实音频输出播放（`AudioClipPlayer`）。
- **语音 / 视频通话**：真实麦克风采集并回环到扬声器/听筒（实时电平条），视频通话用 `Camera` 实时预览。
- 桌面宿主没有 OHOS 设备桥时这些入口退回模拟卡片。

## 构建

桌面宿主：

```bash
cargo test --lib
cargo build --bin feishu-host
```

鸿蒙交叉编译（前置：本机已装 OHOS NDK 与 `aarch64-unknown-linux-ohos` 标准库）：

```bash
export RUNE_OHOS_NDK=/path/to/ohos-sdk/native
export RUNE_OHOS_TC=/path/to/rust/toolchain     # 可选
python scripts/ohos_cross.py build --release --lib
cp target/aarch64-unknown-linux-ohos/release/librune_app.so \
   ohos/entry/libs/arm64-v8a/librune_app.so
```

Windows 上使用 Git-for-Windows MSYS Perl 构建时，`openssl-src`（TLS 依赖的 vendored OpenSSL）需要一次性准备
纯 Perl 模块与 `make.exe` 垫片（与 `ohos/example/rune_ohos_wechat` 相同）：

```bash
STRAWBERRY_PERL_LIB=/c/Strawberry/perl/lib bash scripts/setup_ohos_perl_shim.sh
export WECHAT_OHOS_PERL_SHIM=$PWD/target/ohos-perl-shim
export WECHAT_OHOS_MAKE_SHIM=$PWD/target/ohos-bin
export RUNE_OHOS_MAKE=gmake
```

DevEco / hvigor 工程（`ohos/`，`bundleName` 按本机配置，仓库不收录）：从 `ohos/template` 复制后放入
`entry/libs/arm64-v8a/librune_app.so`、`libc++_shared.so`、`libentry.so`（`libentry.so` 由模板 `entry/src/main/cpp`
经 CMake 编译得到），`module.json5` 保留 `CAMERA` / `MICROPHONE` / `INTERNET` 等权限声明，本机 SDK 要求时给
`EntryAbility` 补 `"startWindowIcon": "$media:app_icon"`，然后：

```bash
cd ohos
devecocli build --product default --build-mode debug
devecocli install -r entry/build/default/outputs/default/entry-default-signed.hap
```

## 目录

```
rune_ohos_feishu/
├─ Cargo.toml
├─ src/
│  ├─ lib.rs          # App 状态（State）、Tab/Page/Panel、轮询、演示定时器、返回处理、App 装配
│  ├─ boot.rs         # 初始状态：已保存 bot、编译期 / 环境变量凭证、演示起始界面
│  ├─ session.rs      # 账号会话：Bot / 设备流登录、切换已保存 bot、退出登录、登录页与主界面切换
│  ├─ events.rs       # 把后台线程事件（Evt）应用到 State
│  ├─ errors.rs       # 开放平台错误的用户可读文案
│  ├─ api.rs          # 飞书开放平台 HTTP 客户端（后台线程 + mpsc）：认证、会话、消息、发送、通讯录
│  ├─ oauth.rs        # 用户身份 OAuth：刷新令牌、设备授权流程（RFC 8628）
│  ├─ ws.rs           # 飞书事件长连接（WebSocket + pbbp2.Frame）与事件会话本地缓存
│  ├─ messages.rs     # 消息载荷解析：富文本展平、卡片摘要、消息项
│  ├─ model.rs        # Chat / Message / Contact / Department / UserProfile / MsgKind
│  ├─ demo.rs         # 演示会话、消息、联系人、部门与自动回复
│  ├─ mock_data.rs    # 工作台应用、云文档、日程、审批、任务示例数据
│  ├─ device.rs       # OHOS 设备桥（与 rune_ohos_wechat 相同协议）
│  ├─ media.rs        # 真实麦克风录音/回放、通话回环、实时摄像头预览、权限处理
│  ├─ theme.rs / icons.rs
│  ├─ ui/             # mod.rs、login.rs、chats.rs、chat.rs、contacts.rs、workspace.rs、me.rs、
│  │                  # overlays.rs、pages.rs、common.rs
│  ├─ tests.rs        # 单测：消息解析、富文本展平、卡片摘要、长连接帧编解码、设备流解析、错误文案、演示数据
│  └─ bin/feishu-host.rs
└─ scripts/           # ohos_cross.py、setup_ohos_perl_shim.sh
```

## 已知限制

- 真实模式仅实现了拉取会话 / 历史消息 / 通讯录与发送文本消息；群聊创建、发送富媒体、搜索服务端消息、
  云文档 / 审批 / 日历等业务接口尚未接入（工作台应用为示例页面）。
- 真实模式使用 OAuth 设备流登录（无需回调地址），未实现网页重定向回调流程；以用户身份发送消息需要应用在开放平台
  同时开通 `im:message` 与 `im:message.send_as_user`，设备流登录会一并申请。开通晚于登录的权限不会补进已有令牌，
  需要重新登录一次；权限不足导致发送失败时，提示会点名缺少的 scope。
- 通讯录接口需要相应权限；权限不足时通讯录页会显示空列表并给出提示，不影响消息页。
- 真实模式下除长连接推送外，还会定时刷新会话（10 秒）与当前会话消息（4 秒）作为兜底；长连接断线后每 5 秒重连，
  平台不保留离线事件，断线期间发出的消息不会补发。长连接状态显示在工作台顶部卡片与「账号与连接」页的「实时消息」一栏
  （已连接 / 连接失败原因）。
- 通话对端为本地模拟（真实麦克风回环 + 本机摄像头预览），没有网络推流。
- 演示模式数据全部为本地示例，不产生真实消息或交易。
