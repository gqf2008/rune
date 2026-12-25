# OpenHarmony / HarmonyOS NEXT

Native OpenHarmony support is under development. Rune targets the pure
HarmonyOS NEXT / OpenHarmony stack (ArkTS host + XComponent + NDK), not the
Android-compatible APK runtime of older HarmonyOS releases.

## What works today

- **Vulkan surface** (`rune-vk-ffi`, `rune-gpu`): `VK_OHOS_surface` binding
  (`vkCreateSurfaceOHOS`, `VkSurfaceCreateInfoOHOS`, `OHNativeWindow*`) and the
  `RawWindowHandle::OhosNdk` creation path. The OHOS target requests
  `VK_OHOS_surface` instead of the Linux Wayland/XCB/Xlib extensions, and the
  swapchain policy follows the Android path (honour the requested extent and
  tolerate `VK_SUBOPTIMAL_KHR`).
- **Embedded layer host** (`rune::embed::LayerHost`):
  `LayerHost::from_ohos_native_window` and
  `LayerHost::attach_ohos_native_window` accept an `OHNativeWindow *` from an
  ArkUI `XComponent` and create a `RawWindowHandle::OhosNdk` surface.
- **Standalone host & entry** (`rune::rune_ohos_main!` over the internal `platform::ohos` host):
  `App::run()` / `App::try_run()` and `rune::run_windows*` on OHOS route through
  `target_hooks::ohos_run_windows` into `platform::ohos` (thread-local host over
  non-generic `OhosLayerHost` + type-erased `OhosRuntimeTarget`). `rune_ohos_main!(start)`
  exports `rune_ohos_start` (once-only entry invocation). The C ABI drives XComponent
  surface create/change/destroy, resize, demand-driven frames (`rune_ohos_next_frame_delay_ms`,
  `rune_ohos_set_wake_callback`), touch, and IME (`rune_ohos_ime_commit_text` /
  `_preedit` / `_composing_text` / `_delete` / `_finish` / `_cancel` / `_enter` /
  `_move_cursor` / `_select` / `_select_all` / `_poll`, `rune_ohos_set_keyboard_inset`),
  plus `rune_ohos_set_app_dirs` for sandbox directories and `rune_ohos_set_dark_mode`
  for OS light/dark appearance (fed by ArkTS `context.config.colorMode`, never XDG/D-Bus).
- **IME, sandbox dirs and fonts**: `rune_edit::ohos_ime` is a pure state machine
  (tested on host) converting IME commit/preedit/finish/cancel/delete/enter into
  `Ime` and `Key` events, wired into the C ABI. `ohos/template` bridges HarmonyOS's
  native `OH_InputMethodController` (`libohinputmethod.so`, `ime_bridge.cpp` in
  the NAPI C++ module, no hidden ArkUI `TextInput` needed) to that C ABI: editor
  proxy callbacks push commands over a `uv_async_t` to the ArkUI UI thread (Rust's
  `HOST` is thread-local there) while synchronous `GetLeft/RightTextOfCursor` /
  `GetTextConfig` readers use a mutex-guarded cache and never touch `g_mutex`.
  `platform/ohos_ime.rs` maps `InputMode` / `EnterKeyHint` / `secure` to
  `InputMethod_TextInputType` / `InputMethod_EnterKeyType` and fills a UTF-16 text
  + caret snapshot; secure fields commit via `Key::Text` (`commit_secure_text`)
  rather than inline composition. `rune_core::dirs::set_ohos_app_dirs`
  registers `preferencesDir` / `filesDir` / `cacheDir` (OHOS never falls back to
  XDG `$HOME`). HarmonyOS ships no `libfontconfig` and no `/etc/fonts`, so
  `rune-text-fonts` gives OHOS its own `system_fonts` platform backend
  (`system_fonts/ohos.rs`) over the walked `/system/fonts` catalog
  (`ohos_font_dirs`): `sans-serif` resolves to `HarmonyOS_Sans.ttf`, CJK script
  fallback to `HarmonyOS_Sans_SC.ttf`/`TC`, emoji to `HMOSColorEmojiCompat.ttf`,
  monospace to `NotoSansMono`, math to `DejaVuMathTeXGyre.ttf` and non-Latin
  scripts to their `NotoSans<Script>` files; `fontconfig` / `fontconfig_ffi` and
  direct `fontconfig::` calls are compiled out on OHOS.
- **Peripherals: camera, screen capture, network state and runtime permissions.**
  `rune-media-av`'s `Camera` and `ScreenCapture` route `target_env = "ohos"` to native
  NDK backends instead of desktop Linux V4L2/GStreamer or PipeWire portals, and do
  not require `video::enable_playback`. Camera capture (`crates/rune-media-av/src/camera/ohos/`)
  uses CameraKit NDK (`libohcamera.so`) `CAMERA_FORMAT_YUV_420_SP` preview profiles into an
  `OH_ImageReceiverNative` (`libimage_receiver.so`) and packs per-component Y/U/V planes into
  pooled `NV12` frames on the receiver callback thread (`PlaneBufferPool`, zero steady-state
  plane allocation). Screen capture (`crates/rune-media-av/src/screen/ohos/`) uses AVScreenCapture
  NDK (`libnative_avscreen_capture.so`) with `ScreenPickerKind::SystemOwned` and HarmonyOS's
  per-session consent dialog, `OH_VIDEO_SOURCE_SURFACE_RGBA` original-stream native buffers
  mapped via `OH_NativeBuffer_MapPlanes` and packed into pooled `BGRA` frames, microphone capture
  forced off (`OH_AVScreenCapture_SetMicrophoneEnabled(false)`), and `exclude_window_numbers`
  applied through `ContentFilter` (`exclude_self` is not applied, same as Linux portal).
  `rune::network_info` (`status()` / `details()` / `local_ipv4()` / `local_ipv6()`) reads a NetManager
  (`libnet_connection.so`) default-network callback monitor whose dirty flag is also polled once
  per host frame to call `set_network_status` and `notify_network_path_change_with_driver`
  (feeding `Cx::network_status` and `App::on_network_change`); callbacks only set an atomic dirty
  flag and wake the host. `rune::permission` (`rune_core::permission`, re-exported in `rune`) is a
  general runtime permission state machine (`PermissionKind` microphone/camera/location/photo/
  bluetooth codes `1..=8`) with coalesced in-flight prompts, stale-`request_id` rejection and
  callbacks invoked outside the registry lock. It bridges over C++ `ohos_host_bridge.cpp`
  (UI-thread `uv_async_t` task queue, tri-state check `1`/`2`/`0`) to ArkTS `HostServices`
  `checkRuntimePermission` / `requestRuntimePermission` (`abilityAccessCtrl`) and back via
  `NativeBridge.completeOhosRuntimePermission` → `rune_ohos_permission_result`, and wakes Rune
  frames on completion. `module.json5` declares `GET_NETWORK_INFO` plus user-grant `CAMERA`,
  `APPROXIMATELY_LOCATION`, `LOCATION`, `ACCESS_BLUETOOTH` with reason strings; restricted ACL
  permissions (`LOCATION_IN_BACKGROUND`, `READ_IMAGEVIDEO`, `WRITE_IMAGEVIDEO`) are mapped in
  ArkTS but not declared in the default manifest. Deliberately out of Rune core scope: Wi-Fi
  hotspot/configuration and VPN profile creation (use system intents/companion crates).
