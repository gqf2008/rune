// NAPI module entry (`libentry.so`, nm_modname = "entry") bridging ArkUI
// XComponent + NativeVSync to the Rust cdylib's `rune_ohos_*` C ABI.
#include "ime_bridge.h"
#include "ohos_host_bridge.h"

#include <ace/xcomponent/native_interface_xcomponent.h>
#include <ace/xcomponent/native_xcomponent_key_event.h>
#include <arkui/ui_input_event.h>
#include <arkui/native_interface.h>
#include <arkui/native_node.h>
#include <arkui/native_node_napi.h>
#include <hilog/log.h>
#include <napi/native_api.h>
#include <native_vsync/native_vsync.h>
#include <native_window/external_window.h>
#include <uv.h>

#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <utility>

// Exact Rust C ABI exported by the Rune OHOS backend crate (cdylib).
extern "C" {
int32_t rune_ohos_start();
int32_t rune_ohos_surface_created(void* window, int32_t width_px, int32_t height_px, double scale);
void rune_ohos_surface_changed(void* window, int32_t width_px, int32_t height_px, double scale);
void rune_ohos_surface_destroyed(void* window);
void rune_ohos_frame(int64_t timestamp_ns);
void rune_ohos_touch(int32_t action, uint64_t pointer_id, float x, float y);
void rune_ohos_ime_commit_text(const char* utf8, size_t len);
void rune_ohos_ime_composing_text(const char* utf8, size_t len);
void rune_ohos_ime_delete(int32_t before_chars, int32_t after_chars);
void rune_ohos_ime_finish();
void rune_ohos_ime_cancel();
void rune_ohos_set_app_dirs(const char* config_dir, const char* data_dir, const char* cache_dir);
int64_t rune_ohos_next_frame_delay_ms();
void rune_ohos_set_keyboard_inset(float points_vp);
void rune_ohos_set_wake_callback(uintptr_t cb);
void rune_ohos_set_dark_mode(int32_t dark);
int32_t rune_ohos_key_event(int32_t code, int32_t pressed);
int32_t rune_ohos_mouse_event(int32_t action, int32_t button, float x, float y);
int32_t rune_ohos_back_pressed();
int32_t rune_ohos_axis_event(float x, float y, double vertical, double horizontal);
// Optional app-level status-bar style hook (weak so generic apps need not export it).
__attribute__((weak)) uint64_t rune_ohos_app_status_bar_style();
}

namespace {

constexpr unsigned int kLogDomain = 0xFF00;
constexpr const char* kLogTag = "RuneNapi";
constexpr const char* kVsyncName = "RuneVSync";

#ifndef OH_NATIVE_XCOMPONENT_OBJ
#define OH_NATIVE_XCOMPONENT_OBJ "__NATIVE_XCOMPONENT_OBJ__"
#endif

std::mutex g_mutex;
OH_NativeXComponent* g_component = nullptr;
void* g_window = nullptr;
int32_t g_widthPx = 0;
int32_t g_heightPx = 0;
double g_scale = 1.0;
bool g_started = false;
bool g_surfaceAlive = false;

OH_NativeVSync* g_vsync = nullptr;
std::atomic<bool> g_vsyncPending{false};
std::atomic<bool> g_foreground{true};
// Once native DispatchTouchEvent has fired, ignore ArkTS `onTouch` duplicates.
std::atomic<bool> g_nativeTouchActive{false};

int32_t EnsureStartedLocked() {
    if (g_started) {
        return 0;
    }
    int32_t rc = rune_ohos_start();
    if (rc == 0) {
        g_started = true;
    } else {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "rune_ohos_start failed: %{public}d", rc);
    }
    return rc;
}

double ScaleLocked() {
    return g_scale > 0.0 ? g_scale : 1.0;
}

void ReadSurfaceSizeLocked(OH_NativeXComponent* component, void* window, int32_t* w, int32_t* h) {
    uint64_t width = 0;
    uint64_t height = 0;
    if (component != nullptr &&
        OH_NativeXComponent_GetXComponentSize(component, window, &width, &height) ==
            OH_NATIVEXCOMPONENT_RESULT_SUCCESS &&
        width > 0 && height > 0) {
        *w = static_cast<int32_t>(width);
        *h = static_cast<int32_t>(height);
    }
}

bool CanRenderLocked() {
    return g_surfaceAlive && g_window != nullptr && g_foreground.load();
}

void RequestVSyncIfNeeded();

uv_async_t g_frameAsync;
bool g_frameAsyncInited = false;
std::atomic<long long> g_pendingFrameTs{0};
uv_async_t g_wakeAsync;
bool g_wakeAsyncInited = false;
uv_timer_t g_frameTimer;
bool g_frameTimerInited = false;
std::atomic<bool> g_frameNeeded{true};
napi_env g_chromeEnv = nullptr;
napi_ref g_chromeCbRef = nullptr;
uint64_t g_lastChromeStyle = 0;
bool g_chromeStyleValid = false;
std::atomic<double> g_originXvp{0.0};
std::atomic<double> g_originYvp{0.0};
void RequestVSyncIfNeeded();
void ScheduleNextFrame();

