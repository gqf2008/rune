# Rune OpenHarmony / HarmonyOS NEXT Host Template (ArkTS + XComponent + NAPI C++)

Self-contained ArkTS + Native C++ template that hosts a Rune Rust `cdylib` on
OpenHarmony / HarmonyOS NEXT using a native ArkUI `XComponent` node
(`ARKUI_NODE_XCOMPONENT`) mounted into an ArkTS `ContentSlot`/`NodeContent`,
driven by `OH_ArkUI_SurfaceHolder` callbacks (API 19+) and `OH_NativeVSync` frame
pacing marshaled to the UI thread through `libuv` (`uv_async_t`). No XComponent
`libraryname` or external-event native module loading is used.

```
template/
└── entry/
    ├── build-profile.json5                       # enables CMake (arm64-v8a) + RUNE_APP_LIB
    ├── obfuscation-rules.txt
    └── src/main/
        ├── module.json5                          # EntryAbility + minimal permissions
        ├── cpp/
        │   ├── CMakeLists.txt                    # builds libentry.so, links Rust cdylib + libuv
        │   ├── napi_init.cpp                     # SurfaceHolder + uv_async VSync + touch + IME bridge
        │   └── types/libentry/                   # NAPI module type package for `import ... from 'libentry.so'`
        │       ├── index.d.ts
        │       ├── package.json
        │       └── oh-package.json5
        ├── ets/
        │   ├── common/NativeBridge.ets           # typed, fallback-safe ArkTS wrapper
        │   ├── entryability/EntryAbility.ets     # lifecycle -> AppStorage + NativeBridge
        │   └── pages/Index.ets                   # full-screen ContentSlot(NodeContent) + onTouch forwarding
        └── resources/base/
            ├── element/string.json
            └── profile/main_pages.json
```

## 1. Rust crate requirements

The Rust crate must produce a **`cdylib`** and export **all 22 core C symbols**
(called by this host's `napi_init.cpp` and `ime_bridge.cpp`; all 22 except
`rune_ohos_start` are implemented by Rune's OpenHarmony backend, and `rune_ohos_start`
is emitted by `rune::rune_ohos_main!`):

```c
int32_t rune_ohos_start();
int32_t rune_ohos_surface_created(void* window, int32_t width_px, int32_t height_px, double scale);
void rune_ohos_surface_changed(void* window, int32_t width_px, int32_t height_px, double scale);
void rune_ohos_surface_destroyed(void* window);
void rune_ohos_frame(int64_t timestamp_ns);
void rune_ohos_touch(int32_t action, uint64_t pointer_id, float x, float y); // 0=DOWN,1=UP,2=MOVE,3=CANCEL; logical points (float, not double!)
void rune_ohos_ime_commit_text(const char* utf8, size_t len);
void rune_ohos_ime_composing_text(const char* utf8, size_t len);
void rune_ohos_ime_preedit(const char* utf8, size_t len, int32_t cursor_start, int32_t cursor_end);
void rune_ohos_ime_delete(int32_t before_chars, int32_t after_chars);
void rune_ohos_ime_finish();
void rune_ohos_ime_cancel();
void rune_ohos_ime_enter();
void rune_ohos_ime_move_cursor(int32_t direction);
void rune_ohos_ime_select(int32_t start_byte, int32_t end_byte); // document UTF-8 byte offsets
void rune_ohos_ime_select_all();
void rune_ohos_ime_poll(RuneOhosImeSnapshot* out); // struct in ime_bridge.h
void rune_ohos_set_app_dirs(const char* config_dir, const char* data_dir, const char* cache_dir);
int64_t rune_ohos_next_frame_delay_ms();
void rune_ohos_set_keyboard_inset(float points_vp);
void rune_ohos_set_dark_mode(int32_t dark);
void rune_ohos_set_wake_callback(uintptr_t cb); // extern "C" fn() pointer address
// Hardware keyboard, mouse and axis input (NapiXComponent callbacks):
int32_t rune_ohos_key_event(int32_t code, int32_t pressed);
int32_t rune_ohos_mouse_event(int32_t action, int32_t button, float x, float y);
int32_t rune_ohos_axis_event(float x, float y, double vertical, double horizontal);
// Host service bridges (ohos_host_bridge.cpp; strong-linked):
void rune_ohos_set_open_url_callback(uintptr_t cb);
void rune_ohos_set_file_dialog_callback(uintptr_t cb);
int32_t rune_ohos_open_url_incoming(const uint8_t* utf8, size_t len);
int32_t rune_ohos_file_dialog_complete(uint64_t id, const uint8_t* utf8, size_t len);
```

