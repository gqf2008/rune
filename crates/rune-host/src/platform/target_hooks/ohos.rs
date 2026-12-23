//! Non-generic OpenHarmony runtime erasure boundary decoupling `window/spec/erased.rs` from
//! `platform::ohos` (which builds and drives the concrete GPU surface host around this trait).

use std::sync::{Arc, Mutex};

use crate::app::{App, OnWindow, Shared, runtime_for_configured};
use crate::compose::Compositor;
use crate::frame::compositor::{self, CompositorArgs};
use crate::platform::target_hooks::MobileIncomingSinks;
use crate::runtime::{AppDriver, Env, Runtime, RuntimeCore, Waker};
use crate::window::{WakeEvent, WindowHandle};
use crate::windows::WindowSpec;
use crate::{ColorScheme, Ime, KeyEvent, TouchPhase, WideColorBlend, WideColorDepth};

/// Non-generic runtime, compositor, and input surface needed by `platform::ohos` to drive an
/// embedded GPU layer host without knowing the app's state type `S`.
#[doc(hidden)]
pub trait OhosRuntimeTarget {
    /// Builds `Runtime<S>` from the stored `App<S>` on first surface creation. Idempotent.
    fn start_runtime(&mut self, viewport: (f32, f32), env: Env, wake: Waker) -> Result<(), String>;
    fn is_started(&self) -> bool;
    fn core(&self) -> Option<&RuntimeCore>;
    fn core_mut(&mut self) -> Option<&mut RuntimeCore>;
    fn with_driver(&mut self, f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn AppDriver));
    /// Calls `f` with `RuntimeCore` and a compositor GPU-release callback without aliasing `self`.
    fn with_core_and_release_gpu(
        &mut self,
        f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn FnMut()),
    );
    fn has_compositor(&self) -> bool;
    fn compositor_animating(&self) -> bool;
    fn release_compositor_gpu(&mut self);
    fn render_compositor(&mut self, args: CompositorArgs<'_>) -> bool;
    fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32, time: f64);
    fn key(&mut self, ev: KeyEvent);
    fn ime(&mut self, ev: Ime);
    /// Connects `Shared` (AppHandle wake/updates) and binds the `WindowHandle` callback to `wake`.
    fn shared_connect(&mut self, _wake: Waker) {}
    /// Fires `on_created` / `on_window` once the window and runtime exist. Idempotent.
    fn announce_created(&mut self) {}
    /// Fires `on_ready` after the first presented frame. Idempotent.
    fn notify_frame_presented(&mut self) {}
    /// Drains queued `AppHandle` updates, app/window `set_color_scheme` requests and `WindowHandle`
    /// events, applying them to the runtime and refreshing `env.system_dark`. Returns `true` when
    /// state changed so the host draws.
    fn drain_host_requests(&mut self, _system_dark: bool) -> bool { false }
    fn set_shared_visible(&mut self, _visible: bool) {}
    /// Builds type-erased incoming link/file sinks from the pending `App` before `start_runtime` consumes it.
    fn take_mobile_incoming_sinks(
        &mut self,
    ) -> Option<crate::platform::target_hooks::MobileIncomingSinks> {
        None
    }
}

/// Type-erased primary `WindowSpec` ready for `platform::ohos` to attach to an `OHNativeWindow *`.
#[doc(hidden)]
pub struct ErasedOhosSpec {
    #[doc(hidden)] pub key: String,
    #[doc(hidden)] pub color_scheme: ColorScheme,
    #[doc(hidden)] pub transparent: bool,
    #[doc(hidden)] pub wide_color: bool,
    #[doc(hidden)] pub wide_color_blend: WideColorBlend,
    #[doc(hidden)] pub wide_color_depth: WideColorDepth,
    #[doc(hidden)] pub frame_latency: Option<u32>,
    #[doc(hidden)] pub runtime: Box<dyn OhosRuntimeTarget>,
}