void NotifyAppChromeIfChanged(bool force) {
    if (g_chromeEnv == nullptr || g_chromeCbRef == nullptr) {
        return;
    }
    if (&rune_ohos_app_status_bar_style == nullptr) {
        return;
    }
    uint64_t style = rune_ohos_app_status_bar_style();
    uint32_t argb = static_cast<uint32_t>(style & 0xFFFFFFFFull);
    if ((argb & 0xFF000000u) == 0) {
        return;
    }
    if (!force && g_chromeStyleValid && g_lastChromeStyle == style) {
        return;
    }
    napi_env env = g_chromeEnv;
    napi_value cb = nullptr;
    if (napi_get_reference_value(env, g_chromeCbRef, &cb) != napi_ok || cb == nullptr) {
        return;
    }
    g_lastChromeStyle = style;
    g_chromeStyleValid = true;
    uint32_t darkIcons = static_cast<uint32_t>((style >> 32) & 1u);
    char bgBuf[16];
    char fgBuf[16];
    std::snprintf(bgBuf, sizeof(bgBuf), "#%06X", static_cast<unsigned>(argb & 0x00FFFFFFu));
    std::snprintf(fgBuf, sizeof(fgBuf), "%s", darkIcons ? "#232428" : "#F2F3F5");
    napi_value args[2] = {nullptr, nullptr};
    napi_create_string_utf8(env, bgBuf, NAPI_AUTO_LENGTH, &args[0]);
    napi_create_string_utf8(env, fgBuf, NAPI_AUTO_LENGTH, &args[1]);
    napi_value undefined = nullptr;
    napi_get_undefined(env, &undefined);
    napi_call_function(env, undefined, cb, 2, args, nullptr);
}

void PumpFrameOnUi(int64_t tsNs) {
    if (g_frameTimerInited) {
        uv_timer_stop(&g_frameTimer);
    }
    g_frameNeeded.store(false);
    double scale = 1.0;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (!CanRenderLocked()) {
            g_frameNeeded.store(true);
            return;
        }
        scale = g_scale > 0.0 ? g_scale : 1.0;
        rune_ohos_frame(tsNs);
    }
    RuneImeBridge_Sync(scale, g_originXvp.load(), g_originYvp.load());
    NotifyAppChromeIfChanged(false);
    ScheduleNextFrame();
}

void OnFrameTimer(uv_timer_t* handle) {
    (void)handle;
    g_frameNeeded.store(true);
    PumpFrameOnUi(0);
}

// Runs on the ArkUI UI thread's libuv loop (vsync tick or explicit touch pump).
void OnMainFrameAsync(uv_async_t* handle) {
    (void)handle;
    PumpFrameOnUi(g_pendingFrameTs.load());
}

// Immediate runtime waker delivery (timers, async state changes); ts=0 uses monotonic now().
void OnWakeAsync(uv_async_t* handle) {
    (void)handle;
    PumpFrameOnUi(0);
}

// Registered with Rust `RuntimeCore` waker: may be called on ANY thread (or re-entrantly from
// inside a frame while holding g_mutex), so only set an atomic and post a libuv async handle.
void OnRustWakeCallback() {
    g_frameNeeded.store(true);
    if (g_wakeAsyncInited) {
        uv_async_send(&g_wakeAsync);
    }
}

void OnVSyncCB(long long timestampNs, void* data) {
    (void)data;
    g_vsyncPending.store(false);
    // OH_NativeVSync delivers callbacks on a private vsync thread; marshal to the
    // main thread so Rust's thread-local host state and Runtime are used safely.
    if (g_frameAsyncInited) {
        g_pendingFrameTs.store(static_cast<long long>(timestampNs));
        uv_async_send(&g_frameAsync);
    }
}

// Must NOT be called while holding g_mutex: RequestFrame may wake the vsync
// thread immediately. `g_vsyncPending` deduplicates outstanding requests.
void RequestVSyncIfNeeded() {
    bool shouldSchedule = false;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        shouldSchedule = CanRenderLocked() && g_vsync != nullptr && !g_vsyncPending.load();
        if (shouldSchedule) {
            g_vsyncPending.store(true);
        }
    }
    if (shouldSchedule) {
        int rc = OH_NativeVSync_RequestFrame(g_vsync, OnVSyncCB, nullptr);
        if (rc != 0) {
            g_vsyncPending.store(false);
            OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "RequestFrame failed: %{public}d", rc);
        }
    }
}

// Demand-driven frame scheduling (UI thread only, never holding g_mutex).
void ScheduleNextFrame() {
    if (!g_foreground.load()) {
        return;
    }
    int64_t delayMs = -1;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (!CanRenderLocked()) {
            return;
        }
        delayMs = rune_ohos_next_frame_delay_ms();
    }
    if (delayMs == 0 || g_frameNeeded.load()) {
        RequestVSyncIfNeeded();
    } else if (delayMs > 0 && g_frameTimerInited) {
        uv_timer_start(&g_frameTimer, OnFrameTimer, static_cast<uint64_t>(delayMs), 0);
    }
}

// Per-finger press state machine (bounded, allocation-free). Callers hold g_mutex.
uint64_t g_downFingerIds[32] = {};
size_t g_downFingerCount = 0;

int FindDownFingerLocked(uint64_t id) {
    for (size_t i = 0; i < g_downFingerCount; ++i) {
        if (g_downFingerIds[i] == id) {
            return static_cast<int>(i);
        }
    }
    return -1;
}

