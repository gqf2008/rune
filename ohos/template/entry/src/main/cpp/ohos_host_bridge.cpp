#include "ohos_host_bridge.h"

#include <hilog/log.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <cstdint>
#include <cstring>
#include <deque>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace {

constexpr unsigned int kLogDomain = 0xFF00;
constexpr const char* kLogTag = "RuneHostBridge";
constexpr auto kWorkerTimeout = std::chrono::milliseconds(2500);

// Function-table layout mirrors `rune_transfer::clipboard::ohos::OhosClipboardCbs`.
struct RuneClipboardCbs {
    int32_t (*write_text)(const uint8_t*, size_t, const uint8_t*, size_t, int32_t);
    intptr_t (*read_text)(uint8_t*, size_t);
    int32_t (*clear)();
    uint64_t (*revision)();
    int32_t (*available)();
};

// Function-table layout mirrors `rune_notify::ohos::OhosNotifyCbs`.
struct RuneNotifyCbs {
    int32_t (*enabled)();
    int32_t (*post_json)(const uint8_t*, size_t);
    int32_t (*cancel_ids)(const uint8_t*, size_t);
    int32_t (*cancel_group)(const uint8_t*, size_t);
    intptr_t (*list_json)(uint8_t*, size_t);
    int32_t (*request_enable)();
};

} // namespace

extern "C" {
void rune_ohos_set_open_url_callback(uintptr_t cb);
void rune_ohos_set_file_dialog_callback(uintptr_t cb);
int32_t rune_ohos_open_url_incoming(const uint8_t* utf8, size_t len);
int32_t rune_ohos_file_dialog_complete(uint64_t id, const uint8_t* utf8, size_t len);
__attribute__((weak)) void rune_ohos_set_device_request_callback(uintptr_t cb);
__attribute__((weak)) int32_t rune_ohos_device_complete(uint64_t id, const uint8_t* utf8, size_t len);
__attribute__((weak)) int32_t rune_ohos_clipboard_register_hooks(const RuneClipboardCbs* cbs);
__attribute__((weak)) int32_t rune_notify_ohos_register_hooks(const RuneNotifyCbs* cbs);
__attribute__((weak)) void rune_notify_ohos_permission_result(int32_t enabled);
__attribute__((weak)) void rune_notify_ohos_click_json(const uint8_t* utf8, size_t len);
__attribute__((weak)) void rune_ohos_mic_set_permission_callback(uintptr_t cb);
__attribute__((weak)) void rune_ohos_mic_permission_result(int32_t granted);
__attribute__((weak)) void rune_ohos_permission_set_bridge(uintptr_t req_cb, uintptr_t check_cb, uintptr_t wake_cb);
__attribute__((weak)) void rune_ohos_permission_result(int32_t kind, int64_t request_id, int32_t granted);
void rune_ohos_bridge_wake_runtime_now();
}

