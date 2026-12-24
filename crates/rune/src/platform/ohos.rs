//! OpenHarmony / HarmonyOS NEXT standalone app host and C ABI entry exports for an ArkTS/NAPI
//! C++ bridge (`XComponent` + `OH_NativeVSync`).
//!
//! `rune_ohos_main!(entry)` in the user's crate exports `rune_ohos_start`, which invokes `entry`
//! once on the ArkUI UI thread. `entry` calls `App::new(spec).run()` -> `ohos_try_run` ->
//! [`run_windows`], which stores the primary window's type-erased spec in a UI-thread slot and
//! returns immediately. Surface callbacks (`rune_ohos_surface_created` / `_changed` /
//! `_destroyed`) attach, resize and detach `OhosLayerHost`, and `rune_ohos_frame` drives frames.

#![allow(unsafe_code)]

use std::time::Duration;

use crate::TouchPhase;
use crate::time::Instant;

/// Touch action codes passed by the OHOS bridge (`0` down/start, `1` up/end, `2` move, `3` cancel).
pub(crate) fn touch_phase_for_action(action: i32) -> Option<TouchPhase> {
    match action {
        0 => Some(TouchPhase::Started),
        1 => Some(TouchPhase::Ended),
        2 => Some(TouchPhase::Moved),
        3 => Some(TouchPhase::Cancelled),
        _ => None,
    }
}

/// Sanitizes physical dimensions and display scale into a logical viewport and `f32` scale.
pub(crate) fn logical_viewport(width_px: i32, height_px: i32, scale: f64) -> ((f32, f32), f32) {
    let sf = if scale.is_finite() && scale > 0.0 { scale as f32 } else { 1.0 };
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let w = width_px.max(0) as f32 / sf;
    let h = height_px.max(0) as f32 / sf;
    ((w, h), sf)
}

/// Maps OHOS vsync timestamps (nanoseconds from an arbitrary monotonic origin) onto `Instant`s.
pub(crate) struct FrameTimeAnchor {
    anchor: Option<(Instant, i64)>,
    last: Option<Instant>,
}

impl FrameTimeAnchor {
    pub(crate) fn new() -> Self { Self { anchor: None, last: None } }

    pub(crate) fn instant_for(&mut self, ts_ns: i64) -> Instant {
        let now = crate::time::now();
        let candidate = if ts_ns <= 0 {
            now
        } else {
            match self.anchor {
                None => {
                    self.anchor = Some((now, ts_ns));
                    now
                }
                Some((base_at, base_ns)) => {
                    let delta = ts_ns.saturating_sub(base_ns);
                    if delta < 0 {
                        now
                    } else {
                        base_at + Duration::from_nanos(delta as u64)
                    }
                }
            }
        };
        // Mixing real-clock timer/waker frames (`ts_ns == 0`) with anchored vsync frames can map
        // a vsync slightly behind an already-emitted real-clock `now`; keep `Instant`s monotonic.
        let out = self.last.map_or(candidate, |prev| prev.max(candidate));
        self.last = Some(out);
        out
    }
}

/// Frame pacing for the OHOS bridge: `0` asks for the next vsync immediately, `> 0` asks
/// for a timer wake after N milliseconds (`wake_after_secs` from the last frame), and `-1`
/// stops requesting frames until input, focus or a runtime waker wakes the host.
pub(crate) fn next_frame_delay_ms(animating: bool, wake_after_secs: Option<f64>) -> i64 {
    if animating {
        return 0;
    }
    match wake_after_secs {
        Some(secs) if secs.is_finite() && secs >= 0.0 => {
            // `0.0` means the timer deadline is already due (or due on the next tick): schedule an
            // immediate 1 ms timer wake, never `-1` (which parks the host until external input).
            ((secs * 1000.0).ceil() as i64).clamp(1, 86_400_000)
        }
        _ => -1,
    }
}

