# CMakeLists.txt for the Rune OpenHarmony NAPI host (`libentry.so`).
#
# Configurable cache variables (pass via DevEco `externalNativeOptions.arguments`
# or `cmake -D...`):
#   RUNE_APP_LIB   Rust cdylib stem WITHOUT `lib` prefix or `.so` suffix (default: rune_app).
#   RUNE_APP_SO_DIR Directory holding `lib${RUNE_APP_LIB}.so` for the target ABI.
#                   Defaults to `entry/libs/${OHOS_ARCH}` (e.g. entry/libs/arm64-v8a),
#                   which hvigor packages into the HAP automatically.

cmake_minimum_required(VERSION 3.5.0)
project(rune_ohos_host)

set(RUNE_APP_LIB "rune_app" CACHE STRING "Rust cdylib stem (lib<RUNE_APP_LIB>.so)")
set(RUNE_APP_SO_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../../libs/${OHOS_ARCH}" CACHE PATH
    "Directory containing the Rust cdylib for OHOS_ARCH")

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

set(RUNE_APP_SO "${RUNE_APP_SO_DIR}/lib${RUNE_APP_LIB}.so")
if(NOT EXISTS "${RUNE_APP_SO}")
    message(FATAL_ERROR
        "Rust cdylib not found: ${RUNE_APP_SO}\n"
        "Build it with: cargo build --target aarch64-unknown-linux-ohos --release\n"
        "and copy librune_app.so to entry/libs/arm64-v8a/, or override "
        "-DRUNE_APP_SO_DIR=... and -DRUNE_APP_LIB=...")
endif()

# Import the Rust cdylib as a shared dependency. IMPORTED_NO_SONAME makes CMake
# link via -L/-l so DT_NEEDED records `lib${RUNE_APP_LIB}.so` (never a host path).
add_library(${RUNE_APP_LIB} SHARED IMPORTED GLOBAL)
set_target_properties(${RUNE_APP_LIB} PROPERTIES
    IMPORTED_LOCATION "${RUNE_APP_SO}"
    IMPORTED_NO_SONAME TRUE
)

add_library(entry SHARED napi_init.cpp ime_bridge.cpp ohos_host_bridge.cpp)

find_library(napi-lib ace_napi.z REQUIRED)
find_library(ace-ndk-lib ace_ndk.z REQUIRED)
find_library(window-lib native_window REQUIRED)
find_library(vsync-lib native_vsync REQUIRED)
find_library(hilog-lib hilog_ndk.z REQUIRED)
find_library(uv-lib uv REQUIRED)
find_library(imf-lib ohinputmethod REQUIRED)

target_link_libraries(entry PUBLIC
    ${RUNE_APP_LIB}
    ${napi-lib}
    ${ace-ndk-lib}
    ${window-lib}
    ${vsync-lib}
    ${hilog-lib}
    ${uv-lib}
    ${imf-lib}
)

# Let libentry.so resolve librune_app.so from the HAP native library directory only
# ($ORIGIN, never the host build path).
set_target_properties(entry PROPERTIES
    BUILD_WITH_INSTALL_RPATH TRUE
    BUILD_RPATH "\$ORIGIN"
    INSTALL_RPATH "\$ORIGIN"
    LINK_FLAGS "-Wl,-z,origin"
)

# Copy the Rust cdylib next to libentry.so so hvigor packages BOTH into HAP
# libs/<abi>/ (DevEco always packs .so outputs from externalNativeOptions).
add_custom_command(TARGET entry POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "${RUNE_APP_SO}" "$<TARGET_FILE_DIR:entry>/lib${RUNE_APP_LIB}.so"
)