namespace {

std::atomic<bool> g_servicesReady{false};
std::thread::id g_mainThreadId;
napi_env g_servicesEnv = nullptr;
napi_ref g_servicesRef = nullptr;

uv_async_t g_urlAsync;
bool g_urlAsyncInited = false;
std::mutex g_urlQueueMu;
std::deque<std::string> g_urlQueue;

uv_async_t g_clipAsync;
bool g_clipAsyncInited = false;
std::atomic<uint64_t> g_clipRevision{1};
std::mutex g_clipQueueMu;
std::deque<std::shared_ptr<struct ClipTask>> g_clipQueue;

struct ClipTask {
    int kind = 0; // 0 write, 1 read, 2 clear
    std::string text;
    std::string html;
    bool secret = false;
    std::string result;
    int32_t rc = -1;
    bool done = false;
    std::mutex mu;
    std::condition_variable cv;
};

void ClearPendingException(napi_env env) {
    if (!env) return;
    bool pending = false;
    if (napi_is_exception_pending(env, &pending) == napi_ok && pending) {
        napi_value ignored = nullptr;
        napi_get_and_clear_last_exception(env, &ignored);
    }
}

std::string ReadJsString(napi_env env, napi_value val) {
    size_t len = 0;
    if (napi_get_value_string_utf8(env, val, nullptr, 0, &len) != napi_ok) {
        return "";
    }
    std::string out(len, '\0');
    size_t copied = 0;
    if (len > 0 && napi_get_value_string_utf8(env, val, out.data(), len + 1, &copied) != napi_ok) {
        return "";
    }
    out.resize(copied);
    return out;
}

bool GetServicesMethod(const char* name, napi_value* objOut, napi_value* fnOut) {
    if (!g_servicesEnv || !g_servicesRef) return false;
    napi_value obj = nullptr;
    if (napi_get_reference_value(g_servicesEnv, g_servicesRef, &obj) != napi_ok || !obj) {
        return false;
    }
    napi_value fn = nullptr;
    if (napi_get_named_property(g_servicesEnv, obj, name, &fn) != napi_ok || !fn) {
        return false;
    }
    napi_valuetype type = napi_undefined;
    if (napi_typeof(g_servicesEnv, fn, &type) != napi_ok || type != napi_function) {
        return false;
    }
    *objOut = obj;
    *fnOut = fn;
    return true;
}

bool InvokeBoolService(const char* method, const std::vector<napi_value>& args) {
    if (std::this_thread::get_id() != g_mainThreadId) return false;
    napi_value obj = nullptr, fn = nullptr, res = nullptr;
    if (!GetServicesMethod(method, &obj, &fn)) return false;
    if (napi_call_function(g_servicesEnv, obj, fn, args.size(),
                           args.empty() ? nullptr : args.data(), &res) != napi_ok) {
        ClearPendingException(g_servicesEnv);
        return false;
    }
    ClearPendingException(g_servicesEnv);
    if (!res) return true;
    napi_valuetype vt = napi_undefined;
    napi_typeof(g_servicesEnv, res, &vt);
    if (vt != napi_boolean) return true; // methods without explicit boolean still dispatched
    bool ok = false;
    return napi_get_value_bool(g_servicesEnv, res, &ok) == napi_ok && ok;
}

bool InvokeIntService(const char* method, const std::vector<napi_value>& args, int32_t* out) {
    if (std::this_thread::get_id() != g_mainThreadId || out == nullptr) return false;
    napi_value obj = nullptr, fn = nullptr, res = nullptr;
    if (!GetServicesMethod(method, &obj, &fn)) return false;
    if (napi_call_function(g_servicesEnv, obj, fn, args.size(),
                           args.empty() ? nullptr : args.data(), &res) != napi_ok || !res) {
        ClearPendingException(g_servicesEnv);
        return false;
    }
    ClearPendingException(g_servicesEnv);
    napi_valuetype vt = napi_undefined;
    napi_typeof(g_servicesEnv, res, &vt);
    if (vt != napi_number) return false;
    return napi_get_value_int32(g_servicesEnv, res, out) == napi_ok;
}

bool InvokeStringService(const char* method, std::string& out) {
    if (std::this_thread::get_id() != g_mainThreadId) return false;
    napi_value obj = nullptr, fn = nullptr, res = nullptr;
    if (!GetServicesMethod(method, &obj, &fn)) return false;
    if (napi_call_function(g_servicesEnv, obj, fn, 0, nullptr, &res) != napi_ok || !res) {
        ClearPendingException(g_servicesEnv);
        return false;
    }
    ClearPendingException(g_servicesEnv);
    out = ReadJsString(g_servicesEnv, res);
    return true;
}

bool InvokeOpenUrlJs(const std::string& url) {
    napi_value s = nullptr;
    if (napi_create_string_utf8(g_servicesEnv, url.data(), url.size(), &s) != napi_ok || !s) {
        return false;
    }
    return InvokeBoolService("openUrl", {s});
}

bool InvokePresentDialogJs(const std::string& json) {
    napi_value s = nullptr;
    if (napi_create_string_utf8(g_servicesEnv, json.data(), json.size(), &s) != napi_ok || !s) {
        return false;
    }
    return InvokeBoolService("presentFileDialog", {s});
}

bool InvokeDeviceRequestJs(const std::string& json) {
    napi_value s = nullptr;
    if (napi_create_string_utf8(g_servicesEnv, json.data(), json.size(), &s) != napi_ok || !s) {
        return false;
    }
    return InvokeBoolService("deviceRequest", {s});
}

void RunClipTaskOnUi(const std::shared_ptr<ClipTask>& t) {
    if (t->kind == 0) {
        napi_value txt = nullptr, html = nullptr, secret = nullptr;
        napi_create_string_utf8(g_servicesEnv, t->text.data(), t->text.size(), &txt);
        napi_create_string_utf8(g_servicesEnv, t->html.data(), t->html.size(), &html);
        napi_get_boolean(g_servicesEnv, t->secret, &secret);
        bool ok = InvokeBoolService("clipboardWrite", {txt, html, secret});
        t->rc = ok ? 0 : -1;
        if (ok) g_clipRevision.fetch_add(1, std::memory_order_relaxed);
    } else if (t->kind == 1) {
        std::string text;
        if (InvokeStringService("clipboardRead", text)) {
            t->result = std::move(text);
            t->rc = 0;
        } else {
            t->rc = -1;
        }
    } else {
        bool ok = InvokeBoolService("clipboardClear", {});
        t->rc = ok ? 0 : -1;
        if (ok) g_clipRevision.fetch_add(1, std::memory_order_relaxed);
    }
}

void OnClipAsync(uv_async_t* handle) {
    (void)handle;
    std::deque<std::shared_ptr<ClipTask>> batch;
    {
        std::lock_guard<std::mutex> lock(g_clipQueueMu);
        batch.swap(g_clipQueue);
    }
    for (auto& t : batch) {
        RunClipTaskOnUi(t);
        {
            std::lock_guard<std::mutex> lk(t->mu);
            t->done = true;
        }
        t->cv.notify_all();
    }
}

void OnUrlAsync(uv_async_t* handle) {
    (void)handle;
    std::deque<std::string> batch;
    {
        std::lock_guard<std::mutex> lock(g_urlQueueMu);
        batch.swap(g_urlQueue);
    }
    for (const auto& url : batch) {
        InvokeOpenUrlJs(url);
    }
}

extern "C" {

int32_t ClipWriteCb(const uint8_t* text, size_t tlen, const uint8_t* html, size_t hlen, int32_t secret) {
    if (text == nullptr || !g_clipAsyncInited || !g_servicesReady.load(std::memory_order_acquire)) {
        return -2;
    }
    auto t = std::make_shared<ClipTask>();
    t->kind = 0;
    t->text.assign(reinterpret_cast<const char*>(text), tlen);
    if (html != nullptr && hlen > 0) {
        t->html.assign(reinterpret_cast<const char*>(html), hlen);
    }
    t->secret = secret != 0;
    {
        std::lock_guard<std::mutex> lock(g_clipQueueMu);
        g_clipQueue.push_back(t);
    }
    uv_async_send(&g_clipAsync);
    std::unique_lock<std::mutex> lk(t->mu);
    if (!t->cv.wait_for(lk, kWorkerTimeout, [&] { return t->done; })) {
        return -1; // UI timed out; shared_ptr keeps task alive until UI finishes
    }
    return t->rc;
}

intptr_t ClipReadCb(uint8_t* out, size_t cap) {
    if (out == nullptr || cap == 0 || !g_clipAsyncInited || !g_servicesReady.load(std::memory_order_acquire)) {
        return -1;
    }
    auto t = std::make_shared<ClipTask>();
    t->kind = 1;
    {
        std::lock_guard<std::mutex> lock(g_clipQueueMu);
        g_clipQueue.push_back(t);
    }
    uv_async_send(&g_clipAsync);
    {
        std::unique_lock<std::mutex> lk(t->mu);
        if (!t->cv.wait_for(lk, kWorkerTimeout, [&] { return t->done; })) {
            return -1;
        }
    }
    if (t->rc != 0) return -1;
    size_t n = std::min(t->result.size(), cap);
    if (n < t->result.size() && n > 0) {
        size_t start = n - 1;
        while (start > 0 && (static_cast<uint8_t>(t->result[start]) & 0xC0) == 0x80) {
            --start;
        }
        uint8_t lead = static_cast<uint8_t>(t->result[start]);
        size_t need = (lead & 0x80) == 0 ? 1
            : ((lead & 0xE0) == 0xC0 ? 2 : ((lead & 0xF0) == 0xE0 ? 3 : ((lead & 0xF8) == 0xF0 ? 4 : 1)));
        if (start + need > n) n = start;
    }
    if (n > 0) {
        std::memcpy(out, t->result.data(), n);
    }
    return static_cast<intptr_t>(n);
}

int32_t ClipClearCb() {
    if (!g_clipAsyncInited || !g_servicesReady.load(std::memory_order_acquire)) return -2;
    auto t = std::make_shared<ClipTask>();
    t->kind = 2;
    {
        std::lock_guard<std::mutex> lock(g_clipQueueMu);
        g_clipQueue.push_back(t);
    }
    uv_async_send(&g_clipAsync);
    std::unique_lock<std::mutex> lk(t->mu);
    if (!t->cv.wait_for(lk, kWorkerTimeout, [&] { return t->done; })) {
        return -1;
    }
    return t->rc;
}

uint64_t ClipRevisionCb() {
    return g_clipRevision.load(std::memory_order_relaxed);
}

int32_t ClipAvailableCb() {
    return g_servicesReady.load(std::memory_order_acquire) ? 1 : 0;
}

int32_t OpenUrlCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr || len == 0) return -1;
    std::string url(reinterpret_cast<const char*>(data), len);
    if (!g_servicesReady.load(std::memory_order_acquire)) return -2;
    if (std::this_thread::get_id() == g_mainThreadId) {
        return InvokeOpenUrlJs(url) ? 0 : -1;
    }
    {
        std::lock_guard<std::mutex> lock(g_urlQueueMu);
        g_urlQueue.push_back(std::move(url));
    }
    if (!g_urlAsyncInited) return -3;
    uv_async_send(&g_urlAsync);
    return 0;
}