That makes **29 strong** symbols (`rune_ohos_*` provided by `rune` on OHOS, plus
`rune_ohos_start` from `rune_ohos_main!`). In addition, `libentry.so` looks up two
C callback tables through **weak** symbols (checked for null before use, so a
host cdylib without them still links):

- `rune_ohos_clipboard_register_hooks(const OhosClipboardCbs*)` from `rune-transfer`
  (linked whenever the app uses `rune` clipboard APIs). C++ passes callbacks that
  call `HostServices.clipboardWrite(text, html, secret)` / `clipboardRead()` /
  `clipboardClear()` on the ArkUI UI thread, and bumps the revision counter when
  ArkTS calls `NativeBridge.notifyClipboardChanged()`.
- `rune_notify_ohos_register_hooks(const OhosNotifyCbs*)` from `rune-notify`
  (present when the app depends on `rune-notify`). C++ calls
  `HostServices.notificationEnabled()` / `postNotification(json)` /
  `cancelNotifications(idsJson)` / `cancelNotificationGroup(group)` /
  `listDeliveredNotifications()` / `requestNotificationEnable()`, and delivers
  async results back through `NativeBridge.completeNotificationPermission(...)`
  and `NativeBridge.deliverNotificationClick(...)`.

ArkTS `HostServices` also implements `openUrl(url)` (a viewData `Want` to the browser)
and `presentFileDialog(json)` (async `DocumentViewPicker` / `PhotoViewPicker`, which
must finish by calling `NativeBridge.completeFileDialog(id, json)`). Incoming
`EntryAbility` `want.uri` and notification `runeNotifyOpenUrl` parameters reach
`App::on_open_url` through `NativeBridge.deliverOpenUrl`.

`HostServices.deviceRequest(json)` is a generic host-device hook for app-specific
operations (the template itself does not interpret the JSON). C++ calls it on the
UI thread for requests sent from the host cdylib through the weak symbols
`rune_ohos_set_device_request_callback(uintptr_t cb)` and
`rune_ohos_device_complete(uint64_t id, const uint8_t* utf8, size_t len)`; ArkTS
finishes asynchronous work by calling `NativeBridge.completeDevice(id, resultJson)`.
The `rune` cdylib exports `rune_ohos_wake_host()` so an app-owned bridge can wake
the host loop after queueing a completion. System back is intercepted at the ArkUI
page level: `pages/Index.ets` implements `onBackPress()` and forwards it to
`NativeBridge.backPressed()`, which reaches `rune_ohos_back_pressed()` and the app's
`App::on_back_gesture` handlers (`UIAbility.onBackPressed` returning `true` does not
stop the system from backgrounding the app).

Microphone runtime permission (`ohos.permission.MICROPHONE`, declared in the
template `module.json5`) is bridged through `HostServices.micPermissionGranted()` /
`requestMicrophonePermission()` (ArkTS `abilityAccessCtrl.requestPermissionsFromUser`)
and `NativeBridge.completeMicrophonePermission(granted)`. Two additional **weak**
symbols connect it to `rune::mic_permission` when the host cdylib exports them:
`rune_ohos_mic_set_permission_callback(uintptr_t cb)` (registers C++'s dispatcher
callback so `rune::mic_permission::request()` reaches ArkTS) and
`rune_ohos_mic_permission_result(int32_t granted)` (called by C++ on dialog result).

Missing any strong symbol fails static linking of `libentry.so` against your
`cdylib` (or `dlopen` on device). Verify after building with `llvm-readelf -Ws` that
all 29 `rune_ohos_*` symbols are exported (the additional 7 are listed below).

