#pragma once

#include <napi/native_api.h>
#include <uv.h>

// OpenHarmony host service bridge (`libentry.so`): system clipboard via ArkTS `pasteboard`,
// outgoing URL opening (`openLink`), and native file/photo picker presentation. Runs the UI
// side of all bridges on the ArkUI UI thread's libuv loop and lets Rust clipboard worker
// threads block on bounded condition-variable waits instead of touching NAPI directly.

void OhosHostBridge_InitUv(napi_env env, uv_loop_t* loop);

napi_value OhosHostBridge_NapiSetHostServices(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiCompleteFileDialog(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiCompleteDevice(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiDeliverOpenUrl(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiNotifyClipboardChanged(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiCompleteNotificationPermission(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiDeliverNotificationClick(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiCompleteMicrophonePermission(napi_env env, napi_callback_info info);
napi_value OhosHostBridge_NapiCompleteOhosRuntimePermission(napi_env env, napi_callback_info info);