// Filters duplicate `Down` (finger already down) and orphan `Move`/`Up`/`Cancel`
// (finger not down) so duplicated or malformed bridge events cannot synthesize
// extra presses.
bool DispatchTouchFilteredLocked(int32_t action, uint64_t pointerId, float x, float y) {
    if (!g_surfaceAlive) {
        return false;
    }
    int slot = FindDownFingerLocked(pointerId);
    switch (action) {
        case 0: // Down
            if (slot >= 0 || g_downFingerCount >= 32) {
                return false;
            }
            g_downFingerIds[g_downFingerCount++] = pointerId;
            rune_ohos_touch(0, pointerId, x, y);
            return true;
        case 2: // Move
            if (slot < 0) {
                return false;
            }
            rune_ohos_touch(2, pointerId, x, y);
            return true;
        case 1: // Up
        case 3: // Cancel
            if (slot < 0) {
                return false;
            }
            g_downFingerIds[slot] = g_downFingerIds[--g_downFingerCount];
            rune_ohos_touch(action, pointerId, x, y);
            return true;
        default:
            return false;
    }
}

// Sends Cancel for fingers still down and clears state. Callers hold g_mutex.
void CancelActiveFingersLocked() {
    if (g_downFingerCount == 0) {
        return;
    }
    if (g_surfaceAlive) {
        for (size_t i = 0; i < g_downFingerCount; ++i) {
            rune_ohos_touch(3, g_downFingerIds[i], 0.0f, 0.0f);
        }
    }
    g_downFingerCount = 0;
}

void MapTouchEvent(OH_NativeXComponent* component, void* window) {
    OH_NativeXComponent_TouchEvent touchEvent{};
    if (OH_NativeXComponent_GetTouchEvent(component, window, &touchEvent) !=
        OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        return;
    }
    int32_t action = -1;
    switch (touchEvent.type) {
        case OH_NATIVEXCOMPONENT_DOWN:
            action = 0;
            break;
        case OH_NATIVEXCOMPONENT_UP:
            action = 1;
            break;
        case OH_NATIVEXCOMPONENT_MOVE:
            action = 2;
            break;
        case OH_NATIVEXCOMPONENT_CANCEL:
            action = 3;
            break;
        default:
            return;
    }

    bool dispatched = false;
    double scale = 1.0;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        scale = ScaleLocked();
        // touchEvent.x/y are physical px relative to the XComponent top-left.
        // `touchEvent.id` / `x` / `y` describe the finger that triggered this event.
        dispatched = DispatchTouchFilteredLocked(action, static_cast<uint64_t>(touchEvent.id),
                                                 static_cast<float>(touchEvent.x / scale),
                                                 static_cast<float>(touchEvent.y / scale));
    }
    if (dispatched) {
        // Native DispatchTouchEvent suppresses ArkTS touch, so it must drive frame scheduling too.
        g_frameNeeded.store(true);
        if (action == 0 || action == 1) {
            PumpFrameOnUi(0);
        } else {
            RequestVSyncIfNeeded();
        }
        RuneImeBridge_Sync(scale, g_originXvp.load(), g_originYvp.load());
    }
}

void OnSurfaceCreatedCB(OH_NativeXComponent* component, void* window) {
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        EnsureStartedLocked();
        int32_t w = g_widthPx;
        int32_t h = g_heightPx;
        ReadSurfaceSizeLocked(component, window, &w, &h);
        g_component = component;
        g_window = window;
        g_widthPx = w;
        g_heightPx = h;
        double scale = ScaleLocked();
        g_surfaceAlive = true;
        int32_t rc = rune_ohos_surface_created(window, w, h, scale);
        OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag,
                     "SurfaceCreated: %{public}dx%{public}d scale=%{public}.3f rc=%{public}d",
                     w, h, scale, rc);
    }
    g_frameNeeded.store(true);
    RequestVSyncIfNeeded();
}

void OnSurfaceChangedCB(OH_NativeXComponent* component, void* window) {
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        EnsureStartedLocked();
        void* target = window != nullptr ? window : g_window;
        int32_t w = g_widthPx;
        int32_t h = g_heightPx;
        ReadSurfaceSizeLocked(component, target, &w, &h);
        g_component = component;
        g_window = target;
        g_widthPx = w;
        g_heightPx = h;
        double scale = ScaleLocked();
        if (g_surfaceAlive) {
            rune_ohos_surface_changed(target, w, h, scale);
        } else {
            g_surfaceAlive = true;
            rune_ohos_surface_created(target, w, h, scale);
        }
        OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag,
                     "SurfaceChanged: %{public}dx%{public}d scale=%{public}.3f", w, h, scale);
    }
    g_frameNeeded.store(true);
    RequestVSyncIfNeeded();
}

void OnSurfaceDestroyedCB(OH_NativeXComponent* component, void* window) {
    (void)component;
    std::lock_guard<std::mutex> lock(g_mutex);
    void* target = g_window != nullptr ? g_window : window;
    CancelActiveFingersLocked();
    if (g_surfaceAlive && target != nullptr) {
        rune_ohos_surface_destroyed(target);
    }
    g_surfaceAlive = false;
    g_window = nullptr;
    g_widthPx = 0;
    g_heightPx = 0;
    OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag, "SurfaceDestroyed");
}

void DispatchTouchEventCB(OH_NativeXComponent* component, void* window) {
    g_nativeTouchActive.store(true);
    MapTouchEvent(component, window);
}