#[cfg(target_env = "ohos")]
mod imp {
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};

    #[link(name = "hilog_ndk.z")]
    unsafe extern "C" {
        fn OH_LOG_Print(log_type: u32, log_level: u32, domain: u32, tag: *const c_char, fmt: *const c_char, ...) -> i32;
    }

    /// Writes an error to HarmonyOS hilog (`tag = RuneOhos`, level LOG_ERROR).
    fn log_error(msg: &str) {
        let clean = msg.replace('\0', " ");
        if let Ok(cmsg) = std::ffi::CString::new(clean) {
            // SAFETY: valid format string with one C-string argument; buffers outlive the call.
            unsafe {
                OH_LOG_Print(
                    0,
                    6,
                    0xFF01,
                    c"RuneOhos".as_ptr(),
                    c"%{public}s".as_ptr(),
                    cmsg.as_ptr(),
                );
            }
        }
    }
    fn install_panic_hook() {
        static INSTALLED: std::sync::Once = std::sync::Once::new();
        INSTALLED.call_once(|| {
            std::panic::set_hook(Box::new(|info| {
                let loc = info
                    .location()
                    .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                    .unwrap_or_else(|| "unknown location".to_owned());
                let payload = info
                    .payload()
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| info.payload().downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| info.to_string());
                let mut msg = format!("OpenHarmony panic: {payload} at {loc}");
                let mut end = msg.len().min(1024);
                while !msg.is_char_boundary(end) {
                    end -= 1;
                }
                msg.truncate(end);
                log_error(&msg);
            }));
        });
    }

    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

    #[cfg(feature = "text-edit")]
    use crate::edit::ohos_ime::{self, Action as ImeAction, Event as ImeEvent};
    use crate::platform::embed::OhosLayerHost;
    use crate::platform::target_hooks::ErasedOhosSpec;
    use crate::runtime::Waker;
    use crate::time::Instant;
    use crate::windows::{AnyWindowSpec, Display};
    #[cfg(not(feature = "text-edit"))]
    use ohos_ime::{Action as ImeAction, Event as ImeEvent};
    /// Fallback IME state machine when `text-edit` is disabled: keeps the C ABI link-complete and
    /// delivers plain text / Backspace / Enter via `Key` events without `rune-edit`.
    #[cfg(not(feature = "text-edit"))]
    mod ohos_ime {
        #[derive(Default)]
        pub struct State;
        impl State {
            pub fn is_composing(&self) -> bool {
                false
            }
        }
        pub enum Event {
            Commit(String),
            Preedit {
                text: String,
                cursor: Option<(usize, usize)>,
            },
            FinishComposing,
            Cancel,
            DeleteSurroundingText {
                before: i32,
                after: i32,
            },
            EnterKey,
        }
        pub enum Action {
            Ime(crate::Ime),
            Key(crate::KeyEvent),
        }
        pub fn step(_state: &mut State, ev: Event) -> Vec<Action> {
            match ev {
                Event::Commit(t) if !t.is_empty() => {
                    vec![Action::Key(crate::KeyEvent::from(crate::Key::Text(t)))]
                }
                Event::EnterKey => vec![Action::Key(crate::KeyEvent::from(crate::Key::Enter))],
                Event::DeleteSurroundingText { .. } => {
                    vec![Action::Key(crate::KeyEvent::from(crate::Key::Backspace))]
                }
                _ => Vec::new(),
            }
        }
    }
    use crate::Ime;
    use crate::platform::ohos_ime::{OhosImeSnapshot, fill_snapshot};

    use super::{FrameTimeAnchor, logical_viewport, next_frame_delay_ms, touch_phase_for_action};

    const OK: i32 = 0;
    const ALREADY_STARTED: i32 = 1;
    const ERR_NULL_WINDOW: i32 = -1;
    const ERR_NO_SPEC: i32 = -2;
    const ERR_HOST_CREATE: i32 = -3;
    const ERR_PANIC: i32 = -4;
    const ERR_BUSY: i32 = -5;

    static ENTRY_RAN: AtomicBool = AtomicBool::new(false);
    static WAKE_CB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    /// OS appearance reported by ArkTS (`0` = light, `1` = dark); HarmonyOS has no XDG/D-Bus portal.
    static DARK_MODE: AtomicI32 = AtomicI32::new(0);

    struct OhosHostState {
        host: Option<OhosLayerHost>,
        spec: Option<ErasedOhosSpec>,
        native_window: *mut c_void,
        viewport: (f32, f32),
        scale: f32,
        started_at: Instant,
        frame_clock: FrameTimeAnchor,
        ime_state: ohos_ime::State,
        focused_index: Option<usize>,
        last_animating: bool,
        last_wake_after_secs: Option<f64>,
    }

    impl Default for OhosHostState {
        fn default() -> Self {
            Self {
                host: None,
                spec: None,
                native_window: ptr::null_mut(),
                viewport: (0.0, 0.0),
                scale: 1.0,
                started_at: crate::time::now(),
                frame_clock: FrameTimeAnchor::new(),
                ime_state: ohos_ime::State::default(),
                focused_index: None,
                last_animating: false,
                last_wake_after_secs: None,
            }
        }
    }

    rune_core::tls::thread_local! {
        static HOST: RefCell<OhosHostState> = RefCell::new(OhosHostState::default());
    }

    /// Invokes the user `entry` function once on the current thread. Safe for C++ callers:
    /// catches panics and returns `0` on success, `1` when already called, or `-4` on panic.
    #[doc(hidden)]
    pub fn start_registered_entry(entry: fn()) -> i32 {
        install_panic_hook();
        catch_unwind(AssertUnwindSafe(|| {
            if ENTRY_RAN.swap(true, Ordering::AcqRel) {
                return ALREADY_STARTED;
            }
            crate::ensure_el_hooks();
            ensure_target_host_hooks();
            if let Err(err) = catch_unwind(AssertUnwindSafe(entry)) {
                ENTRY_RAN.store(false, Ordering::Release);
                eprintln!("rune: OpenHarmony app entry panicked: {err:?}");
                return ERR_PANIC;
            }
            OK
        }))
        .unwrap_or(ERR_PANIC)
    }

    /// Registers the OHOS callbacks in `platform::target_hooks`. Idempotent.
    pub(crate) fn ensure_target_host_hooks() {
        crate::platform::target_hooks::ohos::register_ohos_open_url(
            crate::platform::ohos_ext::links::open_external_url,
        );
        crate::platform::target_hooks::register(crate::platform::target_hooks::TargetHostHooks {
            ohos_run_windows: run_windows,
        });
    }

    /// Installs the primary window spec from `App::run` / `App::run_windows` into the UI-thread
    /// host slot and returns immediately; `OHNativeWindow` callbacks attach and drive it.
    pub fn run_windows(
        factory: Box<dyn FnOnce(&[Display]) -> Vec<AnyWindowSpec>>,
        inspect_endpoint: Option<String>,
    ) -> Result<(), String> {
        let display = Display {
            id: None,
            name: Some("OpenHarmony".into()),
            position: (0, 0),
            size: (1080, 2400),
            scale: 1.0,
            primary: true,
        };
        let specs = factory(&[display]);
        let mut specs = specs.into_iter();
        let first = specs
            .next()
            .ok_or_else(|| "the app created no windows".to_owned())?;
        let extra = specs.count();
        let erased = first.into_ohos_spec()?;
        HOST.with(|slot| {
            let mut state = slot.borrow_mut();
            state.spec = Some(erased);
        });
        if inspect_endpoint.is_some() {
            eprintln!("rune: OpenHarmony host does not bind an inspect socket endpoint yet");
        }
        if extra > 0 {
            eprintln!(
                "rune: OpenHarmony host renders one window at a time; {extra} extra window spec(s) stored but inactive"
            );
        }
        Ok(())
    }

    fn waker() -> Waker {
        // Input, timers and async work wake the host through the bridge's thread-safe wake
        // hook (`uv_async_send`); idle windows draw nothing until woken.
        Arc::new(|| {
            let cb = WAKE_CB.load(Ordering::Acquire);
            if cb != 0 {
                // SAFETY: registered from C++ as an `extern "C" fn()` address.
                let f: extern "C" fn() = unsafe { std::mem::transmute(cb) };
                f();
            }
        })
    }

    fn system_dark() -> bool {
        DARK_MODE.load(Ordering::Relaxed) != 0
    }

    fn create_host_for_surface(
        state: &mut OhosHostState,
        window: *mut c_void,
        viewport: (f32, f32),
        scale: f32,
    ) -> Result<(), i32> {
        let Some(spec) = state.spec.take() else {
            log_error("surface created before an app window spec was registered");
            return Err(ERR_NO_SPEC);
        };
        // SAFETY: `window` is the non-null `OHNativeWindow *` from `OnSurfaceCreated` on the UI thread.
        match unsafe { OhosLayerHost::from_ohos_window(spec, window, viewport, scale, system_dark(), waker()) } {
            Ok(mut host) => {
                host.set_shared_visible(true);
                state.host = Some(host);
                state.native_window = window;
                Ok(())
            }
            Err((spec, err)) => {
                // Keep the spec so a later surface create/change retry can succeed.
                state.spec = Some(spec);
                state.native_window = ptr::null_mut();
                log_error(&format!("failed to create OpenHarmony layer host: {err}"));
                Err(ERR_HOST_CREATE)
            }
        }
    }

    fn surface_created_impl(
        window: *mut c_void,
        width_px: i32,
        height_px: i32,
        scale: f64,
    ) -> i32 {
        if window.is_null() {
            return ERR_NULL_WINDOW;
        }
        install_panic_hook();
        crate::ensure_el_hooks();
        ensure_target_host_hooks();
        let (viewport, sf) = logical_viewport(width_px, height_px, scale);
        HOST.with(|slot| {
            let Ok(mut state) = slot.try_borrow_mut() else {
                return ERR_BUSY;
            };
            state.viewport = viewport;
            state.scale = sf;
            let same_window = state.native_window == window;
            if state.host.is_none() {
                if let Err(code) = create_host_for_surface(&mut state, window, viewport, sf) {
                    return code;
                }
                return OK;
            }
            let needs_attach = state
                .host
                .as_ref()
                .is_none_or(|host| !host.has_surface() || !same_window || host.gpu_is_lost());
            if needs_attach {
                let res = state.host.as_mut().map(|host| {
                    // SAFETY: `window` is non-null and outlives the surface until `surface_destroyed`.
                    unsafe { host.attach_ohos(window, viewport, sf) }
                });
                match res {
                    Some(Ok(())) => {
                        if let Some(host) = state.host.as_mut() {
                            host.set_shared_visible(true);
                        }
                        state.native_window = window;
                    }
                    Some(Err(err)) => {
                        log_error(&format!("failed to attach OpenHarmony surface: {err}"));
                        if let Some(host) = state.host.as_mut() {
                            host.detach_surface();
                        }
                        state.native_window = ptr::null_mut();
                        return ERR_HOST_CREATE;
                    }
                    None => return ERR_HOST_CREATE,
                }
            } else if let Some(host) = state.host.as_mut() {
                host.resize(viewport, sf);
            }
            OK
        })
    }

    fn surface_changed_impl(
        window: *mut c_void,
        width_px: i32,
        height_px: i32,
        scale: f64,
    ) {
        if window.is_null() {
            return;
        }
        if HOST.with(|slot| slot.borrow().host.is_none()) {
            let _ = surface_created_impl(window, width_px, height_px, scale);
            return;
        }
        let (viewport, sf) = logical_viewport(width_px, height_px, scale);
        HOST.with(|slot| {
            let Ok(mut state) = slot.try_borrow_mut() else {
                return;
            };
            let handle_changed = state.native_window != window;
            state.viewport = viewport;
            state.scale = sf;
            let needs_attach = state
                .host
                .as_ref()
                .is_none_or(|host| !host.has_surface() || handle_changed || host.gpu_is_lost());
            if needs_attach {
                let res = state.host.as_mut().map(|host| {
                    // SAFETY: `window` is non-null and outlives the surface until `surface_destroyed`.
                    unsafe { host.attach_ohos(window, viewport, sf) }
                });
                match res {
                    Some(Ok(())) => {
                        if let Some(host) = state.host.as_mut() {
                            host.set_shared_visible(true);
                        }
                        state.native_window = window;
                    }
                    Some(Err(err)) => {
                        log_error(&format!(
                            "failed to reattach OpenHarmony surface on change: {err}"
                        ));
                        if let Some(host) = state.host.as_mut() {
                            host.detach_surface();
                        }
                        state.native_window = ptr::null_mut();
                    }
                    None => {}
                }
            } else if let Some(host) = state.host.as_mut() {
                host.resize(viewport, sf);
            }
        });
    }

    /// # Safety
    /// Must be called from the ArkTS/NAPI C++ bridge on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_surface_created(
        window: *mut c_void,
        width_px: i32,
        height_px: i32,
        scale: f64,
    ) -> i32 {
        catch_unwind(AssertUnwindSafe(|| {
            surface_created_impl(window, width_px, height_px, scale)
        }))
        .unwrap_or(ERR_PANIC)
    }

    /// # Safety
    /// Must be called from the ArkTS/NAPI C++ bridge on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_surface_changed(
        window: *mut c_void,
        width_px: i32,
        height_px: i32,
        scale: f64,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            surface_changed_impl(window, width_px, height_px, scale);
        }));
    }

    /// # Safety
    /// Must be called before `OHNativeWindow` is destroyed/released on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_surface_destroyed(window: *mut c_void) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    if state.native_window == window || window.is_null() {
                        if let Some(host) = state.host.as_mut() {
                            host.detach_surface();
                            host.set_shared_visible(false);
                        }
                        state.native_window = ptr::null_mut();
                        state.ime_state = ohos_ime::State::default();
                        state.focused_index = None;
                        state.last_animating = false;
                        state.last_wake_after_secs = None;
                    }
                }
            });
        }));
    }

    /// # Safety
    /// Must be called from the bridge's vsync callback on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_frame(timestamp_ns: i64) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    let at = state.frame_clock.instant_for(timestamp_ns);
                    let nw = state.native_window;
                    let vp = state.viewport;
                    let sc = state.scale;
                    let next = {
                        if let Some(host) = state.host.as_mut() {
                            if host.gpu_is_lost() {
                                let recovered = !nw.is_null() && unsafe { host.recover_ohos_gpu(nw, vp, sc) }.is_ok();
                                if !recovered {
                                    host.detach_surface();
                                    None
                                } else if host.has_surface() {
                                    let f = host.frame_at(at);
                                    Some((f.animating, f.wake_after_secs))
                                } else {
                                    None
                                }
                            } else if host.has_surface() {
                                let f = host.frame_at(at);
                                Some((f.animating, f.wake_after_secs))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    };
                    match next {
                        Some((animating, wake)) => {
                            state.last_animating = animating;
                            state.last_wake_after_secs = wake;
                        }
                        None => {
                            state.last_animating = false;
                            state.last_wake_after_secs = None;
                        }
                    }
                }
            });
        }));
    }

    /// # Safety
    /// Must be called on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_touch(action: i32, pointer_id: u64, x: f32, y: f32) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let Some(phase) = touch_phase_for_action(action) else {
                return;
            };
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    let time = state.started_at.elapsed().as_secs_f64();
                    if let Some(host) = state.host.as_mut() {
                        host.touch(pointer_id, phase, x, y, time);
                    }
                }
            });
        }));
    }

    pub(crate) fn with_host<R>(
        f: impl FnOnce(&mut crate::platform::embed::OhosLayerHost) -> R,
    ) -> Option<R> {
        HOST.with(|slot| {
            let mut state = slot.try_borrow_mut().ok()?;
            state.host.as_mut().map(f)
        })
    }

    pub(crate) fn wake_now() {
        waker()();
    }

    unsafe fn copy_utf8(utf8: *const c_char, len: usize) -> Option<String> {
        if utf8.is_null() {
            return None;
        }
        if len == 0 {
            return Some(String::new());
        }
        // SAFETY: caller guarantees `utf8` points to `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(utf8.cast::<u8>(), len) };
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    #[cfg(feature = "text-edit")]
    fn apply_ime_event(state: &mut OhosHostState, event: ImeEvent) {
        if state.host.is_none() {
            return;
        }
        let secure = state
            .host
            .as_ref()
            .and_then(|h| h.rt_core())
            .and_then(|rt| rt.focused_editable_input())
            .is_some_and(|(_, _, secure)| secure);
        if secure {
            // Password fields do not compose inline: commit text via `Key::Text` and
            // keep `TextEdit`'s composition state closed (matches Android `web_secure`).
            // Soft-keyboard Backspace/Delete/Enter still reach the field as key events.
            state.ime_state = ohos_ime::State::default();
            match event {
                ImeEvent::Commit(text) if !text.is_empty() => {
                    if let Some(host) = state.host.as_mut() {
                        let committed = host.with_rt_core_mut(|rt| rt.commit_secure_text(text.clone())).unwrap_or(false);
                        if !committed {
                            // `focused_ime_is_secure()` (e.g. a `.secure()` ancestor or `i.secure`)
                            // can be true while `TextEdit::is_secure()` is false; deliver `Key::Text` directly.
                            host.key(crate::KeyEvent::from(crate::Key::Text(text)));
                        }
                    }
                }
                ev @ (ImeEvent::DeleteSurroundingText { .. } | ImeEvent::EnterKey) => {
                    let mut idle = ohos_ime::State::default();
                    let effects = ohos_ime::step(&mut idle, ev);
                    if let Some(host) = state.host.as_mut() {
                        for action in effects {
                            if let ImeAction::Key(key) = action {
                                host.key(key);
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let effects = ohos_ime::step(&mut state.ime_state, event);
        if let Some(host) = state.host.as_mut() {
            for action in effects {
                match action {
                    ImeAction::Ime(ev) => host.ime(ev),
                    ImeAction::Key(ev) => host.key(ev),
                }
            }
        }
    }

    #[cfg(not(feature = "text-edit"))]
    fn apply_ime_event(state: &mut OhosHostState, event: ImeEvent) {
        let effects = ohos_ime::step(&mut state.ime_state, event);
        if let Some(host) = state.host.as_mut() {
            for action in effects {
                match action {
                    ImeAction::Ime(ev) => host.ime(ev),
                    ImeAction::Key(ev) => host.key(ev),
                }
            }
        }
    }

    fn copy_cstr(ptr: *const c_char) -> Option<std::path::PathBuf> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: caller guarantees `ptr` is a NUL-terminated C string (or null, handled above).
        let s = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        Some(std::path::PathBuf::from(s))
    }

    /// Registers HarmonyOS sandbox directories (preferencesDir/config, filesDir/data, cacheDir/cache)
    /// before the app entry runs. Null pointers leave that slot unchanged/absent; an all-null call clears.
    ///
    /// # Safety
    /// Non-null pointers must be valid NUL-terminated C strings on the current thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_set_app_dirs(
        config_dir: *const c_char,
        data_dir: *const c_char,
        cache_dir: *const c_char,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            rune_core::dirs::set_ohos_app_dirs(
                copy_cstr(config_dir),
                copy_cstr(data_dir),
                copy_cstr(cache_dir),
            );
        }));
    }

    /// Commits `utf8` text through the shared OHOS IME composition state machine.
    ///
    /// # Safety
    /// `utf8` must point to `len` readable bytes (or be null, which is ignored) and the call must
    /// run on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_ime_commit_text(utf8: *const c_char, len: usize) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: pointer contract; `copy_utf8` checks null and len.
            let Some(text) = (unsafe { copy_utf8(utf8, len) }) else {
                return;
            };
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::Commit(text));
                }
            });
        }));
    }

    /// Updates the active preedit (composition) preview text; empty text ends/clears preedit.
    ///
    /// # Safety
    /// As [`rune_ohos_ime_commit_text`].
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_ime_composing_text(utf8: *const c_char, len: usize) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: as above.
            let Some(text) = (unsafe { copy_utf8(utf8, len) }) else {
                return;
            };
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::Preedit { text, cursor: None });
                }
            });
        }));
    }

    /// Commits the active composition preview (HarmonyOS `finishTextPreview` equivalent).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_finish() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::FinishComposing);
                }
            });
        }));
    }

    /// Discards the active composition preview without committing (`Cancel` / session end).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_cancel() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::Cancel);
                }
            });
        }));
    }

    /// Deletes `before_chars` / `after_chars` Backspace/Delete steps around the caret (or in
    /// secure fields via soft-keyboard Backspace/Delete key delivery).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_delete(before_chars: i32, after_chars: i32) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(
                        &mut state,
                        ImeEvent::DeleteSurroundingText { before: before_chars, after: after_chars },
                    );
                }
            });
        }));
    }

    /// Updates preedit text with an explicit UTF-8 byte cursor/selection range inside `text`.
    /// Negative cursor bounds fall back to an unspecified cursor.
    ///
    /// # Safety
    /// `utf8` must point to `len` readable bytes and the call must run on the ArkUI UI thread.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_ime_preedit(
        utf8: *const c_char,
        len: usize,
        cursor_start: i32,
        cursor_end: i32,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: pointer contract; `copy_utf8` checks null and len.
            let Some(text) = (unsafe { copy_utf8(utf8, len) }) else {
                return;
            };
            let cursor = if cursor_start >= 0 && cursor_end >= 0 {
                Some((cursor_start as usize, cursor_end as usize))
            } else {
                None
            };
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::Preedit { text, cursor });
                }
            });
        }));
    }

    /// Sends an Enter key (or finishes active preedit while composing) to the focused field.
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_enter() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    apply_ime_event(&mut state, ImeEvent::EnterKey);
                }
            });
        }));
    }

    /// Moves the caret one step (`direction`: 1=up, 2=down, 3=left, 4=right per NDK Direction).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_move_cursor(direction: i32) {
        let key = match direction {
            1 => crate::Key::Up,
            2 => crate::Key::Down,
            3 => crate::Key::Left,
            4 => crate::Key::Right,
            _ => return,
        };
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut()
                    && let Some(host) = state.host.as_mut()
                {
                    host.key(crate::KeyEvent::from(key));
                }
            });
        }));
    }

    /// Sets the focused field's selection to document UTF-8 byte range `[start_byte, end_byte)`
    /// (clamped to character boundaries and text length).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_select(start_byte: i32, end_byte: i32) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                let Ok(mut state) = slot.try_borrow_mut() else {
                    return;
                };
                let Some(host) = state.host.as_mut() else {
                    return;
                };
                let a = start_byte.max(0) as usize;
                let b = end_byte.max(0) as usize;
                host.ime(Ime::Select(a.min(b)..a.max(b)));
            });
        }));
    }

    /// Selects the entire text of the focused field (IME `SELECT_ALL` extend action).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_ime_select_all() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                let Ok(mut state) = slot.try_borrow_mut() else {
                    return;
                };
                let Some(host) = state.host.as_mut() else {
                    return;
                };
                #[cfg(feature = "text-edit")]
                let len = host
                    .with_rt_core_mut(|rt| rt.focused_input().map(|i| i.edit.text.len()))
                    .flatten();
                #[cfg(not(feature = "text-edit"))]
                let len: Option<usize> = None;
                if let Some(len) = len {
                    host.ime(Ime::Select(0..len));
                }
            });
        }));
    }

    /// Samples the focused field's soft-keyboard state into `out` on the ArkUI UI thread and
    /// reconciles host IME composition tracking with runtime focus/reset changes.
    ///
    /// # Safety
    /// `out` must point to writable `OhosImeSnapshot` storage (matching C `RuneOhosImeSnapshot`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_ime_poll(out: *mut OhosImeSnapshot) {
        if out.is_null() {
            return;
        }
        // SAFETY: caller guarantees `out` is valid writable storage for this call.
        let out = unsafe { &mut *out };
        out.wants_keyboard = 0;
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                let Ok(mut state) = slot.try_borrow_mut() else {
                    return;
                };
                let scale = state.scale;
                let mut focus_idx = None;
                let mut composing = false;
                if let Some(host) = state.host.as_mut() {
                    host.with_rt_core_mut(|rt| {
                        fill_snapshot(rt, scale, out);
                        focus_idx = rt.focused_index();
                        composing = rt.has_visible_or_queued_ime_composition();
                    });
                }
                if out.wants_keyboard == 0
                    || out.reset != 0
                    || state.focused_index != focus_idx
                    || (state.ime_state.is_composing() && !composing)
                {
                    state.ime_state = ohos_ime::State::default();
                }
                state.focused_index = focus_idx;
            });
        }));
    }

    /// Registers the C bridge's thread-safe `extern "C" fn()` wake callback (`0` clears it).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_set_wake_callback(cb: usize) {
        WAKE_CB.store(cb, Ordering::Release);
    }

    /// Sets the OS appearance (`dark != 0` for dark, `0` for light) from ArkTS `colorMode`, applying
    /// it to the running host immediately when present.
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_set_dark_mode(dark: i32) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let is_dark = dark != 0;
            DARK_MODE.store(if is_dark { 1 } else { 0 }, Ordering::Release);
            HOST.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut()
                    && let Some(host) = state.host.as_mut()
                {
                    host.set_system_dark(is_dark);
                }
            });
        }));
    }

    /// Returns the frame delay policy after the last `rune_ohos_frame`: `0` next vsync,
    /// `> 0` timer delay in ms, `-1` idle (no further frames until woken).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_next_frame_delay_ms() -> i64 {
        catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                let state = slot.borrow();
                next_frame_delay_ms(state.last_animating, state.last_wake_after_secs)
            })
        }))
        .unwrap_or(0)
    }

    /// Sets the bottom software-keyboard overlap in logical points (`Cx::keyboard_inset`).
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_set_keyboard_inset(points_vp: f32) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOST.with(|slot| {
                let Ok(mut state) = slot.try_borrow_mut() else {
                    return;
                };
                let Some(host) = state.host.as_mut() else {
                    return;
                };
                host.with_rt_core_mut(|rt| {
                    rt.set_keyboard_inset(points_vp.max(0.0));
                });
            });
        }));
    }
}

#[cfg(target_env = "ohos")]
pub(crate) use imp::{wake_now as wake_ohos_host_now, with_host as with_ohos_host};

#[cfg(target_env = "ohos")]
pub(crate) use imp::ensure_target_host_hooks;
#[cfg(target_env = "ohos")]
pub use imp::{
    run_windows, rune_ohos_frame, rune_ohos_ime_cancel, rune_ohos_ime_commit_text,
    rune_ohos_ime_composing_text, rune_ohos_ime_delete, rune_ohos_ime_enter, rune_ohos_ime_finish,
    rune_ohos_ime_move_cursor, rune_ohos_ime_poll, rune_ohos_ime_preedit, rune_ohos_ime_select,
    rune_ohos_ime_select_all, rune_ohos_next_frame_delay_ms, rune_ohos_set_app_dirs,
    rune_ohos_set_dark_mode, rune_ohos_set_keyboard_inset, rune_ohos_set_wake_callback,
    rune_ohos_surface_changed, rune_ohos_surface_created, rune_ohos_surface_destroyed,
    rune_ohos_touch, start_registered_entry,
};

#[cfg(test)]
#[path = "ohos_tests.rs"]
mod tests;
