// Native HarmonyOS IME controller bridge (libohinputmethod.so).
// Thread model:
// - SyncInternal, DetachNow, OnImeAsync and BridgeState run ONLY on the ArkUI UI thread.
// - IMF editor proxy callbacks may run on an IMF IPC thread:
//   * synchronous readers touch ONLY g_cache under g_cacheMutex (never g_mutex, never Rust TLS);
//   * command callbacks push into g_queue under g_queueMutex and uv_async_send to the UI loop.

#include "ime_bridge.h"

#include <hilog/log.h>
#include <inputmethod/inputmethod_attach_options_capi.h>
#include <inputmethod/inputmethod_controller_capi.h>
#include <inputmethod/inputmethod_cursor_info_capi.h>
#include <inputmethod/inputmethod_inputmethod_proxy_capi.h>
#include <inputmethod/inputmethod_text_config_capi.h>
#include <inputmethod/inputmethod_text_editor_proxy_capi.h>
#include <inputmethod/inputmethod_types_capi.h>

#include <algorithm>
#include <cmath>
#include <deque>
#include <mutex>
#include <string>
#include <utility>

extern "C" {
void rune_ohos_ime_commit_text(const char* utf8, size_t len);
void rune_ohos_ime_delete(int32_t before_chars, int32_t after_chars);
void rune_ohos_ime_finish();
void rune_ohos_ime_preedit(const char* utf8, size_t len, int32_t cursor_start, int32_t cursor_end);
void rune_ohos_ime_enter();
void rune_ohos_ime_move_cursor(int32_t direction);
void rune_ohos_ime_select(int32_t start_byte, int32_t end_byte);
void rune_ohos_ime_select_all();
void rune_ohos_ime_poll(RuneOhosImeSnapshot* out);
}