void OnKeyEventCB(OH_NativeXComponent* component, void* window) {
    (void)window;
    if (component == nullptr) {
        return;
    }
    OH_NativeXComponent_KeyEvent* keyEvent = nullptr;
    if (OH_NativeXComponent_GetKeyEvent(component, &keyEvent) != OH_NATIVEXCOMPONENT_RESULT_SUCCESS ||
        keyEvent == nullptr) {
        return;
    }
    OH_NativeXComponent_KeyAction action = OH_NATIVEXCOMPONENT_KEY_ACTION_UNKNOWN;
    OH_NativeXComponent_KeyCode code = KEY_UNKNOWN;
    if (OH_NativeXComponent_GetKeyEventAction(keyEvent, &action) != OH_NATIVEXCOMPONENT_RESULT_SUCCESS ||
        OH_NativeXComponent_GetKeyEventCode(keyEvent, &code) != OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        return;
    }
    if (action != OH_NATIVEXCOMPONENT_KEY_ACTION_DOWN && action != OH_NATIVEXCOMPONENT_KEY_ACTION_UP) {
        return;
    }
    double scale = 1.0;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        scale = ScaleLocked();
    }
    int32_t rc = rune_ohos_key_event(static_cast<int32_t>(code),
                                     action == OH_NATIVEXCOMPONENT_KEY_ACTION_DOWN ? 1 : 0);
    if (rc == 0) {
        g_frameNeeded.store(true);
        PumpFrameOnUi(0);
        RuneImeBridge_Sync(scale, g_originXvp.load(), g_originYvp.load());
    }
}

void OnMouseEventCB(OH_NativeXComponent* component, void* window) {
    if (component == nullptr || window == nullptr) {
        return;
    }
    OH_NativeXComponent_MouseEvent me{};
    if (OH_NativeXComponent_GetMouseEvent(component, window, &me) != OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        return;
    }
    double scale = 1.0;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        scale = ScaleLocked();
    }
    int32_t rc = rune_ohos_mouse_event(static_cast<int32_t>(me.action), static_cast<int32_t>(me.button),
                                       static_cast<float>(me.x / scale), static_cast<float>(me.y / scale));
    if (rc == 0) {
        g_frameNeeded.store(true);
        if (me.action == OH_NATIVEXCOMPONENT_MOUSE_PRESS || me.action == OH_NATIVEXCOMPONENT_MOUSE_RELEASE) {
            PumpFrameOnUi(0);
        } else {
            RequestVSyncIfNeeded();
        }
    }
}

void OnHoverEventCB(OH_NativeXComponent* component, bool isHover) {
    (void)component;
    (void)isHover;
}

void OnAxisEventCB(OH_NativeXComponent* component, ArkUI_UIInputEvent* event,
                   ArkUI_UIInputEvent_Type type) {
    (void)component;
    if (event == nullptr || type != ARKUI_UIINPUTEVENT_TYPE_AXIS) {
        return;
    }
    double scale = 1.0;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        scale = ScaleLocked();
    }
    float x = OH_ArkUI_PointerEvent_GetX(event) / static_cast<float>(scale);
    float y = OH_ArkUI_PointerEvent_GetY(event) / static_cast<float>(scale);
    double v = OH_ArkUI_AxisEvent_GetVerticalAxisValue(event);
    double h = OH_ArkUI_AxisEvent_GetHorizontalAxisValue(event);
    if (rune_ohos_axis_event(x, y, v, h) == 0) {
        g_frameNeeded.store(true);
        PumpFrameOnUi(0);
    }
}

OH_NativeXComponent_MouseEvent_Callback g_mouseEventCallback = {OnMouseEventCB, OnHoverEventCB};

OH_NativeXComponent_Callback MakeXComponentCallback() {
    OH_NativeXComponent_Callback cb{};
    cb.OnSurfaceCreated = OnSurfaceCreatedCB;
    cb.OnSurfaceChanged = OnSurfaceChangedCB;
    cb.OnSurfaceDestroyed = OnSurfaceDestroyedCB;
    cb.DispatchTouchEvent = DispatchTouchEventCB;
    return cb;
}

OH_NativeXComponent_Callback g_xcomponentCallback = MakeXComponentCallback();

bool ReadStringArg(napi_env env, napi_value value, std::string& out) {
    size_t len = 0;
    if (napi_get_value_string_utf8(env, value, nullptr, 0, &len) != napi_ok) {
        return false;
    }
    std::string buf(len + 1, '\0');
    size_t copied = 0;
    if (napi_get_value_string_utf8(env, value, buf.data(), len + 1, &copied) != napi_ok) {
        return false;
    }
    buf.resize(copied);
    out = std::move(buf);
    return true;
}

napi_value MakeUndefined(napi_env env) {
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value NapiStart(napi_env env, napi_callback_info info) {
    (void)info;
    int32_t rc;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        rc = EnsureStartedLocked();
    }
    RequestVSyncIfNeeded();
    napi_value out = nullptr;
    napi_create_int32(env, rc, &out);
    return out;
}

napi_value NapiSetDensity(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc >= 1) {
        double density = 1.0;
        if (napi_get_value_double(env, args[0], &density) == napi_ok && std::isfinite(density) && density > 0.0) {
            std::lock_guard<std::mutex> lock(g_mutex);
            double oldScale = g_scale;
            g_scale = density;
            // If surface already exists and density changed, refresh Rust logical size.
            if (g_surfaceAlive && g_window != nullptr && std::fabs(oldScale - density) > 1e-6) {
                rune_ohos_surface_changed(g_window, g_widthPx, g_heightPx, density);
            }
        }
    }
    return MakeUndefined(env);
}