impl ErasedOhosSpec {
    #[doc(hidden)]
    pub fn from_spec<S: 'static>(spec: WindowSpec<S>) -> Self {
        let WindowSpec { mut app, options, key, on_created } = spec;
        let color_scheme = app.color_scheme;
        let transparent = options.transparent || app.window_options.transparent;
        let wide_color = app.wide_color;
        let wide_color_blend = app.wide_color_blend;
        let wide_color_depth = app.wide_color_depth;
        let frame_latency = app.frame_latency;
        let compositor = app.compositor.take();
        let on_window = app.on_window.take();
        let on_ready = app.on_ready.take();
        let handle = WindowHandle::new(&key);
        let runtime = Box::new(TypedOhosRuntime {
            pending: Some(app),
            rt: None,
            compositor,
            shared: None,
            handle,
            handle_events: Arc::new(Mutex::new(Vec::new())),
            handle_bound: false,
            on_created,
            on_window,
            on_ready,
            announced: false,
            ready_notified: false,
            incoming_taken: false,
        });
        Self {
            key,
            color_scheme,
            transparent,
            wide_color,
            wide_color_blend,
            wide_color_depth,
            frame_latency,
            runtime,
        }
    }
}

struct TypedOhosRuntime<S: 'static> {
    pending: Option<App<S>>,
    rt: Option<Box<Runtime<S>>>,
    compositor: Option<Box<dyn Compositor<S>>>,
    shared: Option<Arc<Shared<S>>>,
    handle: WindowHandle,
    handle_events: Arc<Mutex<Vec<WakeEvent>>>,
    handle_bound: bool,
    on_created: Option<Box<dyn FnOnce(WindowHandle)>>,
    on_window: Option<OnWindow>,
    on_ready: Option<OnWindow>,
    announced: bool,
    ready_notified: bool,
    incoming_taken: bool,
}