In the host crate's `Cargo.toml` (replace `<app>` with your package name):

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
rune = { git = "https://github.com/<owner>/rune", branch = "dev" }
```

Your crate root (`src/lib.rs`) must make sure the `rune_ohos_*` symbols are
linked and exported from the cdylib. Rune's `rune_ohos_main!(start)` macro
exports `rune_ohos_start` and keeps the remaining `rune_ohos_*` symbols linked; your
`start` function calls `App::new(AppSpec::new(...)).run()` (on OHOS this registers
windows with Rune's internal `platform::ohos` host rather than opening a desktop
window):

```rust
use rune::{App, AppSpec, Cx, El, col, text};

fn view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().center().child(text("Hello from Rune on HarmonyOS"))
}

fn start() {
    App::new(AppSpec::new("Hello OHOS", (360.0, 800.0), || (), view)).run();
}

rune_ohos_main!(start);
``` Verify after building:

```bash
# On Linux (or in DevEco's shell with llvm-readobj):
llvm-readelf -Ws target/aarch64-unknown-linux-ohos/release/librune_app.so | grep rune_ohos_
```

### Output `.so` name

By default CMake expects **`librune_app.so`** (`RUNE_APP_LIB=rune_app`). In
Cargo, a package named `rune-app` (hyphen) produces `librune_app.so` (underscore)
because `[lib] name` defaults to the package name with `-` replaced by `_`. If
your crate produces a different stem (say `libmy_rune.so`), set `-DRUNE_APP_LIB=my_rune`.

## 2. Build the Rust cdylib

Install the OpenHarmony Rust target and point Cargo at an OpenHarmony NDK linker
(if `rustc` does not find one automatically):

```bash
rustup target add aarch64-unknown-linux-ohos

# Optional: point at the OHOS native clang from DevEco SDK (adjust paths):
export OHOS_NDK_HOME=/path/to/DevEco-Studio/sdk/default/openharmony/native
# .cargo/config.toml (or CARGO_TARGET_* env):
# [target.aarch64-unknown-linux-ohos]
# linker = ".../llvm/bin/clang"
# rustflags = ["-C", "link-arg=--target=aarch64-linux-ohos", "-C", "link-arg=--sysroot=.../sysroot", "-C", "link-arg=-fuse-ld=lld"]