- **Host template & packaging**: `ohos/template/` supplies `AppScope/app.json5`,
  root `build-profile.json5` / `oh-package.json5` / `hvigorfile.ts`, `entry/`
  ArkTS + C++ NAPI + XComponent bridge, and `scripts/ohos-run.mjs` stages the
  `.so` and builds/installs HAP via `hvigorw` and `hdc`.
  Minimum supported SDK is **API 19** (`SurfaceHolder` NDK APIs are `@since 19`):
  the OpenHarmony template sets `compatibleSdkVersion` / `targetSdkVersion` to `19`
  (numeric) and `compileSdkVersion` to `"26.0.1"` (string, with `modelVersion: "6.0.0"`
  in `oh-package.json5`); `scripts/ohos-run.mjs` aligns staged `compileSdkVersion` to
  the selected `--sdk` SDK version and creates an isolated versioned junction view
  under `target/ohos-sdk-views/oh-<fullVersion>/` for flat-layout SDKs. The commercial
  HarmonyOS retail profile uses `compatibleSdkVersion: '5.1.1(19)'` /
  `targetSdkVersion: '5.1.1(19)'` (`'5.x.y(API)'` string form is mandatory in
  `runtimeOS: "HarmonyOS"` for API 10–25) with `compileSdkVersion` omitted (default
  commercial SDK; verified `minAPIVersion` = API 19 in the built HAP and on phone).
- **Verified end-to-end with OpenHarmony 5.0.0-Release SDK (API 12)** on Windows
  (before the bridge switched to `OH_ArkUI_SurfaceHolder`, which is `@since 19` — the
  current `SurfaceHolder` bridge requires an API 19+ SDK sysroot to compile):
  real NDK cross-linking for both `arm64-v8a` and `x86_64`, C++ NAPI build against
  real NDK headers with zero warnings, `hvigor 5.6.2` `assembleHap`, public
  OpenHarmony test signing (`sign-profile` / `sign-app`), `verify-app` pass
  (`Digest verify result: true`), and HAP zip inspection confirming `module.json`,
  `ets/modules.abc`, `rune_ohos_*` exports in the packaged stripped
  `librune_app.so`, and clean `RUNPATH = [$ORIGIN]` on `libentry.so`.
- **Verified on a physical retail HarmonyOS NEXT phone (2026-12-23):** a Huawei
  phone (HarmonyOS 7.0, API 26, `arm64-v8a`) signed with a real Huawei debug
  certificate/profile via DevEco Studio 26.0 and `@deveco/deveco-cli`, installed
  with `hdc`, launched in foreground, and rendered the `rune_ohos_hello` counter
  UI (crisp text, card button, theme background, Vulkan `VK_OHOS_surface`
  swapchain) at full window size (`1320x2022` px surface, `440x674` vp viewport,
  `3.0` scale), with touch input updating the reactive counter and press state
  at exactly +1 per clean tap (verified `0 -> 1 -> 3` across three taps).
- Rust cross-checks pass for `aarch64-unknown-linux-ohos` for `rune-vk-ffi`,
  `rune-gpu`, `rune-host`, `rune-core`, `rune-edit`, `rune-text-fonts` and `rune`.
- **Hardware keyboard, mouse and scroll wheel** (`ohos_ext::input`, `napi_init.cpp`):
  the native XComponent registers NDK callbacks via
  `OH_NativeXComponent_RegisterKeyEventCallback`, `..._RegisterMouseEventCallback`
  and `..._RegisterUIInputEventCallback(..., ARKUI_UIINPUTEVENT_TYPE_AXIS)`.
  C++ forwards key code/action, mouse action/button/x/y and axis deltas to
  `rune_ohos_key_event`, `rune_ohos_mouse_event` and `rune_ohos_axis_event` in
  `OhosLayerHost`. `KeyTracker` maps OHOS keycodes (digits, letters, F1–F12, arrows,
  navigation, numpad and left/right modifiers) to physical keys, tracks Shift/Ctrl/
  Alt/Meta state (with `cmd` mirroring Ctrl for Linux-style desktop shortcuts and
  CapsLock case handling) and emits modifier updates, releasing held keys when the
  surface is hidden. Mouse buttons map left/right/middle/back/forward; axis scroll
  is scaled to wheel ticks. Mapping logic is unit-tested on host and cross-compiled
  into `librune_app.so`; physical keyboard/mouse on a phone still need on-device
  checks (mouse requires a USB/Bluetooth mouse accessory).
- **System clipboard** (`rune-transfer` `clipboard/ohos.rs` + `ohos_host_bridge.cpp`):
  `rune-transfer` builds its global clipboard slot on OHOS from an `OhosClipboardCbs`
  C callback table registered through `rune_ohos_clipboard_register_hooks`
  (weak-linked in `libentry.so`, so custom cdylibs without `rune-transfer` still
  link). Plain text and HTML writes, text reads, `clear` and `revision` map onto
  ArkTS `pasteboard.getSystemPasteboard()` synchronous calls on the ArkUI UI
  thread; non-UI callers marshal through a `uv_async_t` queue with bounded
  (`2.5 s`) condition-variable waits and shared task lifetimes so a late UI reply
  never touches freed memory. External changes bump a revision counter via
  `pasteboard.on('update')` -> `NativeBridge.notifyClipboardChanged`. `OhosLayerHost`
  owns a `clipboard::Client` and pumps receive/flush around each frame. Desktop
  Wayland/X11 primary-selection, clipboard watch and X11 backend branches are
  excluded on OHOS (`target_env = "ohos"`). Note: ArkTS `getDataSync()` carries a
  compile-time `ohos.permission.READ_PASTEBOARD` warning; the template deliberately
  does **not** declare that restricted-ACL permission in `module.json5`, so retail
  paste-permission prompts/gates are subject to the OS's own policy (write, clear
  and change notifications do not need it).
- **Haptics** (`ohos_ext::haptics.rs`): `OhosLayerHost` drains the frame's queued
  `Haptic` events (`HostState::haptics`) and plays them with
  `OH_Vibrator_PlayVibration` (`libohvibrator.z.so`, `VIBRATOR_USAGE_TOUCH`), mapping
  semantic kinds to 12–48 ms durations, with `ohos.permission.VIBRATE` declared in
  the template `module.json5` and return codes logged to hilog (`RuneHaptics`).
- **Deep links and outgoing URLs** (`ohos_ext::links.rs`, `rune-shell::open_url`,
  `EntryAbility.ets`): `EntryAbility.onCreate` and `onNewWant` forward `want.uri`
  via `NativeBridge.deliverOpenUrl` -> `rune_ohos_open_url_incoming`, sanitized by
  `sanitize_incoming_url` and delivered to `App::on_open_url` through the mobile
  incoming sink (buffered until listeners attach and the first frame settles, with
  `incoming::settle()`). Outgoing `Tx::open_url` and clicked links on OHOS route
  through `target_hooks::ohos::ohos_open_url` -> `rune_ohos_set_open_url_callback`
  -> C++ main-thread/`uv_async` dispatch -> `HostServices.openUrl` ->
  `context.openLink(url)` (works from any Rust thread).
- **File open/save and photo pickers** (`ohos_ext::picker.rs`, `HostServices.ets`):
  `OhosLayerHost` enables `host.file_dialogs` and drains `take_file_dialog` and
  `take_photo_picker` after each frame, serializing a JSON request to C++ via
  `rune_ohos_set_file_dialog_callback` (posted onto the UI loop). `HostServices`
  drives non-deprecated `picker.DocumentViewPicker` (`select`/`save`) and
  `photoAccessHelper.PhotoViewPicker` from `@kit.MediaLibraryKit`, then calls
  `NativeBridge.completeFileDialog` -> `rune_ohos_file_dialog_complete` which maps
  onto `DialogAnswer` (cancel -> `None`, error/malformed JSON ->
  `FileDialogError`). Opened documents and photos are copied through file
  descriptors into `cacheDir/rune_picked/` and returned as sandbox paths; save
  targets stay open (`fs.File`, bounded to 32 with oldest-FD eviction) and are
  exposed as `/proc/self/fd/<fd>` so Rust `FileHandle`/`std::fs` writes land directly
  at the user-selected file. Folder dialogs return `Err(FileDialogError)` (matching
  Android). MIME filter entries are skipped when building ArkTS `exts` filters.