napi_value NapiOnBackground(napi_env env, napi_callback_info info) {
    (void)info;
    RuneImeBridge_HideAndDetach();
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        CancelActiveFingersLocked();
        g_foreground.store(false);
        g_vsyncPending.store(false);
    }
    if (g_frameTimerInited) {
        uv_timer_stop(&g_frameTimer);
    }
    return MakeUndefined(env);
}

napi_value NapiOnForeground(napi_env env, napi_callback_info info) {
    (void)info;
    g_foreground.store(true);
    g_frameNeeded.store(true);
    // A vsync requested before backgrounding may never deliver its callback; clear so resume re-arms.
    g_vsyncPending.store(false);
    PumpFrameOnUi(0);
    return MakeUndefined(env);
}

napi_value NapiBackPressed(napi_env env, napi_callback_info info) {
    (void)info;
    int32_t handled = rune_ohos_back_pressed();
    napi_value out = nullptr;
    napi_create_int32(env, handled, &out);
    return out;
}

napi_value NapiSetSurfaceOrigin(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc >= 2) {
        double x = 0.0;
        double y = 0.0;
        napi_get_value_double(env, args[0], &x);
        napi_get_value_double(env, args[1], &y);
        g_originXvp.store(x);
        g_originYvp.store(y);
    }
    return MakeUndefined(env);
}

napi_value NapiSetKeyboardInset(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc >= 1) {
        double points = 0.0;
        napi_get_value_double(env, args[0], &points);
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            rune_ohos_set_keyboard_inset(static_cast<float>(points));
        }
        g_frameNeeded.store(true);
        if (g_wakeAsyncInited) {
            uv_async_send(&g_wakeAsync);
        }
    }
    return MakeUndefined(env);
}

napi_value NapiSetDarkMode(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    bool dark = false;
    if (argc >= 1 && napi_get_value_bool(env, args[0], &dark) == napi_ok) {
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            rune_ohos_set_dark_mode(dark ? 1 : 0);
        }
        g_frameNeeded.store(true);
        RuneHostPumpFrameNow();
    }
    return MakeUndefined(env);
}

napi_value NapiSendImeText(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    std::string text;
    if (argc >= 1 && ReadStringArg(env, args[0], text)) {
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_ime_commit_text(text.data(), text.size());
    }
    RuneHostPumpFrameNow();
    return MakeUndefined(env);
}

napi_value NapiSetImeComposing(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    std::string text;
    if (argc >= 1 && ReadStringArg(env, args[0], text)) {
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_ime_composing_text(text.data(), text.size());
    }
    RuneHostPumpFrameNow();
    return MakeUndefined(env);
}

napi_value NapiDeleteSurrounding(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc >= 2) {
        int32_t before = 0;
        int32_t after = 0;
        napi_get_value_int32(env, args[0], &before);
        napi_get_value_int32(env, args[1], &after);
        if (before < 0) {
            before = 0;
        }
        if (after < 0) {
            after = 0;
        }
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_ime_delete(before, after);
    }
    RuneHostPumpFrameNow();
    return MakeUndefined(env);
}

napi_value NapiSetAppDirs(napi_env env, napi_callback_info info) {
    size_t argc = 3;
    napi_value args[3] = {nullptr, nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    std::string configDir;
    std::string dataDir;
    std::string cacheDir;
    if (argc >= 3 && ReadStringArg(env, args[0], configDir) &&
        ReadStringArg(env, args[1], dataDir) && ReadStringArg(env, args[2], cacheDir)) {
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_set_app_dirs(configDir.data(), dataDir.data(), cacheDir.data());
    }
    return MakeUndefined(env);
}

napi_value NapiFinishIme(napi_env env, napi_callback_info info) {
    (void)info;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_ime_finish();
    }
    RuneHostPumpFrameNow();
    return MakeUndefined(env);
}

napi_value NapiCancelIme(napi_env env, napi_callback_info info) {
    (void)info;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        rune_ohos_ime_cancel();
    }
    RuneHostPumpFrameNow();
    return MakeUndefined(env);
}

// Fallback path for ArkTS `onTouch` when native DispatchTouchEvent is not wired.
// Args: (action: number, pointerId: number, xVp: number, yVp: number)
napi_value NapiDispatchTouch(napi_env env, napi_callback_info info) {
    if (g_nativeTouchActive.load()) {
        return MakeUndefined(env);
    }
    size_t argc = 4;
    napi_value args[4] = {nullptr, nullptr, nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc >= 4) {
        int32_t action = -1;
        napi_get_value_int32(env, args[0], &action);
        double pid = 0.0;
        napi_get_value_double(env, args[1], &pid);
        uint64_t pointerId = pid > 0.0 ? static_cast<uint64_t>(pid) : 0;
        double x = 0.0;
        double y = 0.0;
        napi_get_value_double(env, args[2], &x);
        napi_get_value_double(env, args[3], &y);
        if (action >= 0 && action <= 3) {
            double scale = 1.0;
            {
                std::lock_guard<std::mutex> lock(g_mutex);
                DispatchTouchFilteredLocked(action, pointerId,
                                            static_cast<float>(x), static_cast<float>(y));
                scale = g_scale > 0.0 ? g_scale : 1.0;
            }
            g_frameNeeded.store(true);
            if (action == 0 || action == 1) {
                PumpFrameOnUi(0);
            } else {
                RequestVSyncIfNeeded();
            }
            RuneImeBridge_Sync(scale, g_originXvp.load(), g_originYvp.load());
        }
    }
    return MakeUndefined(env);
}