impl<S: 'static> OhosRuntimeTarget for TypedOhosRuntime<S> {
    fn start_runtime(&mut self, viewport: (f32, f32), env: Env, wake: Waker) -> Result<(), String> {
        if self.rt.is_some() {
            return Ok(());
        }
        let Some(app) = self.pending.take() else {
            return Err("OHOS app was already taken".into());
        };
        let (spec, state, shared, runtime_config) = app.try_into_parts(None)?;
        let mut rt = runtime_for_configured(&spec, state, viewport, env, wake, Some(runtime_config));
        if self.compositor.is_some() {
            crate::gpu::register_wgsl_compiler();
            rt.track_marks = true;
        }
        self.shared = Some(shared);
        self.rt = Some(rt);
        Ok(())
    }

    fn is_started(&self) -> bool { self.rt.is_some() }

    fn core(&self) -> Option<&RuntimeCore> { self.rt.as_ref().map(|rt| rt.core()) }

    fn core_mut(&mut self) -> Option<&mut RuntimeCore> {
        self.rt.as_mut().map(|rt| rt.core_mut())
    }

    fn with_driver(&mut self, f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn AppDriver)) {
        if let Some(rt) = &mut self.rt {
            let (core, mut app) = rt.split_mut();
            f(core, &mut app);
        }
    }

    fn with_core_and_release_gpu(
        &mut self,
        f: &mut dyn FnMut(&mut RuntimeCore, &mut dyn FnMut()),
    ) {
        if let Some(rt) = &mut self.rt {
            let comp = &mut self.compositor;
            let mut release = || {
                if let Some(c) = comp.as_mut() {
                    c.release_gpu();
                }
            };
            f(rt.core_mut(), &mut release);
        }
    }

    fn has_compositor(&self) -> bool { self.compositor.is_some() }

    fn compositor_animating(&self) -> bool {
        self.compositor.as_ref().is_some_and(|c| c.animating())
            || self.core().is_some_and(|c| c.frame.compositor_redraw_requested())
    }

    fn release_compositor_gpu(&mut self) {
        if let Some(c) = self.compositor.as_mut() {
            c.release_gpu();
        }
    }

    fn render_compositor(&mut self, args: CompositorArgs<'_>) -> bool {
        let Some(rt) = self.rt.as_deref_mut() else {
            return false;
        };
        compositor::render(self.compositor.as_deref_mut(), rt, args)
    }

    fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32, time: f64) {
        if let Some(rt) = self.rt.as_deref_mut() {
            rt.touch(id, phase, x, y, time);
        }
    }

    fn key(&mut self, ev: KeyEvent) {
        if let Some(rt) = self.rt.as_deref_mut() {
            rt.key(ev);
        }
    }

    fn ime(&mut self, ev: Ime) {
        if let Some(rt) = self.rt.as_deref_mut() {
            rt.ime(ev);
        }
    }

    fn shared_connect(&mut self, wake: Waker) {
        if let Some(shared) = &self.shared {
            shared.connect(wake.clone());
        }
        if !self.handle_bound {
            self.handle_bound = true;
            let events = Arc::clone(&self.handle_events);
            self.handle.bind_callback(
                Arc::new(move |ev| {
                    events.lock().unwrap_or_else(|e| e.into_inner()).push(ev);
                    wake();
                }),
                0,
            );
        }
    }

    fn announce_created(&mut self) {
        if self.announced {
            return;
        }
        self.announced = true;
        if let Some(created) = self.on_created.take() {
            created(self.handle.clone());
        }
        if let Some(on_window) = self.on_window.as_mut() {
            on_window(&self.handle);
        }
    }

    fn notify_frame_presented(&mut self) {
        self.announce_created();
        if !self.ready_notified {
            self.ready_notified = true;
            self.handle.set_ready(true);
            if let Some(on_ready) = self.on_ready.as_mut() {
                on_ready(&self.handle);
            }
        }
    }

    fn drain_host_requests(&mut self, system_dark: bool) -> bool {
        let mut updated = false;
        if let Some(shared) = &self.shared {
            #[cfg(not(target_arch = "wasm32"))]
            let (b_woken, b_scheme) = if let Some(rt) = self.rt.as_deref_mut() {
                let mut batch = shared.drain_window(rt, |changed| { updated |= changed; });
                (batch.woken, batch.color_scheme.take())
            } else {
                let mut batch = shared.core.take_window();
                (batch.woken, batch.color_scheme.take())
            };
            #[cfg(target_arch = "wasm32")]
            let (b_woken, b_scheme) = {
                let mut batch = shared.core.take_window();
                (batch.woken, batch.color_scheme.take())
            };
            updated |= b_woken;
            if let Some(scheme) = b_scheme {
                crate::window::set_app_color_scheme_state(scheme);
                updated = true;
            }
        }

        let events = std::mem::take(&mut *self.handle_events.lock().unwrap_or_else(|e| e.into_inner()));
        let mut window_scheme = None;
        #[cfg(not(target_arch = "wasm32"))]
        for ev in events {
            if let crate::window::WakeEvent::ColorScheme(_, scheme) = ev {
                window_scheme = Some(scheme);
            }
        }
        #[cfg(target_arch = "wasm32")]
        drop(events);
        if let Some(core) = self.core_mut() {
            let tx_scheme = core.host.window_color_scheme.take();
            if let Some(scheme) = window_scheme.or(tx_scheme) {
                core.set_color_scheme(scheme);
                updated = true;
            }
            let dark = core.effective_color_scheme().is_dark(system_dark);
            core.set_system_dark(dark);
        }
        updated
    }

    fn set_shared_visible(&mut self, visible: bool) {
        if let Some(shared) = &self.shared {
            shared.set_visible(visible);
        }
    }

    fn take_mobile_incoming_sinks(
        &mut self,
    ) -> Option<crate::platform::target_hooks::MobileIncomingSinks> {
        if self.incoming_taken {
            return None;
        }
        self.incoming_taken = true;
        self.pending.as_ref().map(MobileIncomingSinks::from_app)
    }
}

static OHOS_OPEN_URL: std::sync::OnceLock<fn(&str) -> Result<(), String>> =
    std::sync::OnceLock::new();

/// Registers the OpenHarmony system URL opener (first registration wins).
#[doc(hidden)]
pub fn register_ohos_open_url(f: fn(&str) -> Result<(), String>) {
    OHOS_OPEN_URL.get_or_init(|| f);
}

/// Opens `url` with an external app on OpenHarmony via the registered host bridge.
#[doc(hidden)]
pub fn ohos_open_url(url: &str) -> Result<(), String> {
    OHOS_OPEN_URL.get().map_or_else(
        || Err("OpenHarmony URL bridge is not registered".into()),
        |f| f(url),
    )
}