- **Local notifications via `rune-notify`**: `rune-notify` gains an OHOS backend
  (`src/ohos.rs`) selected by `target_env = "ohos"`, and its Linux `rune-dbus`
  dependency, `linux`/`linux_format` modules, D-Bus permission/interruptions/
  settings branches are excluded on OHOS (previously `target_os = "linux"` matched
  OHOS and pulled `rune-dbus` into cross builds). Local notifications use a
  registered `OhosNotifyCbs` C table (`rune_notify_ohos_register_hooks`, weak in
  `libentry.so`) over `notificationManager` (`publish` with basic text,
  `cancel`, `cancelGroup`, `getActiveNotifications`, `isNotificationEnabledSync`,
  `requestEnableNotification(context)` for permission prompts). String notification
  ids map deterministically to positive int32 `id`s via FNV-1a; metadata cache is
  bounded to 256 entries. Each notification carries a `wantAgent` `START_ABILITY`
  whose `parameters` include a JSON `Click` payload (delivered back to
  `rune_notify::on_click`, buffered up to 16 clicks before a handler registers)
  and optional `openUrl` from `Notification.info("url", ...)` routed into
  `App::on_open_url` on tap. `rune` core itself does not depend on `rune-notify`.
- **`rune ohos` CLI**: `rune-cli` (`src/ohos/`) adds the `ohos` subcommand wrapping
  `node scripts/ohos-run.mjs`, forwarding `--app` (or leading positional crate
  shorthand), `--abi`, all script boolean/value flags and `--script`/`--node`
  overrides (script auto-located via `RUNE_OHOS_SCRIPT` or walking up from cwd /
  crate manifest; `node` via `RUNE_NODE` fallback). Non-zero script exit codes are
  preserved verbatim. See `rune ohos --help` and the CLI section below.
- **Native `OHAudio` microphone capture and speaker playback** (`rune-media-av`):
  `audio/input/ohos.rs` opens an `OH_AudioCapturer` (`libohaudio.so`) with
  `AUDIOSTREAM_SOURCE_TYPE_MIC` (full-band microphone source, so voice notes and
  speaker loopback are not suppressed by call-mode AEC/NS)
  in S16LE, converts PCM to interleaved `f32` in the capturer callback and pushes it
  into `SharedInput` (so `AudioInputStream` ring reads, `on_samples` and RMS/peak
  meters work unchanged). `audio/ohos.rs` opens an `OH_AudioRenderer` with
  `AUDIOSTREAM_USAGE_MUSIC` (loud-speaker routing for voice messages and loopback)
  pulled via `onWriteData` from a bounded byte queue (`AudioBackend::OhAudio`,
  `available_frames` backpressure and short worker `pace`); PCM `f32`/`i16` is
  converted to S16LE in the sink. `AudioInputConfig::new(48_000, 1)` and
  `AudioOutputSpec::new(SampleFormat::F32, 48_000, 2)` work through `rune`'s existing
  re-exports. Linux PulseAudio/ALSA input and device-watcher backends are excluded
  on OHOS (`watcher` uses its fallback) while GStreamer/PulseAudio-based video,
  camera, screen and recorder modules still cross-compile via runtime `dlopen`.
  The desktop-only `pulse_sink_param` string helper stays available on Linux/OHOS.
- **Microphone runtime permission bridge**: template `module.json5` declares
  `ohos.permission.MICROPHONE` (with mandatory `reason` `$string:microphone_reason`
  and `usedScene` `inuse` metadata required by hvigor PreBuild for user-grant
  permissions). `rune::mic_permission` (`state()` / `request()`,
  unit-tested on host) dispatches through a C++ host-bridge callback into ArkTS
  `HostServices.requestMicrophonePermission()` (`abilityAccessCtrl`
  `requestPermissionsFromUser`, `checkAccessTokenSync` pre-check), and ArkTS reports
  the result back through `NativeBridge.completeMicrophonePermission` ->
  C++ bridge -> `rune_ohos_mic_permission_result` which updates `mic_permission`
  state and wakes the host frame loop immediately. All new bridge symbols are weak
  references in `libentry.so` so older `cdylib`s still link.
- **RuneCord voice interaction** (`ohos/example/rune_ohos_discord/src/voice/`):
  voice-room stage grid with real-mic speaking rings and live input level meter,
  mic mute/unmute, deafen (mutes output too), push-to-talk mode with a hold-to-talk
  button, input gain and VAD sensitivity sliders, speaker mic-test loopback, a
  Discord-style connected-voice bar above text chat and "back to chat" stage
  switching; plus composer voice messages recorded from the real microphone with
  a live recording bar (duration timer, live waveform, cancel/send) and voice-note
  bubbles with real PCM-computed waveform bars, play/pause, tap/drag seek, elapsed
  time, bounded session PCM cache and background-thread WAV file encode/write
  into the sandbox cache directory. Call, recorder and playback flows use explicit
  state machines (`CallState`, `RecorderState`, `PlaybackState` stepped via
  `step_call` / `step_recorder` / `step_playback` returning `rune::machine::Effects`).
- **OHOS timer-wake clock fix**: `tx.wake_at` and `poll` deadlines live in logical
  `rt.clock` (sum of frame `dt`s), which lags `rt.wall_clock()`. `OhosLayerHost::frame_at`
  now exports `wake_after_secs = wake_from_clock_secs` (instead of the wall-clock
  difference that saturated overdue logical deadlines to `0.0`) and
  `ohos::next_frame_delay_ms` maps `Some(0.0)` to a `1 ms` timer frame rather than `-1`
  (park until touch). Timer-driven playback progress, recording timers and
  permission callbacks now advance on device without extra touches.
- **Linux `target_os = "linux"` audit & minimal-feature cross builds**: fixed OHOS
  leaks into Linux Wayland clipboard flush/receive (`rune-shell`), Linux clipboard
  backend/revision/watch (`rune-transfer`), Linux `open`/`open_system_with_token`
  (`rune-shell`), D-Bus notifications (`rune-notify`) and desktop incoming-sink cfgs
  (`rune-host`). `--no-default-features --features full-runtime` (without
  `text-edit`) also cross-compiles on OHOS via a small non-`rune-edit` IME fallback
  state machine while still exporting every strong `rune_ohos_*` symbol; both
  `full-runtime` and `full-runtime,text-edit` pass `cargo check` for
  `aarch64-unknown-linux-ohos`, as does the CI `--locked` check command extended
  with `-p rune-transfer -p rune-notify -p rune-media-av`.

  *Verification status of the items above:* all are covered by host unit tests
  (key/modifier mapping, picker JSON & outcome parsing, link callbacks, clipboard
  C-ABI fake hooks, notification JSON/FNV-id/callback round-trips, `rune ohos`
  CLI arg forwarding and exit codes, plus `mic_permission`, `platform::ohos`
  scheduling and RuneCord voice state-machine/UI tests) and cross-compile/link into
  a signed HAP with DevEco. **On-device verified on a HarmonyOS NEXT phone
  (2026-12-24)** for the audio/voice work: the `MICROPHONE` system dialog showed the
  Chinese reason string and granting started recording on the next timer frame
  without touching the screen; real `OHAudio` capture responded to external sound
  (peak ~0.5 vs ambient ~0.007), drove live recording waveform bars, speaking green
  ring and VAD state; mute/unmute, speaker loopback (`回听中`), PTT hold-to-talk
  (`正在发言（松开闭麦）` while pressed, closed on release) and hangup all worked and
  hangup released the capturer (system mic indicator cleared). Demo and recorded
  voice bubbles played to completion at exact sample counts with progressing
  waveforms and auto-reset, and recorded notes persisted WAV in background threads
  (`tid` distinct from UI) with read-back verification. Earlier non-audio bridges
  (pickers, notifications, deep links) retain their prior device-verification scope.


