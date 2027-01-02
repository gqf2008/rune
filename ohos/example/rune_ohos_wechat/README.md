# 微信（Rune · OpenHarmony 示例）

用 [Rune](../../..) 写的 OpenHarmony 手机端微信客户端界面示例：四个主标签页（微信 / 通讯录 / 发现 / 我）、
聊天页、设置与深色模式，全部是 Rune 视图。协议层来自 [agent-wechat](https://github.com/gqf2008/agent-wechat)
的 `wechat-hub`（`wechat-core` / `wechat-protocol` 等）：hub 以库的形式内嵌在本进程的后台线程里，只监听
`127.0.0.1` 的临时端口，UI 线程通过一条 mpsc 命令/事件通道与回环 HTTP 接口交互，不阻塞界面。

## 界面

- **微信**：顶栏（搜索 / 加号弹出菜单：发起群聊、添加朋友、扫一扫、收付款）、搜索栏、会话列表
  （头像、名称、预览、时间、置顶灰底、免打扰图标、红点未读数）、底部未读角标。
- **聊天页**：返回、名称、`···` 聊天信息页；时间分隔、系统提示、左右气泡带小三角尾巴（自己一侧不显示头像）、
  群聊显示发言人昵称；输入栏左侧麦克风（按住说话录音、松开发送、上滑取消）、输入框、空/有文字时切换 表情+加号 / 发送 按钮；
  表情面板（点选插入输入框）、加号面板（相册、拍摄、录像、视频通话、语音通话、位置、红包、转账、语音输入、收藏）。
- **通讯录**：新的朋友、仅聊天的朋友、群聊、标签、公众号入口；按拼音首字母分组的联系人列表与右侧字母索引。
- **发现**：朋友圈、视频号、直播、扫一扫、摇一摇、看一看、搜一搜、附近、购物、游戏、小程序分组卡片。
- **我**：头像/昵称/微信号卡片、服务、收藏、朋友圈、卡包、表情、设置；设置页含账号与安全、新消息通知、
  聊天、通用（跟随系统 / 深色模式开关）、隐私、帮助与反馈、关于微信、退出登录；另有个人信息、关于微信页面。
- 浅色 / 深色两套配色跟随系统，也可在 通用 里手动切换。

## 演示模式（无需登录）

登录页底部「先体验演示界面（无需登录）」按钮进入离线示例界面，数据来自 `src/demo.rs` 与
`src/mock_data.rs`（本地假数据：7 个会话、各会话消息、13 个联系人；发送后约 0.5 秒变为已发送、
约 1.6 秒收到一句示例回复；每隔约 24 秒还会有模拟好友发来新消息，弹 Toast 或在当前会话里出现）。
演示模式不连接微信服务器、不发起登录；「我 → 设置 → 退出演示模式」回到登录页。

桌面宿主也可以用环境变量 `WECHAT_OHOS_DEMO=1` 直接进入演示模式：

```bash
WECHAT_OHOS_DEMO=1 cargo run --bin wechat-ohos-host
```

### 演示模式里能点的地方（服务器接口为本地模拟，设备能力为真实硬件）

- **聊天**：发送文本、表情面板；麦克风按住说话（真实麦克风录音为 WAV，松开发送、上滑取消，录音条显示实时电平），
  加号面板「语音输入」点击开始/再次点击发送（真实麦克风录音，20 秒自动发送）；语音条点击用真实音频输出播放。
  加号面板「相册」打开系统照片选择器，「拍摄」打开系统相机拍照，「录像」打开系统相机录视频；
  「视频通话」使用 Rune Camera 实时摄像头预览 + 真实麦克风采集，「语音通话」使用真实麦克风采集并回放到扬声器，
  静音/扬声器切换、计时、挂断后写入通话时长。位置/红包/转账发送模拟卡片（点红包领取、点转账确认收款），
  收藏跳到收藏页。真实图片消息以原图气泡显示并可点开全屏查看，视频消息显示真实时长并交给系统播放器打开，
  文件、链接（打开模拟文章页）、位置均可点击。
  聊天信息页：查找聊天记录、消息免打扰、置顶聊天、设置备注和标签、清空聊天记录。
- **搜索**：会话列表/通讯录/搜一搜里的搜索框进入全局搜索，按联系人、聊天、聊天记录过滤，热词一键填入。
- **通讯录**：新的朋友（接受后加入通讯录）、仅聊天的朋友、群聊、标签、公众号（打开文章）；
  添加朋友（搜索已有联系人/可能认识的人，可接受请求）；发起群聊（勾选联系人创建新群并进入群聊）；
  点联系人打开资料页（发消息、音视频通话）。
- **发现**：朋友圈（点赞切换、评论展示）、文章页（点赞、转发）、视频号/直播（点赞切换）、
  扫一扫（进入即打开系统扫码相机 ScanKit，真实取景识别；「从相册选取」用系统相册选图并识别其中的二维码/条码；
  取消后可再次「开始扫描」）、摇一摇（模拟摇出附近的人）、看一看、搜一搜（热词与过滤）、
  附近、购物（下单 Toast）、游戏、小程序。
- **我**：服务（收付款打开模拟收款码，可点「模拟收款」）、收藏（文章/链接可打开）、
  卡包、表情（表情包详情、添加到表情）、设置里的账号与安全、新消息通知/聊天/隐私开关
  （开关可切换并持久到本次会话状态）、通用、帮助与反馈、关于微信。

## 真实登录

登录页的二维码由内嵌 hub 向微信申请并生成 PNG，Rune 解码显示；轮询登录操作状态，扫码后在手机上确认，
成功后自动进入主界面。由于 hub 同一账号同时只允许一个登录操作，点「刷新二维码」时会先取消当前操作
（`DELETE /account-operations/{id}`）再发起新的登录；`409 operation_in_progress` 时自动短重试。
会话、消息、通讯录来自 hub 的 `/threads`、`/threads/{id}/messages`、`/contacts` 接口，发送走 `/sends`。

## 目录

```
rune_ohos_wechat/
├─ Cargo.toml              # 独立 [workspace]；依赖 rune（../../../crates/rune）与 git 上的 agent-wechat（wechat-hub）
├─ src/
│  ├─ lib.rs               # App 状态机：Boot/Login/Main、Tab/Page/Panel、Mock 交互状态、轮询与定时
│  ├─ backend.rs           # 内嵌 wechat-hub 线程 + 回环 HTTP 客户端 + JSON 解析
│  ├─ demo.rs              # 演示会话与消息数据、示例回复
│  ├─ mock_data.rs         # 演示用文章/朋友圈/视频/商品/小程序/附近/好友请求/表情包/服务等假数据
  ├─ device.rs            # OHOS 设备桥：扫码/相册选图/相机拍照录像/打开系统播放器（原生回调 + 事件队列）
  ├─ media.rs             # 真实麦克风录音与回放、通话麦克风回环、实时摄像头预览、权限与设备事件处理
│  ├─ theme.rs / icons.rs  # 浅/深色调色板、描边图标
│  ├─ ui/                  # mod.rs（根视图、底部标签栏）、login.rs、chats.rs、chat.rs、contacts.rs、
│  │                       # discover.rs、me.rs、common.rs、moments.rs、overlays.rs、
│  │                       # pages_contacts.rs、pages_discover.rs、pages_me.rs
│  ├─ tests.rs             # 单测：HTTP 解析、消息分类、时间、内嵌 hub 冒烟、409 刷新流程、通讯录解析
│  └─ bin/wechat-ohos.rs   # 桌面宿主入口（同一套界面的 Windows/macOS/Linux 窗口）
└─ scripts/                # ohos_cross.py 交叉编译 aarch64-unknown-linux-ohos；setup_ohos_perl_shim.sh 补齐 Windows Perl 模块
```

## 构建

桌面宿主：

```bash
cargo test --lib
cargo build --bin wechat-ohos-host
```

鸿蒙交叉编译（前置：本机已装 OHOS NDK 与 `aarch64-unknown-linux-ohos` 标准库；`wechat-hub` 会从
git 拉取，若本机已克隆 agent-wechat 可在 `.cargo/config.toml` 用 `[patch]` 指到本地路径）：

```bash
export RUNE_OHOS_NDK=/path/to/ohos-sdk/native   # 必填：NDK 根目录（含 llvm/bin、sysroot）
export RUNE_OHOS_TC=/path/to/rust/toolchain     # 可选：指定 Rust 工具链目录，否则用 PATH 中的 cargo
python scripts/ohos_cross.py check
python scripts/ohos_cross.py build --release --lib
cp target/aarch64-unknown-linux-ohos/release/librune_app.so \
   ohos/entry/libs/arm64-v8a/librune_app.so    # 可按需 llvm-strip 后替换
```

在 Windows 上用 Git-for-Windows 的 MSYS Perl 构建时，openssl-src 需要一次性准备纯 Perl 模块
和 `make.exe` 垫片（脚本接受 `STRAWBERRY_PERL_LIB`，输出到 `target/` 下；之后设置
`WECHAT_OHOS_PERL_SHIM`、`WECHAT_OHOS_MAKE_SHIM`、`RUNE_OHOS_MAKE=gmake`）：

```bash
STRAWBERRY_PERL_LIB=/c/Strawberry/perl/lib bash scripts/setup_ohos_perl_shim.sh
export WECHAT_OHOS_PERL_SHIM=$PWD/target/ohos-perl-shim
export WECHAT_OHOS_MAKE_SHIM=$PWD/target/ohos-bin
export RUNE_OHOS_MAKE=gmake
```

DevEco / hvigor 打包工程（`ohos/`，bundleName `dev.rune.wechat`）按本机 SDK 生成，仓库中不收录；
放入 `entry/libs/arm64-v8a/` 的 `librune_app.so`、`libc++_shared.so`、`libentry.so` 后即可打包：

打包与安装（DevEco CLI，需要登录华为开发者账号并连接设备以生成 `dev.rune.wechat` 的调试签名）：

```bash
cd ohos
devecocli signature generate --product default   # 仅首次；写入 build-profile.json5 的 signingConfigs
devecocli build --product default --build-mode debug
devecocli run --product default --build-mode debug --skip-build
```

## 已知限制 / 下一步

- 演示模式的服务器接口全部在本地模拟（不会产生真实微信消息、真实交易或远端通话对端）；但用到的本机设备能力是真实的：
  扫码相机、系统相册、系统相机拍照/录像、麦克风录音/采集、扬声器回放与实时摄像头预览。桌面宿主没有 OHOS 设备桥，
  这些入口退回模拟卡片/模拟扫描。
- 通话对端为本地模拟：语音/视频通话只采集本机麦克风（回环到扬声器/听筒用于验证音频链路）并显示本机摄像头预览，
  没有网络推流；视频消息交给系统播放器打开。
- 真实账号模式发送目前只支持文本；图片/文件/语音/视频等媒体、引用与 @ 提及、历史分页、搜索、朋友圈内容、
  收藏、音视频通话尚未接入真实 hub 路由（协议层 `wechat-hub` 已提供对应 HTTP 路由，`/avatars/{id}`、
  `/messages/{id}/image` 等可用来加载真实头像与图片）。
- 会话与消息在聊天页打开期间每 1.5s 轮询、会话列表每 2s；后续可改用 hub 的 `/events` SSE 流。
- 演示模式的头像为渐变首字，不是真实头像图片。
- 本地 `ohos/` 工程（不收录）的 `entry/src/main/module.json5` 需保留模板中的 `CAMERA`/`MICROPHONE` 等权限声明；
  若本机 SDK 要求 `startWindowIcon`，在 `EntryAbility` 中补 `"startWindowIcon": "$media:app_icon"`。
- 桌面宿主可用的 `WECHAT_OHOS_DEMO_VIEW=<名称>` 环境变量用于直接打开某个演示页面（如 `group`、`moments`、
  `scan`、`services`、`groupcreate`、`stickers`、`newfriends`、`notify`、`search`、`dark` 等）。