// Modern OH_ArkUI_SurfaceHolder bridge (API 19+, recommended over legacy
// `libraryname` XComponent loading which avoids native external-event loading).
OH_ArkUI_SurfaceHolder* g_surfaceHolder = nullptr;
OH_ArkUI_SurfaceCallback* g_surfaceCb = nullptr;
ArkUI_NodeHandle g_xcNode = nullptr;
ArkUI_NodeContentHandle g_nodeContent = nullptr;
ArkUI_NativeNodeAPI_1* g_nodeApi = nullptr;

bool ReadNativeWindowSizePxLocked(OHNativeWindow* win, int32_t* w, int32_t* h) {
    if (win == nullptr) {
        return false;
    }
    int32_t nw = 0;
    int32_t nh = 0;
    if (OH_NativeWindow_NativeWindowHandleOpt(win, GET_BUFFER_GEOMETRY, &nh, &nw) == 0 &&
        nw > 0 && nh > 0) {
        *w = nw;
        *h = nh;
        return true;
    }
    return false;
}

void OnHolderCreatedCB(OH_ArkUI_SurfaceHolder* holder) {
    if (holder == nullptr) {
        return;
    }
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        EnsureStartedLocked();
        void* window = static_cast<void*>(OH_ArkUI_XComponent_GetNativeWindow(holder));
        int32_t w = 0;
        int32_t h = 0;
        if (!ReadNativeWindowSizePxLocked(static_cast<OHNativeWindow*>(window), &w, &h)) {
            OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag,
                         "Holder SurfaceCreated: geometry not ready, deferring to SurfaceChanged");
            return;
        }
        g_window = window;
        g_widthPx = w;
        g_heightPx = h;
        double scale = ScaleLocked();
        g_surfaceAlive = (window != nullptr);
        if (g_surfaceAlive) {
            int32_t rc = rune_ohos_surface_created(window, w, h, scale);
            OH_LOG_Print(LOG_APP, LOG_WARN, kLogDomain, kLogTag,
                         "Holder SurfaceCreated: %{public}dx%{public}d scale=%{public}.3f rc=%{public}d",
                         w, h, scale, rc);
        }
    }
    g_frameNeeded.store(true);
    RequestVSyncIfNeeded();
}

void OnHolderChangedCB(OH_ArkUI_SurfaceHolder* holder, uint64_t widthVp, uint64_t heightVp) {
    if (holder == nullptr) {
        return;
    }
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        EnsureStartedLocked();
        void* target = static_cast<void*>(OH_ArkUI_XComponent_GetNativeWindow(holder));
        if (target == nullptr) {
            target = g_window;
        }
        double scale = ScaleLocked();
        int32_t w = static_cast<int32_t>(static_cast<double>(widthVp) * scale);
        int32_t h = static_cast<int32_t>(static_cast<double>(heightVp) * scale);
        int32_t bufW = 0;
        int32_t bufH = 0;
        if (ReadNativeWindowSizePxLocked(static_cast<OHNativeWindow*>(target), &bufW, &bufH)) {
            w = bufW;
            h = bufH;
        }
        g_component = nullptr;
        g_window = target;
        g_widthPx = w;
        g_heightPx = h;
        if (!g_surfaceAlive) {
            g_surfaceAlive = (target != nullptr);
            if (g_surfaceAlive) {
                rune_ohos_surface_created(target, w, h, scale);
            }
        } else {
            rune_ohos_surface_changed(target, w, h, scale);
        }
        OH_LOG_Print(LOG_APP, LOG_WARN, kLogDomain, kLogTag,
                     "Holder SurfaceChanged: %{public}dx%{public}d vp=%{public}dx%{public}d scale=%{public}.3f",
                     w, h, static_cast<int32_t>(widthVp), static_cast<int32_t>(heightVp), scale);
    }
    g_frameNeeded.store(true);
    RequestVSyncIfNeeded();
}

void OnHolderDestroyedCB(OH_ArkUI_SurfaceHolder* holder) {
    (void)holder;
    RuneImeBridge_HideAndDetach();
    std::lock_guard<std::mutex> lock(g_mutex);
    CancelActiveFingersLocked();
    if (g_surfaceAlive && g_window != nullptr) {
        rune_ohos_surface_destroyed(g_window);
    }
    g_surfaceAlive = false;
    g_window = nullptr;
    g_widthPx = 0;
    g_heightPx = 0;
    OH_LOG_Print(LOG_APP, LOG_WARN, kLogDomain, kLogTag, "Holder SurfaceDestroyed");
}

void DisposeHolderUnlocked() {
    OH_ArkUI_SurfaceHolder* holder = g_surfaceHolder;
    OH_ArkUI_SurfaceCallback* cb = g_surfaceCb;
    g_surfaceHolder = nullptr;
    g_surfaceCb = nullptr;
    // Callback detach/dispose must run without holding g_mutex to avoid re-entrant locks.
    if (holder != nullptr && cb != nullptr) {
        OH_ArkUI_SurfaceHolder_RemoveSurfaceCallback(holder, cb);
    }
    if (holder != nullptr) {
        OH_ArkUI_SurfaceHolder_Dispose(holder);
    }
    if (cb != nullptr) {
        OH_ArkUI_SurfaceCallback_Dispose(cb);
    }
}

napi_value NapiUnbindSurface(napi_env env, napi_callback_info info);