- **RuneCord FreeSWITCH SIP (rsipstack) + symmetric RTP + Opus**: the RuneCord
  example (`ohos/example/rune_ohos_discord/src/sip/`) integrates SIP over UDP via
  `rsipstack` 0.8 (`default-features = false`, `platform-tokio`) and audio via
  OHAudio + `opus-rs` (pure-Rust Opus codec, 48 kHz, preferred in SDP offer with
  G.711 PCMA/PCMU fallback and RFC 4733 DTMF telephone-event). Features include
  digest-authenticated REGISTER with 300 s renewal and 25 s CRLF NAT keepalive,
  persisted settings in the app sandbox (`preferences/rune-cord/sip_account.cfg`,
  `Debug` redacts the password; base-16 field encoding only, not encryption),
  outbound calls (`9196` echo, `3000` conference, any extension), incoming call
  accept/reject with global banner and in-modal buttons, mute / hold (both clear
  encoder queues so muted audio never replays late), clean local hangup without
  waiting on BYE callback delivery, and an explicit call UI state machine
  (`SipCallState` stepped by `step_call_ui`). Symmetric RTP uses a single bound
  UDP socket per leg, latches to the peer's observed RTP source (ignoring SDP
  port mismatches behind NAT), re-latches on source rebind, and keeps RTCP/
  telephone-event off the media PT. Each dialog transaction is driven on its
  own spawned task (`InviteDialog::handle` loops on `tx.receive()` until ACK).

  *SIP on-device verification (2026-12-25, HarmonyOS NEXT phone):* registered
  against a real public FreeSWITCH server (UDP 8050 profile, digest auth, 300 s
  expiry) and completed `9196` echo and `3000` conference calls with continuous
  two-way RTP (~50 pkt/s each direction, zero loss on test windows), symmetric
  RTP source latch, mute keepalive and immediate clean hangup. That FreeSWITCH
  profile's `codec-prefs` answered PCMA only, so live server calls used G.711
  PCMA after offering Opus first; LAN peer tests forcing an `opus/48000/2`
  answer verified on-device Opus TX (PT 102, 20 ms frames, RTP timestamp step
  960, ~50 pkt/s) and Opus RX decoding. Incoming call accept (two-way RTP past
  the 32 s UAS ACK timer) and reject (`603 Decline`) were verified against a LAN
  SIP test peer, along with DTMF `telephone-event` delivery and BYE direction
  labels. Real FreeSWITCH point-to-point calling between two extensions still
  requires a second test extension on the server.

  *Discord voice alignment layer (2026-12-25):* account/server credentials are
  separated from calling: `Pop::Sip` is a clean dialer (no server/password inputs,
  so opening SIP never summons the IME or exposes credentials) and `Pop::SipAccount`
  (`设置 → SIP 电话服务`, or gear button) owns server/port/extension/password plus
  auto-register (default on, also runs automatically on launch once saved). Discord
  voice channels bridge straight into FreeSWITCH targets (`voice_channel_sip_target`:
  `3000` conference by default, `1001` for the pair-programming room) and mount a
  Discord-style voice stage (`sip/stage.rs`) over the SIP state machine with local
  speaking ring, conference mix card (explicitly labelled as a single mixed RTP
  stream without per-participant roster), compact connected-voice bar over chat and
  a 6-round-button control row (mute, deafen, speaker/earpiece, More, hang up).
  Header phone icon (`header-call-btn`) starts a P2P SIP call into a full-screen
  call stage (`正在呼叫…` / `对方振铃…` / `通话中 MM:SS`, friendly peer labels instead
  of raw `sip:` URIs). Deafen mutes both mic and remote playback without overwriting
  the manual mute flag; speaker vs earpiece switches OHAudio renderer usage
  (`AudioOutputSpec::earpiece_route`, `VOICE_COMMUNICATION` vs `MUSIC`, stream
  recreated on the media worker). Hold and RTP/symmetric-RTP stats live in the
  collapsible More / 通话诊断 panels. Incoming calls ring with a synthesized local
  ringtone thread (Condvar-parked when idle, stops on answer/reject/hangup) plus a
  `rune-notify` local notification (`rune://sip` deep link opens the incoming
  banner); call end returns to chat and appends a local-only call record bubble
  (`本地通话记录` with duration `MM:SS` or unanswered/missed text).

## Target caveat

Rust's OHOS targets report `target_os = "linux"` and `target_env = "ohos"`
(`aarch64-unknown-linux-ohos`, `armv7-unknown-linux-ohos`,
`x86_64-unknown-linux-ohos`). Linux desktop code must therefore be gated with
`not(target_env = "ohos")`; do not treat `target_os = "linux"` as desktop
Linux on OHOS.

## Host architecture

```
ArkTS EntryAbility + ContentSlot(NodeContent) + outer Stack .onTouch
        │  NodeContent mount; touch in logical vp
        ▼
C++ N-API module (`libentry.so`) — `libentry.so` NAPI Init on the UI thread
  1. OH_ArkUI_GetNodeContentFromNapiValue -> NodeContent handle
  2. ArkUI_NativeNodeAPI_1::createNode(ARKUI_NODE_XCOMPONENT) (native XComponent)
  3. OH_ArkUI_SurfaceHolder_Create(nativeXc) + SurfaceCallback
  4. OH_ArkUI_NodeContent_AddNode(content, xc)
        │  OnHolderCreated / Changed / Destroyed (UI thread)
        │  OHNativeWindow* via OH_ArkUI_XComponent_GetNativeWindow(holder)
        │  physical px via GET_BUFFER_GEOMETRY (height ptr first, then width)
        ▼
Rust cdylib (`librune_app.so`, linked into `libentry.so`)
  rune_ohos_surface_created / _changed / _destroyed (UI thread)
  rune_ohos_frame via uv_async_t on the main thread's libuv loop
```

Hard-won platform rules (each one caused a crash or black screen before being
encoded in the template):

- **Native XComponent node for `SurfaceHolder`:** `OH_ArkUI_SurfaceHolder_Create`
  requires an XComponent node created through the native API; passing the
  `FrameNode` of a declarative ArkTS `<XComponent>` returns `nullptr`. Creating
  `ARKUI_NODE_XCOMPONENT` natively and adding it to a `NodeContent` mounted by
  `ContentSlot` avoids `libraryname` and ArkUI external-event loading entirely.
- **NAPI module registration must be constant-initialized:** initialize
  `static napi_module g = { .nm_version = 1, ..., .nm_register_func = Init, .nm_modname = "entry" };`
  as a literal in `.data`. A function-call initializer (e.g. `= MakeModule()`) is
  dynamically initialized and can still be all-zero when an
  `__attribute__((constructor))` calls `napi_module_register`, registering an
  empty module name and null register function (`pc=0` crash later).
- **ArkTS `.so` module mapping:** `entry/oh-package.json5` must list
  `"dependencies": { "libentry.so": "file:./src/main/cpp/types/libentry" }`, and
  `types/libentry/` needs `oh-package.json5` (`"name": "libentry.so"`,
  `"types": "./index.d.ts"`), `package.json` and `index.d.ts`. Without this the
  compiler treats `'libentry.so'` as an ArkTS sub-module (`@app:.../entry/entry`)
  instead of a native module.
- **VSync runs on a private thread:** `OH_NativeVSync_RequestFrame` invokes its
  callback on a non-UI thread, while Rune's OHOS host (`platform::ohos` `HOST`)
  is a `thread_local` living on the thread that ran `rune_ohos_start` and
  `rune_ohos_surface_created` (the ArkUI UI thread). `OnVSyncCB` therefore only
  stores the timestamp and calls `uv_async_send` on a `uv_async_t` created on
  `napi_get_uv_event_loop`; `rune_ohos_frame` runs on the UI thread. Frames are
  demand-driven (`PumpFrameOnUi` / `ScheduleNextFrame` in `napi_init.cpp`):
  after each frame `rune_ohos_next_frame_delay_ms` returns `0` (animation needs
  next vsync), `> 0` ms (timer `uv_timer_t` wake from `wake_after_secs`), or `-1`
  (idle: stop requesting frames). Touch `Down`/`Up` pump a frame immediately on
  the UI thread, `Move`/`Cancel` coalesce to the next vsync, and the runtime
  `Waker` posts `g_wakeAsync` via a C callback so async/timer wakeups render
  without an always-running vsync loop or idle full-screen redraws. `libentry.so` links
  `libuv.so` and `librune_app.so` links `libhilog_ndk.z.so` (error logs under tag
  `RuneOhos`).