cargo build -p <app> --target aarch64-unknown-linux-ohos --release
# Output: target/aarch64-unknown-linux-ohos/release/librune_app.so
```

For the x86_64 emulator use `x86_64-unknown-linux-ohos` and `entry/libs/x86_64/`
(plus `"x86_64"` in `abiFilters`).

## 3. Copy the template into a DevEco / hvigor project

1. Create an **Empty Ability** Stage-model project in DevEco Studio (`bundleName`
   e.g. `com.example.runeapp`), or use an existing hvigor project. **Minimum
   supported SDK is API 19**: the template's `build-profile.json5` sets
   `compatibleSdkVersion: 19` and `targetSdkVersion: 19` (numeric, as required for
   OpenHarmony API 10–25). `compileSdkVersion` is the SDK you compile against
   (default `"26.0.1"`, a string as required for API 26+, enabled by
   `modelVersion: "6.0.0"` in `oh-package.json5`). The `OH_ArkUI_SurfaceHolder`
   bridge (`napi_init.cpp`) uses `@since 19` NDK APIs, so build with an API 19+
   OpenHarmony SDK/NDK (verified with DevEco's API 26.0.1 SDK on a HarmonyOS NEXT
   API 26 phone; an API 12 SDK sysroot lacks those symbols and cannot compile this
   bridge). `scripts/ohos-run.mjs` aligns the staged `compileSdkVersion` to the
   selected `--sdk` version (pass `--sdk` pointing at an installed API 19 OpenHarmony
   SDK to compile with `compileSdkVersion: 19`) and builds an isolated
   `target/ohos-sdk-views/oh-<fullVersion>/` junction view for flat-layout SDKs.
   Raising `compatibleSdkVersion` above 19 further narrows supported devices;
   lowering it to 12–18 requires an API 12–18 fallback surface bridge to avoid
   `dlopen` undefined symbols on those older devices.
2. Copy from `ohos/template/` into the project root:
   - `entry/src/main/cpp/` -> merge into `entry/src/main/cpp/` (if DevEco already
     generated `cpp/CMakeLists.txt` and `cpp/napi_init.cpp`, replace them with
     this template's files).
   - `entry/src/main/ets/common/`, `ets/pages/Index.ets`,
     `ets/entryability/EntryAbility.ets` -> replace/merge the generated files.
   - `entry/src/main/resources/base/element/string.json` and
     `resources/base/profile/main_pages.json` -> merge (keep any icon/string
     entries from your generated project; `module.json5` here intentionally
     omits `icon`/`startWindowIcon` so no binary assets are required — re-add
     `"icon": "$media:icon"` and `"startWindowIcon": "$media:startIcon"` if your
     project has them).
   - `entry/src/main/module.json5` -> merge the `EntryAbility` entry (with
     `"srcEntry": "./ets/entryability/EntryAbility.ets"`, `"skills"` home action),
     `"pages": "$profile:main_pages"`, and `"requestPermissions"` into your
     `module.json5` (keep your `bundleName` in root `AppScope/app.json5`).
   - `entry/build-profile.json5` and `entry/obfuscation-rules.txt` -> replace (or
     copy just the `externalNativeOptions` block into your `entry/build-profile.json5`).
     To customize the Rust library stem, edit `externalNativeOptions.arguments`,
     e.g. `"-DRUNE_APP_LIB=my_rune"`.
3. Stage the Rust shared library where CMake can find it:

   ```bash
   mkdir -p entry/libs/arm64-v8a
   cp target/aarch64-unknown-linux-ohos/release/librune_app.so entry/libs/arm64-v8a/
   ```

   CMake imports `entry/libs/<OHOS_ARCH>/lib<RUNE_APP_LIB>.so` and links it with
   `RUNPATH = $ORIGIN`. Copy `libc++_shared.so` into `entry/libs/<OHOS_ARCH>/` too
   (`scripts/ohos-run.mjs` stages prebuilt `entry/libs` with `enableOverride`)
   so hvigor packages `libentry.so`, `librune_app.so` and `libc++_shared.so` into
   the HAP's `libs/arm64-v8a/` directory. (You can also point `-DRUNE_APP_SO_DIR=<abs path>` directly at
   `target/aarch64-unknown-linux-ohos/release` so you only rebuild Rust.)

## 4. Configure signing

DevEco Studio: **File > Project Structure > Project > Signing Configs** ->
sign in with a Huawei developer account (or select an automatic debug profile)
and apply. DevEco writes `signingConfigs` into the root `build-profile.json5`.

For CLI signing, configure `signingConfigs` with your debug/release `.p12`,
`.cer`, and `.p7b` profile files in root `build-profile.json5`. Never commit
keystores or passwords to a public repo.

## 5. Build HAP, install, and launch

One-step CLI from the rune repo (cross-compile Rust, CMake NAPI build, hvigor HAP
packaging, OpenHarmony public test signing and `verify-app`):

```bash
node scripts/ohos-run.mjs --app rune_ohos_hello \
  --manifest-path ohos/example/rune_ohos_hello/Cargo.toml \
  --release --sdk /path/to/ohos-sdk \
  --hvigor-home /path/to/ohos-sdk/tools/hvigor --java-home /path/to/jdk-21 \
  --test-sign /path/to/ohos-sdk/tools/signing --lib-name librune_app.so
```


With DevEco's command-line tools (`hvigorw` and `hdc`) on `PATH`:

```bash
# Build release HAP (or default debug HAP: omit --mode module / -p product)
hvigorw assembleHap --mode module -p product=default --no-daemon

# Locate the built HAP (usually entry/build/default/outputs/default/entry-default-signed.hap)
ls entry/build/default/outputs/default/

# Install to a connected device / emulator (use -r to replace an existing install)
hdc list targets
hdc install -r entry/build/default/outputs/default/entry-default-signed.hap