namespace {

constexpr unsigned int kLogDomain = 0xFF00;
constexpr const char* kLogTag = "RuneIme";

void LogLine(const std::string& msg) {
    OH_LOG_Print(LOG_APP, LOG_INFO, kLogDomain, kLogTag, "%{public}s", msg.c_str());
}
void LogErr(const std::string& msg) {
    OH_LOG_Print(LOG_APP, LOG_ERROR, kLogDomain, kLogTag, "%{public}s", msg.c_str());
}

bool IsHighSurrogate(char16_t c) {
    return (static_cast<uint32_t>(c) & 0xFC00u) == 0xD800u;
}
bool IsLowSurrogate(char16_t c) {
    return (static_cast<uint32_t>(c) & 0xFC00u) == 0xDC00u;
}

// Clamps a UTF-16 offset to [0, length] and snaps it to a code-point boundary (not low surrogate).
size_t ClampUtf16Index(const char16_t* s, size_t length, int32_t idx) {
    size_t i = idx <= 0 ? 0 : static_cast<size_t>(idx);
    if (i > length) {
        i = length;
    }
    if (i > 0 && i < length && IsLowSurrogate(s[i]) && IsHighSurrogate(s[i - 1])) {
        i -= 1;
    }
    return i;
}

void AppendUtf8CodePoint(std::string& out, uint32_t cp) {
    if (cp <= 0x7Fu) {
        out.push_back(static_cast<char>(cp));
    } else if (cp <= 0x7FFu) {
        out.push_back(static_cast<char>(0xC0u | (cp >> 6)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    } else if (cp <= 0xFFFFu) {
        out.push_back(static_cast<char>(0xE0u | (cp >> 12)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 6) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    } else {
        out.push_back(static_cast<char>(0xF0u | (cp >> 18)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 12) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 6) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    }
}

std::string Utf16RangeToUtf8(const char16_t* s, size_t begin, size_t end) {
    std::string out;
    out.reserve((end - begin) * 2);
    for (size_t i = begin; i < end; ++i) {
        uint32_t cp = static_cast<uint32_t>(s[i]);
        if (IsHighSurrogate(s[i]) && i + 1 < end && IsLowSurrogate(s[i + 1])) {
            cp = 0x10000u + ((cp - 0xD800u) << 10) + (static_cast<uint32_t>(s[i + 1]) - 0xDC00u);
            ++i;
        } else if (IsHighSurrogate(s[i]) || IsLowSurrogate(s[i])) {
            cp = 0xFFFDu;
        }
        AppendUtf8CodePoint(out, cp);
    }
    return out;
}

std::string Utf16ToUtf8(const char16_t* s, size_t length) {
    if (s == nullptr || length == 0) {
        return std::string();
    }
    return Utf16RangeToUtf8(s, 0, length);
}

struct TextCache {
    std::u16string text;
    int32_t selStart = 0;
    int32_t selEnd = 0;
    int32_t inputType = 0;
    int32_t enterKeyType = 0;
    // Exact text + document byte origin last passed to NotifySelectionChange; IMF
    // handleSetSelection offsets index into this buffer, not a later polled window.
    std::u16string sentText;
    size_t sentDocStart = 0;
};

std::mutex g_cacheMutex;
TextCache g_cache;

enum class MsgKind {
    Commit,
    Preedit,
    FinishPreview,
    DeleteBackward,
    DeleteForward,
    EnterKey,
    MoveCursor,
    SetSelection,
    SelectAll,
    KeyboardHidden,
    KeyboardShown,
};

struct ImeMessage {
    MsgKind kind;
    std::string utf8;
    int32_t a = 0;
    int32_t b = 0;
};

std::mutex g_queueMutex;
std::deque<ImeMessage> g_queue;
uv_async_t g_imeAsync;
bool g_imeUvInited = false;

struct BridgeState {
    InputMethod_TextEditorProxy* editorProxy = nullptr;
    InputMethod_InputMethodProxy* proxy = nullptr;
    bool attached = false;
    bool attachFailed = false;
    bool suppressShow = false; // user dismissed keyboard with Back/gesture; field still focused
    bool keyboardVisible = false;
    int32_t lastInputType = -1;
    int32_t lastEnterKeyType = -1;
    std::u16string lastSentText;
    int32_t lastSentSelStart = -1;
    int32_t lastSentSelEnd = -1;
    bool selectionSent = false;
    float lastCaretPx[4] = {-1.0f, -1.0f, -1.0f, -1.0f};
    bool caretSent = false;
};

BridgeState g_bridge;
double g_lastScale = 1.0;
double g_lastOriginX = 0.0;
double g_lastOriginY = 0.0;

void Enqueue(ImeMessage msg) {
    {
        std::lock_guard<std::mutex> lock(g_queueMutex);
        if (g_queue.size() < 512) {
            g_queue.push_back(std::move(msg));
        }
    }
    if (g_imeUvInited) {
        uv_async_send(&g_imeAsync);
    }
}

// --- Editor proxy callbacks (may run on IMF IPC threads) ---

void OnGetTextConfig(InputMethod_TextEditorProxy*, InputMethod_TextConfig* config) {
    if (config == nullptr) {
        return;
    }
    TextCache copy;
    {
        std::lock_guard<std::mutex> lock(g_cacheMutex);
        copy.inputType = g_cache.inputType;
        copy.enterKeyType = g_cache.enterKeyType;
        copy.selStart = g_cache.selStart;
        copy.selEnd = g_cache.selEnd;
    }
    OH_TextConfig_SetInputType(config, static_cast<InputMethod_TextInputType>(copy.inputType));
    OH_TextConfig_SetEnterKeyType(config, static_cast<InputMethod_EnterKeyType>(copy.enterKeyType));
    OH_TextConfig_SetPreviewTextSupport(config, true);
    OH_TextConfig_SetSelection(config, copy.selStart, copy.selEnd);
}

void OnInsertText(InputMethod_TextEditorProxy*, const char16_t* text, size_t length) {
    std::string utf8 = Utf16ToUtf8(text, length);
    if (utf8.empty()) {
        return;
    }
    ImeMessage m{MsgKind::Commit};
    m.utf8 = std::move(utf8);
    Enqueue(std::move(m));
}

void OnDeleteForward(InputMethod_TextEditorProxy*, int32_t length) {
    if (length <= 0) {
        return;
    }
    ImeMessage m{MsgKind::DeleteForward};
    m.a = std::min(length, 4096);
    Enqueue(std::move(m));
}

void OnDeleteBackward(InputMethod_TextEditorProxy*, int32_t length) {
    if (length <= 0) {
        return;
    }
    ImeMessage m{MsgKind::DeleteBackward};
    m.a = std::min(length, 4096);
    Enqueue(std::move(m));
}

void OnSendKeyboardStatus(InputMethod_TextEditorProxy*, InputMethod_KeyboardStatus status) {
    if (status == IME_KEYBOARD_STATUS_HIDE) {
        Enqueue(ImeMessage{MsgKind::KeyboardHidden});
    } else if (status == IME_KEYBOARD_STATUS_SHOW) {
        Enqueue(ImeMessage{MsgKind::KeyboardShown});
    }
}

void OnSendEnterKey(InputMethod_TextEditorProxy*, InputMethod_EnterKeyType t) {
    Enqueue(ImeMessage{MsgKind::EnterKey});
}

void OnMoveCursor(InputMethod_TextEditorProxy*, InputMethod_Direction direction) {
    ImeMessage m{MsgKind::MoveCursor};
    m.a = static_cast<int32_t>(direction);
    Enqueue(std::move(m));
}

void OnHandleSetSelection(InputMethod_TextEditorProxy*, int32_t start, int32_t end) {
    int32_t aByte = 0;
    int32_t bByte = 0;
    {
        std::lock_guard<std::mutex> lock(g_cacheMutex);
        const size_t len = g_cache.sentText.size();
        size_t sIdx = ClampUtf16Index(g_cache.sentText.data(), len, start);
        size_t eIdx = ClampUtf16Index(g_cache.sentText.data(), len, end);
        if (eIdx < sIdx) {
            const size_t tmp = sIdx;
            sIdx = eIdx;
            eIdx = tmp;
        }
        const size_t bStart = Utf16RangeToUtf8(g_cache.sentText.data(), 0, sIdx).size();
        const size_t bEnd = Utf16RangeToUtf8(g_cache.sentText.data(), 0, eIdx).size();
        aByte = static_cast<int32_t>(g_cache.sentDocStart + bStart);
        bByte = static_cast<int32_t>(g_cache.sentDocStart + bEnd);
    }
    ImeMessage m{MsgKind::SetSelection};
    m.a = aByte;
    m.b = bByte;
    Enqueue(std::move(m));
}

void OnHandleExtendAction(InputMethod_TextEditorProxy*, InputMethod_ExtendAction action) {
    if (action != IME_EXTEND_ACTION_SELECT_ALL) {
        return;
    }
    Enqueue(ImeMessage{MsgKind::SelectAll});
}

void OnGetLeftTextOfCursor(InputMethod_TextEditorProxy*, int32_t number, char16_t text[], size_t* length) {
    if (length == nullptr) {
        return;
    }
    *length = 0;
    if (text == nullptr || number <= 0) {
        return;
    }
    std::lock_guard<std::mutex> lock(g_cacheMutex);
    const size_t total = g_cache.text.size();
    size_t end = ClampUtf16Index(g_cache.text.data(), total, g_cache.selStart);
    size_t maxTake = static_cast<size_t>(number);
    size_t take = end < maxTake ? end : maxTake;
    size_t start = end - take;
    while (start < end && IsLowSurrogate(g_cache.text[start])) {
        start += 1; // never start mid-surrogate
    }
    size_t written = end - start;
    for (size_t i = 0; i < written; ++i) {
        text[i] = g_cache.text[start + i];
    }
    *length = written;
}

void OnGetRightTextOfCursor(InputMethod_TextEditorProxy*, int32_t number, char16_t text[], size_t* length) {
    if (length == nullptr) {
        return;
    }
    *length = 0;
    if (text == nullptr || number <= 0) {
        return;
    }
    std::lock_guard<std::mutex> lock(g_cacheMutex);
    const size_t total = g_cache.text.size();
    size_t start = ClampUtf16Index(g_cache.text.data(), total, g_cache.selEnd);
    size_t maxTake = static_cast<size_t>(number);
    size_t avail = total - start;
    size_t written = avail < maxTake ? avail : maxTake;
    while (written > 0 && start + written < total && IsLowSurrogate(g_cache.text[start + written])) {
        written -= 1; // never split a surrogate pair at the end
    }
    for (size_t i = 0; i < written; ++i) {
        text[i] = g_cache.text[start + i];
    }
    *length = written;
}

int32_t OnGetTextIndexAtCursor(InputMethod_TextEditorProxy*) {
    std::lock_guard<std::mutex> lock(g_cacheMutex);
    return std::max(0, g_cache.selStart);
}

int32_t OnReceivePrivateCommand(InputMethod_TextEditorProxy*, InputMethod_PrivateCommand*[], size_t) {
    return 0;
}

int32_t OnSetPreviewText(InputMethod_TextEditorProxy*, const char16_t text[], size_t length, int32_t, int32_t) {
    // IMF's start/end are UTF-16 positions in the document range to replace (-1 =
    // PREVIEW_TEXT_RANGE_DEFAULT means current selection), NOT cursor offsets inside preview.
    // Pass cursor = None (-1) so Rune places the caret at the end of the preview text, matching
    // ArkUI's SetPreviewTextOperation caret placement.
    if (text == nullptr) {
        if (length != 0) {
            return 1;
        }
        ImeMessage m{MsgKind::Preedit};
        m.a = -1;
        m.b = -1;
        Enqueue(std::move(m));
        return 0;
    }
    std::string utf8 = Utf16RangeToUtf8(text, 0, length);
    ImeMessage m{MsgKind::Preedit};
    m.utf8 = std::move(utf8);
    m.a = -1;
    m.b = -1;
    Enqueue(std::move(m));
    return 0;
}

void OnFinishTextPreview(InputMethod_TextEditorProxy*) {
    Enqueue(ImeMessage{MsgKind::FinishPreview});
}

InputMethod_TextEditorProxy* EnsureEditorProxy(BridgeState& s) {
    if (s.editorProxy != nullptr) {
        return s.editorProxy;
    }
    InputMethod_TextEditorProxy* proxy = OH_TextEditorProxy_Create();
    if (proxy == nullptr) {
        LogErr("OH_TextEditorProxy_Create failed");
        return nullptr;
    }
    OH_TextEditorProxy_SetGetTextConfigFunc(proxy, OnGetTextConfig);
    OH_TextEditorProxy_SetInsertTextFunc(proxy, OnInsertText);
    OH_TextEditorProxy_SetDeleteForwardFunc(proxy, OnDeleteForward);
    OH_TextEditorProxy_SetDeleteBackwardFunc(proxy, OnDeleteBackward);
    OH_TextEditorProxy_SetSendKeyboardStatusFunc(proxy, OnSendKeyboardStatus);
    OH_TextEditorProxy_SetSendEnterKeyFunc(proxy, OnSendEnterKey);
    OH_TextEditorProxy_SetMoveCursorFunc(proxy, OnMoveCursor);
    OH_TextEditorProxy_SetHandleSetSelectionFunc(proxy, OnHandleSetSelection);
    OH_TextEditorProxy_SetHandleExtendActionFunc(proxy, OnHandleExtendAction);
    OH_TextEditorProxy_SetGetLeftTextOfCursorFunc(proxy, OnGetLeftTextOfCursor);
    OH_TextEditorProxy_SetGetRightTextOfCursorFunc(proxy, OnGetRightTextOfCursor);
    OH_TextEditorProxy_SetGetTextIndexAtCursorFunc(proxy, OnGetTextIndexAtCursor);
    OH_TextEditorProxy_SetReceivePrivateCommandFunc(proxy, OnReceivePrivateCommand);
    OH_TextEditorProxy_SetSetPreviewTextFunc(proxy, OnSetPreviewText);
    OH_TextEditorProxy_SetFinishTextPreviewFunc(proxy, OnFinishTextPreview);
    s.editorProxy = proxy;
    return proxy;
}

void DetachNow(BridgeState& s, bool hideKeyboard) {
    if (!s.attached || s.proxy == nullptr) {
        s.attached = false;
        s.proxy = nullptr;
        return;
    }
    InputMethod_InputMethodProxy* p = s.proxy;
    s.proxy = nullptr;
    s.attached = false;
    if (hideKeyboard) {
        OH_InputMethodProxy_HideKeyboard(p);
    }
    OH_InputMethodController_Detach(p);
    s.selectionSent = false;
    s.caretSent = false;
}

bool AttachNow(BridgeState& s, bool showKeyboard, int32_t inputType, int32_t enterKeyType) {
    InputMethod_TextEditorProxy* editor = EnsureEditorProxy(s);
    if (editor == nullptr) {
        return false;
    }
    InputMethod_AttachOptions* opts = OH_AttachOptions_Create(showKeyboard);
    if (opts == nullptr) {
        LogErr("OH_AttachOptions_Create failed");
        return false;
    }
    InputMethod_InputMethodProxy* outProxy = nullptr;
    InputMethod_ErrorCode rc = OH_InputMethodController_Attach(editor, opts, &outProxy);
    OH_AttachOptions_Destroy(opts);
    if (rc != IME_ERR_OK || outProxy == nullptr) {
        LogErr("OH_InputMethodController_Attach failed rc=" + std::to_string(static_cast<int>(rc)));
        return false;
    }
    s.proxy = outProxy;
    s.attached = true;
    s.keyboardVisible = showKeyboard;
    s.lastInputType = inputType;
    s.lastEnterKeyType = enterKeyType;
    s.selectionSent = false;
    s.caretSent = false;
    LogLine("IME attached inputType=" + std::to_string(inputType) +
            " enterKey=" + std::to_string(enterKeyType) + " show=" + (showKeyboard ? "1" : "0"));
    return true;
}

void SyncInternal() {
    RuneOhosImeSnapshot snap{};
    rune_ohos_ime_poll(&snap);

    size_t textLen = snap.text_len < kRuneImeTextCap ? snap.text_len : kRuneImeTextCap;
    int32_t selStart = std::max(0, std::min(snap.sel_start, static_cast<int32_t>(textLen)));
    int32_t selEnd = std::max(selStart, std::min(snap.sel_end, static_cast<int32_t>(textLen)));

    std::u16string newText;
    newText.reserve(textLen);
    for (size_t i = 0; i < textLen; ++i) {
        newText.push_back(static_cast<char16_t>(snap.text_utf16[i]));
    }
    // While composing the IME owns text/selection state: keep the last committed text cache.
    if (snap.composing == 0) {
        std::lock_guard<std::mutex> lock(g_cacheMutex);
        g_cache.text = newText;
        g_cache.selStart = selStart;
        g_cache.selEnd = selEnd;
    }
    {
        std::lock_guard<std::mutex> lock(g_cacheMutex);
        g_cache.inputType = snap.input_type;
        g_cache.enterKeyType = snap.enter_key_type;
    }

    BridgeState& s = g_bridge;
    if (!snap.wants_keyboard) {
        if (s.attached) {
            DetachNow(s, true);
            LogLine("IME detached (focus lost)");
        }
        s.suppressShow = false;
        s.attachFailed = false;
        s.keyboardVisible = false;
        s.lastSentText.clear();
        s.selectionSent = false;
        s.caretSent = false;
        return;
    }

    if (snap.field_tap != 0) {
        s.suppressShow = false;
    }

    bool configChanged = s.attached &&
        (snap.input_type != s.lastInputType || snap.enter_key_type != s.lastEnterKeyType);
    bool resetRequested = (snap.reset != 0);
    if (!s.attached || configChanged || resetRequested) {
        // `reset` is Rune's ime_reset (session must restart): re-attach the input session so
        // IMF drops any stale preview, like Android's restartInput.
        if (configChanged || resetRequested) {
            DetachNow(s, false);
        }
        if (s.attachFailed && snap.field_tap == 0) {
            return;
        }
        bool show = !s.suppressShow;
        if (AttachNow(s, show, snap.input_type, snap.enter_key_type)) {
            s.attachFailed = false;
        } else {
            s.attachFailed = true;
            return;
        }
    }

    // Keep selection & text context synced; skip redundant IPC when nothing changed.
    bool selChanged = !s.selectionSent ||
        s.lastSentSelStart != selStart || s.lastSentSelEnd != selEnd || s.lastSentText != newText;
    if (snap.composing == 0 && selChanged && s.proxy != nullptr) {
        OH_InputMethodProxy_NotifySelectionChange(
            s.proxy, reinterpret_cast<char16_t*>(newText.data()), newText.size(), selStart, selEnd);
        {
            std::lock_guard<std::mutex> lock(g_cacheMutex);
            g_cache.sentText = newText;
            g_cache.sentDocStart = snap.text_doc_start;
        }
        s.lastSentText = newText;
        s.lastSentSelStart = selStart;
        s.lastSentSelEnd = selEnd;
        s.selectionSent = true;
    }

    float l = static_cast<float>(g_lastOriginX * g_lastScale) + snap.caret_px[0];
    float t = static_cast<float>(g_lastOriginY * g_lastScale) + snap.caret_px[1];
    float w = std::max(1.0f, snap.caret_px[2]);
    float h = std::max(1.0f, snap.caret_px[3]);
    float curCaret[4] = {l, t, w, h};
    bool caretChanged = !s.caretSent;
    for (int i = 0; i < 4; ++i) {
        if (std::fabs(curCaret[i] - s.lastCaretPx[i]) > 0.5f) {
            caretChanged = true;
        }
    }
    if (caretChanged && s.proxy != nullptr) {
        InputMethod_CursorInfo* info = OH_CursorInfo_Create(l, t, w, h);
        if (info != nullptr) {
            OH_InputMethodProxy_NotifyCursorUpdate(s.proxy, info);
            OH_CursorInfo_Destroy(info);
        }
        for (int i = 0; i < 4; ++i) {
            s.lastCaretPx[i] = curCaret[i];
        }
        s.caretSent = true;
    }

    if (s.proxy != nullptr && !s.suppressShow && snap.field_tap != 0) {
        OH_InputMethodProxy_ShowKeyboard(s.proxy);
        s.keyboardVisible = true;
    }
}

void OnImeAsync(uv_async_t*) {
    std::deque<ImeMessage> batch;
    {
        std::lock_guard<std::mutex> lock(g_queueMutex);
        batch.swap(g_queue);
    }
    for (const ImeMessage& m : batch) {
        switch (m.kind) {
            case MsgKind::Commit:
                rune_ohos_ime_commit_text(m.utf8.data(), m.utf8.size());
                break;
            case MsgKind::Preedit:
                rune_ohos_ime_preedit(m.utf8.data(), m.utf8.size(), m.a, m.b);
                break;
            case MsgKind::FinishPreview:
                rune_ohos_ime_finish();
                break;
            case MsgKind::DeleteBackward:
                rune_ohos_ime_delete(m.a, 0);
                break;
            case MsgKind::DeleteForward:
                rune_ohos_ime_delete(0, m.a);
                break;
            case MsgKind::EnterKey:
                rune_ohos_ime_enter();
                break;
            case MsgKind::MoveCursor:
                rune_ohos_ime_move_cursor(m.a);
                break;
            case MsgKind::SetSelection:
                rune_ohos_ime_select(m.a, m.b);
                break;
            case MsgKind::SelectAll:
                rune_ohos_ime_select_all();
                break;
            case MsgKind::KeyboardHidden:
                // Only an attached session counts as a user dismissal; a late HIDE arriving
                // after Detach must not finish or suppress the next field's keyboard.
                if (g_bridge.attached) {
                    g_bridge.suppressShow = true;
                    g_bridge.keyboardVisible = false;
                    rune_ohos_ime_finish();
                }
                break;
            case MsgKind::KeyboardShown:
                g_bridge.keyboardVisible = true;
                break;
        }
    }
    if (!batch.empty()) {
        // Paint preedit/commit immediately on the UI thread; SyncInternal runs inside pump.
        RuneHostPumpFrameNow();
    }
}

} // namespace

void RuneImeBridge_InitUv(uv_loop_t* loop) {
    if (g_imeUvInited || loop == nullptr) {
        return;
    }
    if (uv_async_init(loop, &g_imeAsync, OnImeAsync) == 0) {
        g_imeUvInited = true;
    }
}

void RuneImeBridge_Sync(double scale, double originXVp, double originYVp) {
    if (scale > 0.0) {
        g_lastScale = scale;
    }
    g_lastOriginX = originXVp;
    g_lastOriginY = originYVp;
    SyncInternal();
}

void RuneImeBridge_HideAndDetach() {
    DetachNow(g_bridge, true);
    g_bridge.suppressShow = false;
    g_bridge.attachFailed = false;
    g_bridge.keyboardVisible = false;
    rune_ohos_ime_finish();
}