napi_value NapiBindSurface(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc < 1 || args[0] == nullptr) {
        return MakeUndefined(env);
    }
    ArkUI_NodeContentHandle content = nullptr;
    int32_t rcContent = OH_ArkUI_GetNodeContentFromNapiValue(env, args[0], &content);
    if (rcContent != 0 || content == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag,
                     "GetNodeContentFromNapiValue failed: %{public}d", rcContent);
        return MakeUndefined(env);
    }

    // Clean up any previous binding without holding g_mutex.
    NapiUnbindSurface(env, nullptr);

    ArkUI_NativeNodeAPI_1* nodeApi = nullptr;
    OH_ArkUI_GetModuleInterface(ARKUI_NATIVE_NODE, ArkUI_NativeNodeAPI_1, nodeApi);
    if (nodeApi == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "Query ArkUI_NativeNodeAPI_1 failed");
        return MakeUndefined(env);
    }
    // Native-created XComponent node (required by OH_ArkUI_SurfaceHolder_Create);
    // ContentSlot stretches it to the slot bounds by default.
    ArkUI_NodeHandle xc = nodeApi->createNode(ARKUI_NODE_XCOMPONENT);
    if (xc == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "createNode(XCOMPONENT) failed");
        return MakeUndefined(env);
    }

    OH_ArkUI_SurfaceHolder* holder = OH_ArkUI_SurfaceHolder_Create(xc);
    OH_ArkUI_SurfaceCallback* cb = OH_ArkUI_SurfaceCallback_Create();
    if (holder == nullptr || cb == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "SurfaceHolder create failed");
        if (holder != nullptr) { OH_ArkUI_SurfaceHolder_Dispose(holder); }
        if (cb != nullptr) { OH_ArkUI_SurfaceCallback_Dispose(cb); }
        nodeApi->disposeNode(xc);
        return MakeUndefined(env);
    }
    OH_ArkUI_SurfaceCallback_SetSurfaceCreatedEvent(cb, OnHolderCreatedCB);
    OH_ArkUI_SurfaceCallback_SetSurfaceChangedEvent(cb, OnHolderChangedCB);
    OH_ArkUI_SurfaceCallback_SetSurfaceDestroyedEvent(cb, OnHolderDestroyedCB);
    g_surfaceHolder = holder;
    g_surfaceCb = cb;
    g_xcNode = xc;
    g_nodeContent = content;
    g_nodeApi = nodeApi;
    OH_ArkUI_SurfaceHolder_AddSurfaceCallback(holder, cb);
    int32_t rcAdd = OH_ArkUI_NodeContent_AddNode(content, xc);
    if (rcAdd != 0) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag,
                     "NodeContent_AddNode failed: %{public}d", rcAdd);
    }
    return MakeUndefined(env);
}

napi_value NapiUnbindSurface(napi_env env, napi_callback_info info) {
    (void)env;
    (void)info;
    RuneImeBridge_HideAndDetach();
    ArkUI_NodeHandle xc = g_xcNode;
    ArkUI_NodeContentHandle content = g_nodeContent;
    ArkUI_NativeNodeAPI_1* nodeApi = g_nodeApi;
    g_xcNode = nullptr;
    g_nodeContent = nullptr;
    g_nodeApi = nullptr;
    DisposeHolderUnlocked();
    if (nodeApi != nullptr && xc != nullptr) {
        if (content != nullptr) {
            OH_ArkUI_NodeContent_RemoveNode(content, xc);
        }
        nodeApi->disposeNode(xc);
    }
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        CancelActiveFingersLocked();
        if (g_surfaceAlive && g_window != nullptr) {
            rune_ohos_surface_destroyed(g_window);
        }
        g_surfaceAlive = false;
        g_window = nullptr;
        g_widthPx = 0;
        g_heightPx = 0;
    }
    return MakeUndefined(env);
}

napi_value NapiSetSystemBarColorCallback(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    if (g_chromeCbRef != nullptr) {
        napi_delete_reference(env, g_chromeCbRef);
        g_chromeCbRef = nullptr;
    }
    g_chromeEnv = env;
    if (argc >= 1 && argv[0] != nullptr) {
        napi_valuetype t = napi_undefined;
        napi_typeof(env, argv[0], &t);
        if (t == napi_function) {
            napi_create_reference(env, argv[0], 1, &g_chromeCbRef);
            g_chromeStyleValid = false;
            NotifyAppChromeIfChanged(true);
        }
    }
    return MakeUndefined(env);
}

void BindNativeXComponent(napi_env env, napi_value exports) {
    // `Init` runs twice: once for `import ... from 'libentry.so'` (plain JS exports,
    // no __NATIVE_XCOMPONENT_OBJ__) and once for the XComponent bridge context.
    bool hasXComponentObj = false;
    if (napi_has_named_property(env, exports, OH_NATIVE_XCOMPONENT_OBJ, &hasXComponentObj) != napi_ok ||
        !hasXComponentObj) {
        OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag,
                     "Module Init for JS exports only (no XComponent context)");
        return;
    }
    OH_NativeXComponent* component = nullptr;
    napi_value exportInstance = nullptr;
    if (napi_get_named_property(env, exports, OH_NATIVE_XCOMPONENT_OBJ, &exportInstance) != napi_ok ||
        exportInstance == nullptr ||
        napi_unwrap(env, exportInstance, reinterpret_cast<void**>(&component)) != napi_ok ||
        component == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag,
                     "Failed to unwrap OH_NativeXComponent from XComponent exports");
        return;
    }
    if (component == nullptr) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag,
                     "Failed to unwrap OH_NativeXComponent from exports");
        return;
    }
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        g_component = component;
    }
    int32_t rc = OH_NativeXComponent_RegisterCallback(component, &g_xcomponentCallback);
    if (rc != OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag,
                     "OH_NativeXComponent_RegisterCallback failed: %{public}d", rc);
        return;
    }
    int32_t keyRc = OH_NativeXComponent_RegisterKeyEventCallback(component, OnKeyEventCB);
    int32_t mouseRc = OH_NativeXComponent_RegisterMouseEventCallback(component, &g_mouseEventCallback);
    int32_t axisRc = OH_NativeXComponent_RegisterUIInputEventCallback(
        component, OnAxisEventCB, ARKUI_UIINPUTEVENT_TYPE_AXIS);
    OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag,
                 "Registered XComponent callbacks (key=%{public}d mouse=%{public}d axis=%{public}d)",
                 keyRc, mouseRc, axisRc);
}