int32_t PresentDialogCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr || len == 0) return -1;
    if (std::this_thread::get_id() != g_mainThreadId || !g_servicesReady.load(std::memory_order_acquire)) {
        return -2;
    }
    std::string json(reinterpret_cast<const char*>(data), len);
    return InvokePresentDialogJs(json) ? 0 : -3;
}

int32_t DeviceRequestCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr) return -1;
    if (std::this_thread::get_id() != g_mainThreadId || !g_servicesReady.load(std::memory_order_acquire)) {
        return -2;
    }
    std::string json(reinterpret_cast<const char*>(data), len);
    return InvokeDeviceRequestJs(json) ? 0 : -3;
}

} // extern "C"


// --- Local notifications bridge (rune-notify <-> ArkTS HostServices) ---

struct NotifyTask {
    int kind = 0; // 0 post, 1 cancel ids, 2 cancel group, 3 list, 4 request enable, 5 enabled
    std::string payload;
    std::string result;
    int32_t rc = -1;
    bool done = false;
    std::mutex mu;
    std::condition_variable cv;
};

uv_async_t g_notifyAsync;
bool g_notifyAsyncInited = false;
std::mutex g_notifyQueueMu;
std::deque<std::shared_ptr<NotifyTask>> g_notifyQueue;

void RunNotifyTaskOnUi(const std::shared_ptr<NotifyTask>& t) {
    if (t->kind == 0 || t->kind == 1 || t->kind == 2) {
        napi_value s = nullptr;
        if (napi_create_string_utf8(g_servicesEnv, t->payload.data(), t->payload.size(), &s) != napi_ok || !s) {
            t->rc = -1;
            return;
        }
        const char* method = t->kind == 0 ? "postNotification"
            : (t->kind == 1 ? "cancelNotifications" : "cancelNotificationGroup");
        t->rc = InvokeBoolService(method, {s}) ? 1 : 0;
    } else if (t->kind == 3) {
        if (InvokeStringService("listDeliveredNotifications", t->result)) {
            t->rc = static_cast<int32_t>(t->result.size());
        } else {
            t->rc = -1;
        }
    } else if (t->kind == 4) {
        t->rc = InvokeBoolService("requestNotificationEnable", {}) ? 1 : 0;
    } else if (t->kind == 5) {
        t->rc = InvokeBoolService("notificationEnabled", {}) ? 1 : 0;
    } else if (t->kind == 6) {
        // Microphone permission prompt (non-blocking; result arrives via callback).
        t->rc = InvokeBoolService("requestMicrophonePermission", {}) ? 1 : 0;
    } else if (t->kind == 7) {
        // General permission prompt: payload is "<kind>:<requestId>"; result arrives via NAPI callback.
        const char* s = t->payload.c_str();
        char* end = nullptr;
        long kind = std::strtol(s, &end, 10);
        if (end == s || *end != ':') {
            t->rc = 0;
            return;
        }
        const char* rbegin = end + 1;
        char* rend = nullptr;
        long long reqId = std::strtoll(rbegin, &rend, 10);
        if (rend == rbegin) {
            t->rc = 0;
            return;
        }
        napi_value kArg = nullptr, idArg = nullptr;
        if (napi_create_int32(g_servicesEnv, static_cast<int32_t>(kind), &kArg) != napi_ok ||
            napi_create_double(g_servicesEnv, static_cast<double>(reqId), &idArg) != napi_ok) {
            t->rc = 0;
            return;
        }
        t->rc = InvokeBoolService("requestRuntimePermission", {kArg, idArg}) ? 1 : 0;
    } else {
        // kind == 8: synchronous tri-state permission query (1 granted, 2 denied, 0 unknown).
        int32_t kind = static_cast<int32_t>(std::strtol(t->payload.c_str(), nullptr, 10));
        napi_value kArg = nullptr;
        if (napi_create_int32(g_servicesEnv, kind, &kArg) != napi_ok) {
            t->rc = 0;
            return;
        }
        int32_t v = 0;
        t->rc = InvokeIntService("checkRuntimePermission", {kArg}, &v) ? v : 0;
    }
}