- **SurfaceHolder geometry readiness:** `SurfaceCreated` can fire before
  `GET_BUFFER_GEOMETRY` returns non-zero. Deferring to `SurfaceChanged` avoids
  creating a bogus oversized initial swapchain. Never multiply callback size
  fields by scale twice; `GET_BUFFER_GEOMETRY` already returns physical pixels.
- **Per-finger touch state machine:** the C++ bridge keeps a small fixed array of
  pressed `pointerId`s (32 slots, zero heap allocation) and forwards `Down` only
  for an unpressed finger, and `Move`/`Up`/`Cancel` only for a pressed finger
  (dropping duplicate `Down` and orphan `Up`). Active fingers get `Cancel` on
  background or surface destroy. ArkTS `onTouch` forwards `event.changedTouches`
  only, never falling back to `event.touches` (which contains fingers that did
  not change state in this event).

## Build and packaging script

`scripts/ohos-run.mjs` (Node >= 18, ESM, no external dependencies) builds a Rust
`cdylib` for OpenHarmony, stages it into the C++ host's expected directory, and
optionally packages the HAP with `hvigorw` and installs/launches it with `hdc`.

The Rust package must be a Cargo workspace package with a `cdylib` target:

```toml
[lib]
crate-type = ["cdylib"]
```

The staged C++ `libentry.so` links the Rust `lib<RUNE_APP_LIB>.so` (template default
stem `rune_app` -> `librune_app.so`) and expects the `rune_ohos_*` C symbols listed
in `ohos/template/README.md` (for example `rune_ohos_start` and
`rune_ohos_surface_created`). To emit that exact file name for a crate named
`hello`, pass `--lib-name librune_app.so` (or set `-DRUNE_APP_LIB=hello` in
`entry/build-profile.json5`).

### Examples

```bash
# Print the full option reference (works without any SDK).
node scripts/ohos-run.mjs --help

# Inspect the full plan (cargo env, build, stage, hvigorw, hdc) without executing.
node scripts/ohos-run.mjs --dry-run --app hello --sdk /path/to/sdk

# Compile the Rust cdylib and stage the .so only (skip HAP packaging/install).
node scripts/ohos-run.mjs --app hello --lib-name librune_app.so --build-only \
  --sdk "$HOME/ohos-sdk"

# Release build for the x86_64 emulator ABI, then package the HAP.
node scripts/ohos-run.mjs --app rune-app --abi x86_64 --release --lib-name librune_app.so

# Stage into a complete DevEco project, build HAP, install and launch on a device.
node scripts/ohos-run.mjs --app rune-app --release \
  --project /path/to/DevEcoProject --run --device 127.0.0.1:5555
# If AppScope/app.json5 or module.json5 cannot be parsed (or the ability is custom):
node scripts/ohos-run.mjs --app rune-app --project /path/to/DevEcoProject \
  --run --bundle com.example.runeapp --ability EntryAbility
```

### `rune ohos` cargo/CLI wrapper

`cargo run -p rune-cli --bin rune -- ohos ...` (or the installed `rune` binary) is a
thin wrapper over `node scripts/ohos-run.mjs` that forwards the same options and
exit codes:

```bash
rune ohos --help

# Workspace package (cdylib target named after package or --lib-name):
rune ohos my_app --build-only --sdk /path/to/sdk

# Standalone example workspace with `[lib] name = "rune_app"` (such as RuneCord):
rune ohos --app rune_ohos_discord   --manifest-path ohos/example/rune_ohos_discord/Cargo.toml   --sdk /path/to/sdk --build-only --dry-run
```

For a standalone package outside the root Cargo workspace, pass `--manifest-path`
and the crate/package name in `--app` (`scripts/ohos-run.mjs` uses `cargo metadata`
at real build time to locate the cdylib target name and target directory).

### Supported ABIs

| `--abi` (default `arm64-v8a`) | Rust target | NDK clang `--target` | Default short arch dir |
| --- | --- | --- | --- |
| `arm64-v8a` | `aarch64-unknown-linux-ohos` | `aarch64-linux-ohos` | `arm64` |
| `x86_64` | `x86_64-unknown-linux-ohos` | `x86_64-linux-ohos` | `x86_64` |

Install the Rust target once with `rustup target add aarch64-unknown-linux-ohos`
(or `x86_64-unknown-linux-ohos`). For `x86_64` HAP builds, the script rewrites the
staged `entry/build-profile.json5` `abiFilters` to just the requested `--abi` so
hvigor's CMake pass builds only that ABI (passing `--project` directly keeps the
existing project's files untouched on disk only for files the script explicitly edits).

### SDK, NDK and cargo toolchain wiring

- SDK root comes from `--sdk`, else `OHOS_SDK_ROOT`, `HARMONY_SDK_ROOT`, or
  `DEVECO_SDK_HOME` (in that order). Non-dry-run builds fail early with the list of
  searched paths if it is missing.
- The NDK `native` directory is searched under the SDK root in:
  `native`, `default/openharmony/native`, `openharmony/native`,
  `HarmonyOS-SDK/native`, `HarmonyOS-NEXT-DB1/openharmony/native`, plus matching
  `*/openharmony/native` version folders. Pass `--sdk` at the root that contains
  (or holds the subfolder with) `native/`.
- Compiler and archiver: `$NDK/llvm/bin/clang` or `$NDK/toolchains/llvm/bin/clang`
  (`clang.exe` on Windows) and `llvm-ar`. For the Rust target `T` (`aarch64_unknown_linux_ohos` or
  `x86_64_unknown_linux_ohos`) the script sets:
  - `CARGO_TARGET_<T_UPPER>_LINKER` = clang
  - `CC_<rust-target>` and `CC_<T>` = clang, `CFLAGS_<...>` = `--target=<clang-triple> --sysroot=<NDK>/sysroot`
  - `AR_<...>` = llvm-ar
  - `CARGO_TARGET_<T_UPPER>_RUSTFLAGS` = `-C link-arg=--target=<clang-triple> -C link-arg=--sysroot=<NDK>/sysroot -C link-arg=-fuse-ld=lld`
    appended to (not replacing) any existing `CARGO_TARGET_<T_UPPER>_RUSTFLAGS` or
    `RUSTFLAGS`, because Cargo prefers target-specific rustflags over `RUSTFLAGS`.
  - RUSTFLAGS values are whitespace-split by Cargo, so avoid SDK paths containing
    spaces (the script prints a warning if the clang path contains spaces).
- Cargo runs from the repository root: `cargo build -p <app> --target <rust-target>`
  (or `cargo build --manifest-path <Cargo.toml>` with `--manifest-path`, which also
  supports standalone-workspace example crates; plus `--release` with `--release`,
  and `--target-dir <dir>` if passed; otherwise
  `CARGO_TARGET_DIR` is honoured). It then looks for
  `target/<rust-target>/<debug|release>/lib<crate_underscored>.so`.

### Project staging and `.so` placement

- Without `--project`, the template (default `ohos/template`, override with
  `--template`) is copied into `<repo>/target/ohos/<crate>` excluding `build`,
  `.cxx`, `.hvigor`, `.idea`, `node_modules` and `oh_modules` directories. Copying
  overwrites matching files in place and never deletes other files. If the
  template is absent but a previously staged project exists there, it is reused.
- With `--project <dir>`, that existing DevEco/hvigor project is used directly and
  the template is not copied over it.