napi_property_descriptor Prop(const char* name, napi_callback method) {
    napi_property_descriptor d{};
    d.utf8name = name;
    d.method = method;
    d.attributes = napi_default;
    return d;
}

EXTERN_C_START
static napi_value Init(napi_env env, napi_value exports) {
    OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag, "Init entry module");
    napi_property_descriptor desc[] = {
        Prop("start", NapiStart),
        Prop("setDensity", NapiSetDensity),
        Prop("onBackground", NapiOnBackground),
        Prop("onForeground", NapiOnForeground),
        Prop("backPressed", NapiBackPressed),
        Prop("sendImeText", NapiSendImeText),
        Prop("setImeComposing", NapiSetImeComposing),
        Prop("deleteSurrounding", NapiDeleteSurrounding),
        Prop("setAppDirs", NapiSetAppDirs),
        Prop("finishIme", NapiFinishIme),
        Prop("cancelIme", NapiCancelIme),
        Prop("dispatchTouch", NapiDispatchTouch),
        Prop("setSurfaceOrigin", NapiSetSurfaceOrigin),
        Prop("setKeyboardInset", NapiSetKeyboardInset),
        Prop("setDarkMode", NapiSetDarkMode),
        Prop("setSystemBarColorCallback", NapiSetSystemBarColorCallback),
        Prop("bindSurface", NapiBindSurface),
        Prop("unbindSurface", NapiUnbindSurface),
        Prop("setHostServices", OhosHostBridge_NapiSetHostServices),
        Prop("completeFileDialog", OhosHostBridge_NapiCompleteFileDialog),
        Prop("completeDevice", OhosHostBridge_NapiCompleteDevice),
        Prop("deliverOpenUrl", OhosHostBridge_NapiDeliverOpenUrl),
        Prop("notifyClipboardChanged", OhosHostBridge_NapiNotifyClipboardChanged),
        Prop("completeNotificationPermission", OhosHostBridge_NapiCompleteNotificationPermission),
        Prop("deliverNotificationClick", OhosHostBridge_NapiDeliverNotificationClick),
        Prop("completeMicrophonePermission", OhosHostBridge_NapiCompleteMicrophonePermission),
        Prop("completeOhosRuntimePermission", OhosHostBridge_NapiCompleteOhosRuntimePermission),
    };
    napi_define_properties(env, exports, sizeof(desc) / sizeof(desc[0]), desc);

    if (g_vsync == nullptr) {
        g_vsync = OH_NativeVSync_Create(kVsyncName, static_cast<unsigned int>(std::strlen(kVsyncName)));
        if (g_vsync == nullptr) {
            OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "OH_NativeVSync_Create failed");
        }
    }

    uv_loop_t* loop = nullptr;
    if (napi_get_uv_event_loop(env, &loop) == napi_ok && loop != nullptr) {
        if (!g_frameAsyncInited) {
            if (uv_async_init(loop, &g_frameAsync, OnMainFrameAsync) == 0) {
                g_frameAsyncInited = true;
            }
        }
        if (!g_wakeAsyncInited) {
            if (uv_async_init(loop, &g_wakeAsync, OnWakeAsync) == 0) {
                g_wakeAsyncInited = true;
            }
        }
        if (!g_frameTimerInited) {
            if (uv_timer_init(loop, &g_frameTimer) == 0) {
                g_frameTimerInited = true;
            }
        }
        RuneImeBridge_InitUv(loop);
        OhosHostBridge_InitUv(env, loop);
    }
    rune_ohos_set_wake_callback(reinterpret_cast<uintptr_t>(&OnRustWakeCallback));

    BindNativeXComponent(env, exports);
    return exports;
}
EXTERN_C_END

} // namespace

void RuneHostPumpFrameNow() {
    g_frameNeeded.store(true);
    PumpFrameOnUi(0);
}

extern "C" void rune_ohos_bridge_wake_runtime_now() {
    RuneHostPumpFrameNow();
}

// Constant-initialized into .data so it is fully populated before any
// __attribute__((constructor)) runs (a function-return initializer would be
// dynamically initialized and could still be all-zero when registration runs).
static napi_module g_runeModule = {
    .nm_version = 1,
    .nm_flags = 0,
    .nm_filename = nullptr,
    .nm_register_func = Init,
    .nm_modname = "entry",
    .nm_priv = nullptr,
    .reserved = {nullptr},
};

extern "C" __attribute__((constructor)) void RegisterRuneEntryModule(void) {
    napi_module_register(&g_runeModule);
}