void OnNotifyAsync(uv_async_t* handle) {
    (void)handle;
    std::deque<std::shared_ptr<NotifyTask>> batch;
    {
        std::lock_guard<std::mutex> lock(g_notifyQueueMu);
        batch.swap(g_notifyQueue);
    }
    for (auto& t : batch) {
        RunNotifyTaskOnUi(t);
        {
            std::lock_guard<std::mutex> lk(t->mu);
            t->done = true;
        }
        t->cv.notify_all();
    }
}

int32_t SubmitNotifyTask(int kind, const std::string& payload, std::string* out) {
    if (!g_notifyAsyncInited || !g_servicesReady.load(std::memory_order_acquire)) {
        return -2;
    }
    auto t = std::make_shared<NotifyTask>();
    t->kind = kind;
    t->payload = payload;
    {
        std::lock_guard<std::mutex> lock(g_notifyQueueMu);
        g_notifyQueue.push_back(t);
    }
    if (std::this_thread::get_id() == g_mainThreadId) {
        // Never block the ArkUI thread on its own event loop: run inline (no queue ordering hazard
        // since all earlier queued tasks on this queue are touch-independent service calls).
        RunNotifyTaskOnUi(t);
        if (out != nullptr) *out = t->result;
        return t->rc;
    }
    uv_async_send(&g_notifyAsync);
    std::unique_lock<std::mutex> lk(t->mu);
    if (!t->cv.wait_for(lk, kWorkerTimeout, [&] { return t->done; })) {
        return -3;
    }
    if (out != nullptr) *out = t->result;
    return t->rc;
}