# Launch EntryAbility (replace -b with your AppScope/app.json5 bundleName)
hdc shell aa start -a EntryAbility -b com.example.runeapp
```

Watch native logs:

```bash
hdc hilog | grep -E "RuneNapi|RuneEntryAbility"
```

## Architecture and lifecycle notes

- **Three libraries in the HAP:** `libentry.so` (this C++ NAPI module,
  `nm_modname = "entry"`), `librune_app.so` (the Rust cdylib linked into
  `libentry.so`) and `libc++_shared.so` (C++ runtime). ArkTS imports the NAPI
  module via `import runeNapi from 'libentry.so'`. For ArkTS to resolve that
  specifier as a native `.so` rather than an app sub-module,
  `entry/oh-package.json5` **must** contain
  `"dependencies": { "libentry.so": "file:./src/main/cpp/types/libentry" }`, and
  `types/libentry/` must contain `oh-package.json5` (`"name": "libentry.so"`),
  `package.json` and `index.d.ts`.
- **Constant `napi_module` initialization:** `g_runeModule` in `napi_init.cpp` is
  a brace-initialized static in `.data` (never assigned from a function return
  value) so all fields are populated before the `__attribute__((constructor))`
  `RegisterRuneEntryModule` calls `napi_module_register`.
- **Surface lifecycle (`SurfaceHolder` + native XComponent):**
  `Index.ets` renders `ContentSlot(this.rootSlot)` inside a full-screen `Stack`.
  `Stack.onAttach` calls `NativeBridge.bindSurface(this.rootSlot)` -> NAPI
  `bindSurface` (`NapiBindSurface`), which unwraps `ArkUI_NodeContentHandle` via
  `OH_ArkUI_GetNodeContentFromNapiValue`, creates an XComponent node via
  `ArkUI_NativeNodeAPI_1::createNode(ARKUI_NODE_XCOMPONENT)`, attaches
  `OH_ArkUI_SurfaceHolder` + `OH_ArkUI_SurfaceCallback`, and adds the node to
  `NodeContent` with `OH_ArkUI_NodeContent_AddNode`. `SurfaceHolder` callbacks
  run on the UI thread: `OnHolderCreatedCB` (deferred to `Changed` if
  `GET_BUFFER_GEOMETRY` is not ready) / `OnHolderChangedCB` read physical pixel
  size via `OH_NativeWindow_NativeWindowHandleOpt(win, GET_BUFFER_GEOMETRY, &h, &w)`
  (height pointer first) on `OH_ArkUI_XComponent_GetNativeWindow(holder)` and call
  `rune_ohos_surface_created` / `_changed`; `OnHolderDestroyedCB` and
  `NapiUnbindSurface` detach callbacks and dispose holder/callback **outside**
  `g_mutex`, remove and dispose the native node, and notify
  `rune_ohos_surface_destroyed`. Do not pass a declarative ArkTS `<XComponent>`
  `FrameNode` to `OH_ArkUI_SurfaceHolder_Create` — it only accepts native-created
  XComponent nodes and returns `nullptr` otherwise.
- **VSync & threading:** `OH_NativeVSync_Create` is created in NAPI `Init` and
  `uv_async_init` registers `OnMainFrameAsync` on `napi_get_uv_event_loop`.
  `OnVSyncCB` runs on a **private vsync thread**, whereas Rune's OHOS host state is
  `thread_local` on the UI thread — so `OnVSyncCB` only stores the timestamp and
  calls `uv_async_send`. `OnMainFrameAsync` runs on the UI thread, calls
  `rune_ohos_frame(timestamp_ns)` under `g_mutex`, and then calls
  `RequestVSyncIfNeeded()` so the next frame is requested only after the previous
  frame has rendered (single frame in flight, no unbounded queueing). The loop
  stops when `onBackground()` clears foreground state or surface is destroyed, and
  resumes on `onForeground()` / surface creation. All `rune_ohos_*` entry points
  therefore run on the ArkUI UI thread.
- **Touch:** ArkTS `Index.ets` forwards the outer `Stack`'s `.onTouch` using
  `event.changedTouches` **only** (no `event.touches` fallback) to NAPI
  `dispatchTouch(action, pointerId, xVp, yVp)` in logical coordinates (`vp`),
  mapping `TouchType` Down/Up/Move/Cancel -> `0/1/2/3` (`rune_ohos_touch` takes
  `float x, float y` logical units). Both the ArkTS path and native
  `MapTouchEvent` pass through `DispatchTouchFilteredLocked` under `g_mutex`: a
  fixed 32-slot per-finger pressed-id table (zero heap allocation) accepts `Down`
  only for an unpressed finger and `Move`/`Up`/`Cancel` only for a pressed finger,
  dropping duplicate `Down` and orphan `Up` events. `CancelActiveFingersLocked`
  cancels and clears held fingers on background, surface destroy and unbind.
  Legacy `OH_NativeXComponent` touch callbacks are only registered if NAPI `Init`
  is invoked with an `__NATIVE_XCOMPONENT_OBJ__` context, and
  `g_nativeTouchActive` suppresses the ArkTS path in that case.
- **IME:** `ime_bridge.cpp` bridges HarmonyOS's native `OH_InputMethodController`
  (`libohinputmethod.so`) to Rune: `SyncInternal` polls `rune_ohos_ime_poll` each
  frame/touch and attaches/detaches on focus changes, forwarding `insertText` ->
  `rune_ohos_ime_commit_text`, `setPreviewText` -> `rune_ohos_ime_preedit`,
  `deleteBackward/Forward` -> `rune_ohos_ime_delete`, `sendEnterKey` ->
  `rune_ohos_ime_enter` and `finishTextPreview` -> `rune_ohos_ime_finish` into
  Rune's `rune_edit::ohos_ime` composition state machine. Secure fields commit via
  `Key::Text` and still receive Backspace/Delete/Enter keys. Manual NAPI helpers
  `sendImeText`, `setImeComposing`, `deleteSurrounding`, `finishIme` and `cancelIme`
  remain available on `NativeBridge`.
- **Dark mode:** `EntryAbility` forwards `context.config.colorMode` via
  `NativeBridge.setDarkMode` (`rune_ohos_set_dark_mode`) before `start()` and on
  configuration/foreground changes (HarmonyOS has no XDG D-Bus color-scheme portal).
- **Sandbox directories:** `EntryAbility.onCreate` calls
  `NativeBridge.setAppDirs(preferencesDir, filesDir, cacheDir)` before `start()`,
  which calls `rune_ohos_set_app_dirs` so `Prefs` and app directories land inside
  the app's sandbox rather than desktop XDG `$HOME`.

## Installing on a retail HarmonyOS NEXT phone (commercial signing)

OpenHarmony's public test keys (`tools/signing`) are **not** accepted by retail
Huawei phones. For a physical Huawei phone running HarmonyOS NEXT, use DevEco
Studio's commercial HarmonyOS SDK and `@deveco/deveco-cli`:

1. Set the project `runtimeOS` to `"HarmonyOS"` with
   `compatibleSdkVersion: '5.1.1(19)'` / `targetSdkVersion: '5.1.1(19)'` (commercial
   HarmonyOS mode requires `'5.x.y(API)'` strings for API 10–25 — plain `19` or
   `'19'` is rejected by hvigor; `5.1.1` is the HarmonyOS release version for API 19),
   and omit `compileSdkVersion` to use the installed default commercial SDK (e.g.
   API 26.0.1; produced HAP has `minAPIVersion` = API 19 and `compileSdkVersion`
   `26.0.1.130`), and set
   `deviceTypes: ["phone"]` in `entry/src/main/module.json5`. Set
   `DEVECO_CLI_STUDIO_PATH` / `DEVECO_HOME` to your DevEco Studio directory if
   auto-detection does not find it.
2. `devecocli auth login` and log in with your Huawei Developer account in the
   browser that opens. Enable USB debugging on the phone and authorize the PC
   (`hdc list targets` shows the phone as `device`).
3. `devecocli signature generate --product default` generates a debug `.p12`,
   Huawei debug `.cer` and device-bound `.p7b` profile and fills
   `signingConfigs` in the root `build-profile.json5`.
4. `devecocli build --product default --build-mode debug` then
   `devecocli run --product default --build-mode debug` installs and launches
   `EntryAbility` on the phone. If launch reports error `10106102`, unlock the
   phone screen and retry `devecocli run --skip-build`.
5. With `nativeLib.filter.enableOverride: true` (used by `scripts/ohos-run.mjs`),
   hvigor packages `.so` files from `entry/libs/<abi>/` in preference to fresh
   CMake outputs: after rebuilding `libentry.so` via CMake, copy
   `entry/build/default/intermediates/cmake/default/obj/<abi>/libentry.so` into
   `entry/libs/<abi>/` and run `devecocli build` again.

This exact flow was verified on a Huawei phone running HarmonyOS 7.0 (API 26):
the counter demo rendered full-screen with Vulkan `VK_OHOS_surface` and touch
presses incremented the counter.