- Destination library directory and file name:
  1. `--lib-dir` / `--lib-name` override everything.
  2. Otherwise `RUNE_APP_SO_DIR` and `RUNE_APP_LIB` are read from `entry/build-profile.json5`
     (`-D...` arguments) and `entry/src/main/cpp/CMakeLists.txt`, expanding
     `${CMAKE_CURRENT_SOURCE_DIR}`, `${OHOS_ARCH}` and relative paths against the
     staged project. Other `libs/...` quoted paths in CMakeLists are fallbacks.
  3. Last-resort default: `entry/src/main/cpp/libs/<arm64|x86_64>/lib<crate_underscored>.so`.
  The staging plan prints the exact source -> destination path before building.

### HAP build, install and launch

- `hvigorw` lookup: `--hvigor <path>` override, `--hvigor-home <dir>/bin/hvigorw`,
  `$HVIGOR_HOME/bin/hvigorw`, else `<project>/hvigorw` (on Windows `.bat` / `.cmd`
  first; `<project>` wrapper preferred before explicit homes only when no override
  is given).
- Runs from the staged project directory:
  `hvigorw assembleHap --mode module -p product=default --no-daemon`.
  It exports `DEVECO_SDK_HOME`, `OHOS_SDK_ROOT`, `HARMONY_SDK_ROOT`, and
  `OHOS_NDK_HOME` from the resolved SDK/NDK. `NODE_HOME` is taken from the
  environment or auto-detected from DevEco's bundled `tools/node` next to `sdk/`.
- Output HAP is located in `entry/build/default/outputs/default/` (prefers a
  `signed` `.hap` over `unsigned`, then newest mtime).
- `hdc` lookup order: `HDC` env var, `<NDK>/../toolchains/hdc[.exe]`,
  `<sdk>/toolchains/hdc[.exe]`, `<sdk>/default/openharmony/toolchains/hdc[.exe]`,
  `<sdk>/openharmony/toolchains/hdc[.exe]`, then `PATH`.
- With `--run`, executes `hdc [-t <serial>] install -r <hap>` and
  `hdc [-t <serial>] shell aa start -a <ability> -b <bundle>`. `bundleName` is read
  from `AppScope/app.json5` (or `.json`) and the ability name is the first
  `abilities[].name` in `entry/src/main/module.json5` (or `.json`), with
  `--bundle` / `--ability` overrides.
- `--build-only`, `--package-only` (skip cargo, package/sign already staged `.so`s)
  and `--run` flags: `--build-only` and `--run` are mutually exclusive. Exit codes:
  `0` on success (including `--help` and `--dry-run`), `2` for invalid CLI
  arguments, `1` for toolchain/build/package/install failures.
- **Signing flags:** `--test-sign <dir>` (OpenHarmony public test signing kit with
  `OpenHarmony.p12`, `OpenHarmonyApplication.pem`, `OpenHarmonyProfileRelease.pem`
  and `autosign.config`) or explicit `--keystore` / `--cert` / `--profile` flags.
  The script generates a signed `.p7b` for the project `bundleName` via
  `sign-profile`, signs with `sign-app`, and verifies with `verify-app` (skip with
  `--skip-verify`, override output with `--out-hap`). Passwords are read from
  `autosign.config` or `--*-pwd-env` variables, masked as `******` in printed
  commands and dry-runs, and never written into project JSON files.

### Environment variables

| Variable | Purpose |
| --- | --- |
| `OHOS_SDK_ROOT`, `HARMONY_SDK_ROOT`, `DEVECO_SDK_HOME` | SDK root candidates (used when `--sdk` is omitted) |
| `HVIGOR_HOME` | Provides `bin/hvigorw` fallback when project has no wrapper |
| `HDC` | Explicit `hdc` executable path |
| `NODE_HOME` | Node runtime for `hvigorw` (else DevEco bundled node auto-detect) |
| `CARGO_TARGET_DIR`, `RUSTFLAGS` | Honoured and merged rather than clobbered |

### Verified on this machine (2026-12-22)

Toolchain installed and exercised on Windows (no DevEco Studio required):