int32_t NotifyEnabledCCallback() {
    return SubmitNotifyTask(5, "", nullptr) == 1 ? 1 : 0;
}
int32_t NotifyPostCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr) return 0;
    return SubmitNotifyTask(0, std::string(reinterpret_cast<const char*>(data), len), nullptr);
}
int32_t NotifyCancelIdsCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr) return 0;
    return SubmitNotifyTask(1, std::string(reinterpret_cast<const char*>(data), len), nullptr);
}
int32_t NotifyCancelGroupCCallback(const uint8_t* data, size_t len) {
    if (data == nullptr) return 0;
    return SubmitNotifyTask(2, std::string(reinterpret_cast<const char*>(data), len), nullptr);
}
intptr_t NotifyListJsonCCallback(uint8_t* out, size_t cap) {
    std::string json;
    if (SubmitNotifyTask(3, "", &json) < 0 || json.size() > cap) return -1;
    if (out != nullptr && !json.empty()) std::memcpy(out, json.data(), json.size());
    return static_cast<intptr_t>(json.size());
}
int32_t NotifyRequestEnableCCallback() {
    return SubmitNotifyTask(4, "", nullptr) == 1 ? 1 : 0;
}

int32_t MicRequestPermissionCCallback() {
    return SubmitNotifyTask(6, "", nullptr) == 1 ? 1 : 0;
}

