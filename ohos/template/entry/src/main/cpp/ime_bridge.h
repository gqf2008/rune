#pragma once

// Native HarmonyOS soft keyboard bridge using OH_InputMethodController (no ArkUI TextInput).
// All public functions must be called on the ArkUI UI thread and NEVER while holding g_mutex
// (Attach/Detach/Notify* may synchronously invoke editor proxy callbacks on another thread).

#include <cstddef>
#include <cstdint>
#include <uv.h>

// Mirrors Rust `platform::ohos_ime::OhosImeSnapshot` (layout must match).
constexpr size_t kRuneImeTextCap = 4096;

struct RuneOhosImeSnapshot {
    int32_t wants_keyboard;
    int32_t input_type;
    int32_t enter_key_type;
    int32_t secure;
    int32_t reset;
    int32_t field_tap;
    int32_t has_text;
    int32_t sel_start;
    int32_t sel_end;
    float caret_px[4];
    size_t text_len;
    size_t text_doc_start;
    uint16_t text_utf16[kRuneImeTextCap];
    int32_t composing;
};

void RuneImeBridge_InitUv(uv_loop_t* loop);
void RuneImeBridge_Sync(double scale, double originXVp, double originYVp);
void RuneImeBridge_HideAndDetach();

// Called from ime_bridge on the UI thread after applying IME edits so preedit/commit paint immediately.
void RuneHostPumpFrameNow();