- OpenHarmony 5.0.0-Release public SDK / NDK (`5.0.0.71-Release`, API 12 — historical pre-`SurfaceHolder` toolchain; current template requires API 19+ SDK and builds with DevEco's API 26 SDK), `hdc` 3.1.0b,
  `app_packing_tool.jar`, `hap-sign-tool.jar` (under a local `<ohos-sdk>` root).
- `@ohos/hvigor` + `@ohos/hvigor-ohos-plugin` `5.6.2` (installed into
  `<hvigor-home>` from `https://repo.harmonyos.com/npm/`; this version
  pair matches `modelVersion: "5.0.0"` and `compileSdkVersion: 12`). OpenHarmony
  public SDK uses a flat `<sdk>/native` layout whereas hvigor expects
  `<sdk>/<api>/<component>`; `scripts/ohos-run.mjs` builds an NTFS junction view
  under `target/ohos-sdk-view/12/...` and passes it via `local.properties` and
  `OHOS_BASE_SDK_HOME` (junctions live on NTFS because exFAT volumes reject them).
- JDK 21 for `hvigor` packing and `hap-sign-tool.jar` (`--java-home`).
- Real cross-linked arm64 and x86_64 `.so`s. Verified facts about the arm64 pair:
  - `librune_app.so`: `DT_NEEDED` is only `libc.so` (Vulkan and `dlopen` loaded
    dynamically); exported 12 `rune_ohos_*` `FUNC GLOBAL DEFAULT` symbols in that
    2026-12-22 build (the current bridge exports 22).
  - `libentry.so`: `DT_NEEDED` = `librune_app.so`, `libace_napi.z.so`,
    `libace_ndk.z.so`, `libnative_window.so`, `libnative_vsync.so`,
    `libhilog_ndk.z.so`, `libc++_shared.so`, `libc.so` (plus `libuv.so` and
    `librune_app.so` -> `libhilog_ndk.z.so` with the main-thread VSync marshal and
    Rust hilog error logging added on 2026-12-23); `RUNPATH = [$ORIGIN]`;
    exports `RegisterRuneEntryModule` (`.init_array` NAPI registration for
    `nm_modname = "entry"`).

Reproduce the full script pipeline (cargo build -> stage -> hvigor `assembleHap` ->
`sign-profile` -> `sign-app` -> `verify-app`) with the bundled standalone example:

```bash
# PATH must put rustup's cargo ahead of any stale standalone cargo binary.
export PATH="$HOME/.cargo/bin:$PATH"
export OHOS_SDK_ROOT=/path/to/openharmony-sdk
export HVIGOR_HOME=/path/to/hvigor
export JAVA_HOME=/path/to/jdk-21
node scripts/ohos-run.mjs \
  --app rune_ohos_hello \
  --manifest-path ohos/example/rune_ohos_hello/Cargo.toml \
  --release --lib-name librune_app.so \
  --test-sign "$OHOS_SDK_ROOT/tools/signing" \
  --out-hap target/ohos-verified/rune-ohos-script-e2e-signed.hap
```

Verified outputs from that exact script run (`target/ohos-verified/`):

- `rune-ohos-test-signed.hap` (SHA256 `a9ba2594347e2149e00561f9b6fd46e7f4175fbebf33f30c07ca5154c7196f6a`)
- `rune-ohos-script-e2e-signed.hap` (SHA256 `b3275cea4ad7139afead370110a00f63fe53a3c2e2bd911986891000275f6dc0`);
  every entry inside both HAPs was compared byte-for-byte and is identical.
- Both contain `module.json` (`bundleName: com.example.runeapp`, `minAPIVersion: 12`),
  `ets/modules.abc`, `resources.index`, and `libs/arm64-v8a/{librune_app.so, libentry.so, libc++_shared.so}`.
  (`libs/x86_64/*.so` also got packed because `entry/libs/x86_64` existed in the
  staged tree; `abiFilters` only filters CMake targets. On-device package managers
  select the matching ABI, or add `nativeLib.filter.excludes` to slim the HAP.)
- `hap-sign-tool.jar verify-app` passes (`Digest verify result: true`,
  `verify: Verify success`); the packaged, stripped `librune_app.so` still exported
  the 12 `rune_ohos_*` symbols of that run (the current template and host use 22;
  see `ohos/template/README.md` section 1 for the exact list).

**Remaining production boundaries (not done on this machine):**

- **Commercial retail phone build & install (verified):** public OpenHarmony test
  signing (`tools/signing`) only works on OpenHarmony test builds, never on retail
  Huawei phones. For retail HarmonyOS NEXT, use DevEco Studio's commercial SDK
  (`runtimeOS: "HarmonyOS"`, `compileSdkVersion` omitted or commercial SDK >= 19,
  `compatibleSdkVersion: '5.1.1(19)'`, `targetSdkVersion: '5.1.1(19)'`,
  `deviceTypes: ["phone"]` in `module.json5`) plus `npm install -g @deveco/deveco-cli`:
  1. `devecocli auth login` (browser OAuth with your Huawei Developer account;
     keep the process stdin-fed so the readline Enter prompt proceeds).
  2. In the HarmonyOS-flavored project directory, run
     `devecocli signature generate --product default` — this creates and encrypts
     a debug `.p12`, `.cer` and UDID-bound `.p7b` profile for your connected phone
     and writes `signingConfigs` into root `build-profile.json5`. (With
     `deveco-cli 1.3.1-stable` a local preflight check rejects non-emulator USB
     serials even though the profile generator registers them; patching that
     single check or using a CLI build without it is needed for USB phones.)
  3. `devecocli build --product default --build-mode debug`, then
     `devecocli run --product default --build-mode debug` (or
     `--skip-build --uninstall`). If launch returns `10106102` the phone screen is
     locked; unlock the phone (retry `hdc shell aa start -a EntryAbility -b <bundle>`).
  - `build-profile.json5` `entry` `nativeLib.filter.enableOverride: true` packs
    `.so` files from `entry/libs/<abi>/` over CMake outputs: after editing
    `napi_init.cpp`, run a build, copy CMake's fresh `libentry.so` from
    `entry/build/default/intermediates/cmake/default/obj/<abi>/` into
    `entry/libs/<abi>/`, and build again.
  - Splash / pre-present flash: `start_window_background` is `#F0F1F4` in
    `resources/base` and `#121314` in `resources/dark` (matching light/dark
    `tok::theme` backgrounds), and `Index.ets`'s `Stack` paints
    `$r('app.color.start_window_background')` rather than `Color.Black`. Rune's
    first present then replaces a same-colour window instead of a black one while
    Vulkan device creation and pipeline compilation run on first surface attach.
    `EntryAbility.ets` also calls `setWindowBackgroundColor` (and system-bar color
    properties) to the same light/dark hex values so window backing never flashes
    black.
  - Full-screen chrome with system status bar: `setWindowLayoutFullScreen(true)`
    extends layout edge-to-edge, `setSpecificSystemBarEnabled('status', true)`
    keeps the system status bar (clock/signal/battery) visible while
    `'navigationIndicator'` and `'navigation'` stay hidden. The status bar and
    window background colours are set through `setWindowSystemBarProperties`
    (`statusBarColor` / `statusBarContentColor`) and `setWindowBackgroundColor`
    so the top bar matches app chrome instead of flashing a black strip.
    `Index.ets`'s root `Stack` adds `.expandSafeArea([SafeAreaType.SYSTEM],
    [SafeAreaEdge.TOP, SafeAreaEdge.BOTTOM])` plus `.padding({ top, bottom })`
    driven by `AppStorage` `statusBarTopVp` / `navBarBottomVp` from
    `avoidAreaChange`, where `statusBarTopVp` is the max of `TYPE_SYSTEM` and
    `TYPE_CUTOUT` top heights (so content clears camera punch-holes). Touch `y`
    subtracts `statusBarTopVp` so `Stack` touch coordinates match the padded
    XComponent origin, and `setSurfaceOrigin` reports the surface's window
    origin (vp) for `OH_CursorInfo` screen-pixel placement.
    `Index.ets` root background is bound to `AppStorage` `appBarBgHex` (and
    `EntryAbility` reserves a 20 vp bottom margin when the navigation indicator
    is hidden so the bottom input bar clears the home-gesture area). Apps that
    manage their own in-app light/dark theme can export an optional C ABI
    `uint64_t rune_ohos_app_status_bar_style()` (`0xFFRRGGBB` in the low 32 bits,
    bit 32 = dark status-bar icons; alpha 0 disables). `libentry.so` declares it
    `__attribute__((weak))` and polls it after each `rune_ohos_frame` on the UI
    thread, invoking ArkTS via `NativeBridge.setSystemBarColorCallback` only when
    the value changes so `statusBarColor`, `statusBarContentColor` and window
    background track in-app theme switches without touching OS dark mode.
  - Soft keyboard bridge (`ime_bridge.cpp`):
    - `rune_ohos_ime_poll` (UI thread, outside `g_mutex`) samples `RuntimeCore`
      into `RuneOhosImeSnapshot` (wants_keyboard, input/enter key types, reset,
      `field_tap`, caret rect px, UTF-16 text window and selection, plus a
      `composing` flag). C++ drives
      `OH_InputMethodController_Attach` / `Detach` (outside `g_mutex`, because IMF
      may synchronously invoke editor callbacks), `ShowKeyboard`,
      `NotifySelectionChange` and `NotifyCursorUpdate` (skipping redundant calls).
      While `composing != 0` (`TextEdit::ime_text()` returns `None` during inline
      preedit) C++ keeps the last committed text cache and does not push
      `NotifySelectionChange` back to the IME, which otherwise thought its preview
      had been erased and answered with `deleteBackward` / `finishPreview` loops.
    - `InputMethod_TextConfig` advertises `SetPreviewTextSupport(true)`;
      `setPreviewText` UTF-16 ranges become UTF-8 byte cursor ranges for
      `rune_ohos_ime_preedit`, `insertText` -> `Commit`, `deleteBackward/Forward` ->
      `DeleteSurroundingText`, `sendEnterKey` -> `Event::EnterKey` (Enter when idle,
      commits active preedit when composing), `finishTextPreview` -> `FinishComposing`.
    - When the user dismisses the keyboard with Back/gesture (`sendKeyboardStatus`
      `HIDE`), `suppressShow` blocks auto re-show and calls `rune_ohos_ime_finish()`;
      it clears only on field blur or `field_tap` (re-tapping the focused field
      calls `ShowKeyboard` again). Keyboard `TYPE_KEYBOARD` avoid-area height is
      passed to `rt.set_keyboard_inset` so Rune auto-scrolls focused fields above
      the keyboard. Real-time preedit/commit requires a frame after IME edits:
      `OnImeAsync` and the NAPI IME entry points call `RuneHostPumpFrameNow()`
      (immediate `rune_ohos_frame` + bridge sync on the UI thread) instead of only
      mutating state for the next touch/timer frame. Verified on Pura X View:
      keyboard attach/show, live preedit display and candidate commit (`insertText`
      UTF-16 -> UTF-8 `Commit` verified exact, e.g. `5c0f 725b 987f 5c31` ->
      `Commit("小牛顿就")` in hilog). Chinese appearing as `NO GLYPH` boxes on an
      earlier build was not an IME encoding bug: Latin-only `HarmonyOS_Sans.ttf`
      had no CJK fallback because fontconfig is absent on HarmonyOS; the dedicated
      OHOS font backend supplies `HarmonyOS_Sans_SC.ttf` for Han characters.
      Re-verified on the clean (log-free) build: entering `你好` renders crisp Han
      glyphs in the search field, candidate commits render colour emoji alongside
      Han text, and committing `button` filters the story list to `12 of 191 stories`
      with zero `RuneOhos` panics. Note the installed third-party `手心输入法` keeps
      letter-by-letter composition in its own candidate bar and calls `insertText`
      on candidate pick rather than `setPreviewText` for every keystroke.
  - TLS keys: on `target_env = "ohos"`, `std` emulates `thread_local!` with
    `pthread_key_create` (128 keys max per process) and `LazyKey` `rtassert`s to
    `abort()` when exhausted — large apps (`kit-gallery`) blew past that and
    died with `SIGABRT` inside `begin_stroke_frame` before a panic hook could
    run. `rune-core`'s single-key `tls::bank` (previously Android-only) is now
    enabled on `target_env = "ohos"`, multiplexing all facade thread-locals onto
    one key. An `OH_LOG_Print` panic hook is also installed in `platform/ohos.rs`
    so caught/unwinding panic messages reach hilog (`tag = RuneOhos`).
  - Two engine bugs surfaced when `kit-gallery` rendered on the phone:
    1. `paint/keep/cold.rs` `prepare_deferred_recs` checked `order.len() == live_n` then
       indexed `k.recs` (sized to `slot_cap`) with sparse slot indices from
       `layer_paint_order`. Switching stories with free slots in the tree pushed
       slot indices past `k.recs.len()` and panicked; `catch_unwind` in
       `rune_ohos_frame` then caught a panic mid-paint on every subsequent frame,
       leaving torn half-painted backbuffers (right-edge black bars and text
       fragments). Now uses `get_mut` to skip indices outside `k.recs`
       (`keep/cold_tests.rs` regression test).
    2. OHOS Vulkan swapchains are non-preserving (`allows_preserving == false`) and
       `incremental_present` rects are never forwarded on OHOS, yet retained
       partial damage defaulted to desktop/`MobileTbdr` policies. Partial redraws
       on unpreserved backbuffers left black comb strips at the right/bottom edges.
       `RetainedDamagePolicy` now selects `Disabled` on `target_env = "ohos"`.
  - `ohos/example/rune_ohos_kit_gallery` wraps the `kit-gallery` example as a
    `librune_app.so` cdylib (`kit_gallery::start` + `rune::rune_ohos_main!`) with
    the explorer shell enabled on `target_env = "ohos"`, for browsing every
    `rune-kit` story on a phone. Verified on a retail Pura X View (HarmonyOS NEXT
    7.0, API 26): `191` stories load, sidebar story switching and modals render
    cleanly with zero `RuneOhos` panics. Explorer `< 820vp` (`compact`) uses a
    mobile master-detail flow: full-width story list or full-width stage with
    single-axis vertical scrolling (2D `scroll_xy` axis-lock fought touch drags on
    diagrams), auto-closing the sidebar when a story is picked, and wrapping
    `explorer-controls` (`w_full`) so segmented controls never overflow the right
    screen edge. On OHOS the mermaid stories cap outer columns with `max_w_full()`
    and wrap each diagram card in a horizontal `scroll_x` `diagram_frame` so
    diagrams wider than the phone can be panned sideways inside the card while the
    page scrolls vertically. Note: on desktop `kit-gallery` `pinned_default_look_baseline`
    and two `rune-runtime-paint` `keep::scan` topology tests already fail on
    unmodified `dev` (unrelated upstream drift; not blessed here).
  - DevEco emulators were not used (`devecocli emulator start` stops until the
    user accepts the emulator license agreements); physical phone was used.
- **AppGallery release signing:** release distribution still needs your Huawei
  release certificate and release profile (never committed to the repo).

## CI cross-check

`.github/workflows/ohos.yml` runs on `ubuntu-latest` for `pull_request`, `push` to
`dev` and manual `workflow_dispatch`, path-filtered to Cargo manifests/lockfile,
`rust-toolchain.toml`, `.cargo/config.toml`, `crates/rune`, `crates/rune-core`,
`crates/rune-gpu`, `crates/rune-paint`, `crates/rune-vk-ffi`, `crates/rune-host`, `crates/rune-edit`, `crates/rune-text-fonts`, `scripts/ohos-*`,
`ohos/**`, `crates/rune-transfer/**`, `crates/rune-notify/**` and the workflow file itself.

Jobs use `permissions: contents: read`, concurrency cancellation on PRs, and:

1. `rustup toolchain install` (honours the channel pinned in `rust-toolchain.toml`)
   and `rustup target add aarch64-unknown-linux-ohos`.
2. `Swatinem/rust-cache@v2` (shared key `ohos-aarch64-unknown-linux-ohos`).
3. CLI smoke tests: `node scripts/ohos-run.mjs --help` and
   `node scripts/ohos-run.mjs --dry-run --app hello` (neither needs an SDK).
4. Required cross-check:
   `cargo check -p rune-vk-ffi -p rune-gpu -p rune -p rune-transfer -p rune-notify --target aarch64-unknown-linux-ohos --locked`.

Cross-linking device `.so` libraries and packaging HAPs need an OpenHarmony NDK/SDK
download, so CI keeps the per-PR check lightweight with `cargo check` (which needs
no linker) plus the script dry-run smoke test.

## Not implemented yet

- **Accessibility provider**: OpenHarmony's native C sysroot ships no accessibility
  provider headers (no `*accessib*` headers under `native/sysroot/usr/include`), so
  an XComponent cannot register an NDK accessibility node provider directly.
  Rune's `rune-a11y` bridges AccessKit, whose supported targets today are
  macOS, Windows, Linux and Android (no OpenHarmony adapter). HarmonyOS's native
  accessibility model is `AccessibilityExtensionAbility` (an extension process
  observing other apps) plus ArkTS component accessibility properties; bridging
  Rune's virtual node tree into ArkUI accessibility node info requires an ArkTS
  node tree bridge that has not been built yet.
- **Zero-copy video via `OH_NativeBuffer` / `VK_OHOS_external_memory`**:
  `rune-media-surface` and `rune-media-av`'s video decoding pipeline have no `target_env = "ohos"`
  code (`rune-media-av` audio input/output uses OHAudio, and camera/screen capture now have OHOS
  backends as described above) and no HarmonyOS `AVCodec`/`OH_VideoDecoder` backend producing
  `OH_NativeBuffer` frames. Importing external memory alone would have no buffer
  source to import; this needs an OHOS hardware decoder + `NativeBuffer` source
  implementation first, then `VK_OHOS_external_memory` import and display-path
  sync verification.
- **Cloud push (Huawei Push Kit)**: `rune` core's
  `Tx::register_remote_notifications` / `App::on_remote_notification` /
  `on_remote_notification_token` are currently wired to Apple APNs (iOS/macOS)
  only. HarmonyOS Push Kit requires an AppGallery Connect project linked to the
  app's signing identity (`client_id` / AGC service config), Push Kit service
  enablement and a server-side push credential to deliver remote messages; those
  account/server assets cannot be generated locally and are deliberately not
  faked. **Local notifications are implemented** through `rune-notify` (see above),
  and notification/deep-link taps use the same `want` delivery pipeline; wiring
  Push Kit's device token into `App::on_remote_notification_token` remains future
  work once an AGC project exists.
- **`rune-cpu-boot` native-window presentation host loop**: `CpuPainter` itself
  cross-compiles for OHOS, and `OHNativeWindow` software buffer entry points
  (`OH_NativeWindow_NativeWindowHandleOpt` `SET_BUFFER_GEOMETRY`, `...RequestBuffer`,
  `...FlushBuffer`, `BufferHandle.virAddr`/`stride`) exist in the NDK. However
  Android's CPU fallback is a standalone ~830-line window host loop driving
  `Runtime` outside `LayerHost`, whereas `OhosLayerHost` drives `LayerHost` over a
  Vulkan surface. Adding an OHOS software window host (buffer stride/pixel-format
  mapping and frame loop, for GPU-less devices or fallback after surface creation
  failure) still needs implementation and on-device validation.
- **Physical mouse and keyboard on-device pass**: code and unit tests are in place
  and linked into the signed HAP, but still need an on-device run with USB/Bluetooth
  keyboard and mouse (and touch-screen `keyEvent` injection does not reach XComponent
  key callbacks unless ArkUI focuses/delivers them to the XComponent).