extern "C" {
int32_t PermissionRequestCCallback(int32_t kind, int64_t request_id) {
    std::string payload = std::to_string(kind) + ":" + std::to_string(request_id);
    return SubmitNotifyTask(7, payload, nullptr) == 1 ? 1 : 0;
}
int32_t PermissionCheckCCallback(int32_t kind) {
    int32_t rc = SubmitNotifyTask(8, std::to_string(kind), nullptr);
    return (rc == 1 || rc == 2) ? rc : 0;
}
void PermissionWakeCCallback() {
    rune_ohos_bridge_wake_runtime_now();
}
}

void RegisterPermissionBridgeCbs() {
    if (rune_ohos_permission_set_bridge != nullptr) {
        rune_ohos_permission_set_bridge(
            reinterpret_cast<uintptr_t>(&PermissionRequestCCallback),
            reinterpret_cast<uintptr_t>(&PermissionCheckCCallback),
            reinterpret_cast<uintptr_t>(&PermissionWakeCCallback));
    }
}

const RuneNotifyCbs kNotifyCbs = {
    NotifyEnabledCCallback,
    NotifyPostCCallback,
    NotifyCancelIdsCCallback,
    NotifyCancelGroupCCallback,
    NotifyListJsonCCallback,
    NotifyRequestEnableCCallback,
};

const RuneClipboardCbs kClipCbs = {
    ClipWriteCb,
    ClipReadCb,
    ClipClearCb,
    ClipRevisionCb,
    ClipAvailableCb,
};

} // namespace

void OhosHostBridge_InitUv(napi_env env, uv_loop_t* loop) {
    g_mainThreadId = std::this_thread::get_id();
    if (loop == nullptr) return;
    if (!g_clipAsyncInited) {
        if (uv_async_init(loop, &g_clipAsync, OnClipAsync) == 0) {
            g_clipAsyncInited = true;
        }
    }
    if (!g_urlAsyncInited) {
        if (uv_async_init(loop, &g_urlAsync, OnUrlAsync) == 0) {
            g_urlAsyncInited = true;
        }
    }
    if (!g_notifyAsyncInited) {
        if (uv_async_init(loop, &g_notifyAsync, OnNotifyAsync) == 0) {
            g_notifyAsyncInited = true;
        }
    }
    rune_ohos_set_open_url_callback(reinterpret_cast<uintptr_t>(&OpenUrlCCallback));
    rune_ohos_set_file_dialog_callback(reinterpret_cast<uintptr_t>(&PresentDialogCCallback));
    if (rune_ohos_set_device_request_callback != nullptr) {
        rune_ohos_set_device_request_callback(reinterpret_cast<uintptr_t>(&DeviceRequestCCallback));
    }
    if (rune_ohos_mic_set_permission_callback != nullptr) {
        rune_ohos_mic_set_permission_callback(reinterpret_cast<uintptr_t>(&MicRequestPermissionCCallback));
    }
    RegisterPermissionBridgeCbs();
}

napi_value OhosHostBridge_NapiSetHostServices(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    if (napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr) != napi_ok || argc < 1 || !argv[0]) {
        return nullptr;
    }
    napi_valuetype vt = napi_undefined;
    napi_typeof(env, argv[0], &vt);
    if (vt != napi_object) {
        return nullptr;
    }
    if (g_servicesRef != nullptr && g_servicesEnv != nullptr) {
        napi_delete_reference(g_servicesEnv, g_servicesRef);
        g_servicesRef = nullptr;
    }
    if (napi_create_reference(env, argv[0], 1, &g_servicesRef) != napi_ok || !g_servicesRef) {
        g_servicesRef = nullptr;
        return nullptr;
    }
    g_servicesEnv = env;
    g_mainThreadId = std::this_thread::get_id();
    rune_ohos_set_open_url_callback(reinterpret_cast<uintptr_t>(&OpenUrlCCallback));
    rune_ohos_set_file_dialog_callback(reinterpret_cast<uintptr_t>(&PresentDialogCCallback));
    if (rune_ohos_set_device_request_callback != nullptr) {
        rune_ohos_set_device_request_callback(reinterpret_cast<uintptr_t>(&DeviceRequestCCallback));
    }
    if (rune_ohos_mic_set_permission_callback != nullptr) {
        rune_ohos_mic_set_permission_callback(reinterpret_cast<uintptr_t>(&MicRequestPermissionCCallback));
    }
    RegisterPermissionBridgeCbs();
    if (rune_ohos_clipboard_register_hooks != nullptr) {
        rune_ohos_clipboard_register_hooks(&kClipCbs);
    }
    if (rune_notify_ohos_register_hooks != nullptr) {
        rune_notify_ohos_register_hooks(&kNotifyCbs);
    }
    g_servicesReady.store(true, std::memory_order_release);
    OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag, "OHOS host services bridge registered");
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiCompleteDevice(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value argv[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    double idVal = 0;
    if (argc >= 2 && argv[0] && argv[1] && rune_ohos_device_complete != nullptr) {
        napi_get_value_double(env, argv[0], &idVal);
        std::string json = ReadJsString(env, argv[1]);
        rune_ohos_device_complete(static_cast<uint64_t>(idVal),
                                  reinterpret_cast<const uint8_t*>(json.data()), json.size());
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiCompleteFileDialog(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value argv[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    double idVal = 0;
    if (argc >= 2 && argv[0] && argv[1]) {
        napi_get_value_double(env, argv[0], &idVal);
        std::string json = ReadJsString(env, argv[1]);
        rune_ohos_file_dialog_complete(static_cast<uint64_t>(idVal),
                                       reinterpret_cast<const uint8_t*>(json.data()), json.size());
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiDeliverOpenUrl(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    int32_t rc = -1;
    if (argc >= 1 && argv[0]) {
        std::string uri = ReadJsString(env, argv[0]);
        if (!uri.empty()) {
            rc = rune_ohos_open_url_incoming(reinterpret_cast<const uint8_t*>(uri.data()), uri.size());
        }
    }
    napi_value out = nullptr;
    napi_create_int32(env, rc, &out);
    return out;
}

napi_value OhosHostBridge_NapiNotifyClipboardChanged(napi_env env, napi_callback_info info) {
    (void)info;
    g_clipRevision.fetch_add(1, std::memory_order_relaxed);
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiCompleteNotificationPermission(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    bool enabled = false;
    if (argc >= 1 && argv[0]) napi_get_value_bool(env, argv[0], &enabled);
    if (rune_notify_ohos_permission_result != nullptr) {
        rune_notify_ohos_permission_result(enabled ? 1 : 0);
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiCompleteMicrophonePermission(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    bool enabled = false;
    if (argc >= 1 && argv[0]) napi_get_value_bool(env, argv[0], &enabled);
    if (rune_ohos_mic_permission_result != nullptr) {
        rune_ohos_mic_permission_result(enabled ? 1 : 0);
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiCompleteOhosRuntimePermission(napi_env env, napi_callback_info info) {
    size_t argc = 3;
    napi_value argv[3] = {nullptr, nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    if (argc >= 3 && argv[0] && argv[1] && argv[2]) {
        int32_t kind = 0;
        int64_t request_id = 0;
        bool granted = false;
        napi_get_value_int32(env, argv[0], &kind);
        napi_get_value_int64(env, argv[1], &request_id);
        napi_get_value_bool(env, argv[2], &granted);
        if (rune_ohos_permission_result != nullptr) {
            rune_ohos_permission_result(kind, request_id, granted ? 1 : 0);
        }
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}

napi_value OhosHostBridge_NapiDeliverNotificationClick(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr);
    if (argc >= 1 && argv[0] && rune_notify_ohos_click_json != nullptr) {
        std::string json = ReadJsString(env, argv[0]);
        if (!json.empty()) {
            rune_notify_ohos_click_json(reinterpret_cast<const uint8_t*>(json.data()), json.size());
        }
    }
    napi_value undef = nullptr;
    napi_get_undefined(env, &undef);
    return undef;
}
