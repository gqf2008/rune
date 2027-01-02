//! Non-generic OpenHarmony layer host pairing a [`LayerHostCore`] with a type-erased
//! [`OhosRuntimeTarget`] so `platform::ohos` can host an erased `AnyWindowSpec` directly.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use crate::frame::clock::FrameClock;
use crate::frame::compositor::CompositorArgs;
use crate::frame::host_step::Acquire;
use crate::platform::embed_frame::{self, EmbedSurface, EmbedSurfaceHealth};
use crate::platform::ohos_ext::{haptics, input, picker};
use crate::platform::target_hooks::OhosRuntimeTarget;
use crate::raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use crate::render::Gpu;
use crate::runtime::{AppDriver, Env, RuntimeCore, Waker};
use crate::time::Instant;
use crate::window::Missed;
use crate::{Ime, KeyEvent, TouchPhase};

use super::{EmbedFrame, LayerHostCore, PreparedEmbedFrame};

static OHOS_SHARED_GPU: Mutex<Option<Arc<Gpu>>> = Mutex::new(None);

fn ohos_raw_handles(
    native_window: *mut c_void,
) -> Result<(RawDisplayHandle, RawWindowHandle), String> {
    use crate::raw_window_handle::{OhosDisplayHandle, OhosNdkWindowHandle};
    let window = NonNull::new(native_window).ok_or_else(|| "null OHNativeWindow pointer".to_owned())?;
    Ok((
        RawDisplayHandle::Ohos(OhosDisplayHandle::new()),
        RawWindowHandle::OhosNdk(OhosNdkWindowHandle::new(window)),
    ))
}

/// # Safety
/// `native_window` must name a live `OHNativeWindow` outliving the returned surface and the call
/// must run on the ArkUI UI thread.
unsafe fn create_ohos_surface(
    instance: &rune_gpu::Instance,
    native_window: *mut c_void,
) -> Result<rune_gpu::Surface<'static>, String> {
    let (display, window) = ohos_raw_handles(native_window)?;
    super::desktop::validate_desktop_handles(display, window)?;
    let target = rune_gpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(display),
        raw_window_handle: window,
    };
    // SAFETY: caller guarantees `(display, window)` name a live native window outliving the surface.
    unsafe { instance.create_surface_unsafe(target) }
        .map_err(|e| format!("create_surface_unsafe(OHOS): {e}"))
}

/// # Safety
/// As [`create_ohos_surface`].
unsafe fn ohos_gpu_and_surface(
    native_window: *mut c_void,
) -> Result<(Arc<Gpu>, rune_gpu::Surface<'static>), String> {
    let (display, window) = ohos_raw_handles(native_window)?;
    super::desktop::validate_desktop_handles(display, window)?;
    super::desktop::acquire_or_create_gpu(
        &OHOS_SHARED_GPU,
        |gpu| gpu.is_lost(),
        |gpu| {
            // SAFETY: caller guarantees `native_window` outlives the surface.
            unsafe { create_ohos_surface(&gpu.instance, native_window) }
        },
        |gpu, surface| gpu.adapter.is_surface_supported(surface),
        || {
            let instance = Gpu::instance();
            // SAFETY: caller guarantees `native_window` outlives the surface.
            let surface = unsafe { create_ohos_surface(&instance, native_window) }?;
            let gpu = Arc::new(Gpu::try_new(instance, Some(&surface))?);
            Ok((gpu, surface))
        },
    )
}

fn run_with_release<R>(
    rt: &mut dyn OhosRuntimeTarget,
    f: impl FnOnce(&mut RuntimeCore, &mut dyn FnMut()) -> R,
) -> Option<R> {
    let mut f = Some(f);
    let mut out = None;
    rt.with_core_and_release_gpu(&mut |core, release| {
        if let Some(call) = f.take() {
            out = Some(call(core, release));
        }
    });
    out
}

/// Type-erased counterpart of `LayerHost<S>` driving `LayerHostCore` on OpenHarmony.
pub(crate) struct OhosLayerHost {
    core: Box<LayerHostCore>,
    rt: Box<dyn OhosRuntimeTarget>,
    frame_capture: crate::frame::capture::CaptureClient,
    observability: crate::frame::stage::HostObservability,
    stage_seq: u64,
    system_dark: bool,
    clipboard: crate::clipboard::Client,
    _incoming: Option<crate::open_url::incoming::Listeners>,
    incoming_settled: bool,
    key_tracker: input::KeyTracker,
    last_network_gen: u64,
}

impl OhosLayerHost {
    /// Creates the Vulkan/GPU surface for `native_window`, initializes `spec.runtime`'s typed
    /// `Runtime<S>` and returns the host ready for frames. Returns `spec` back in `Err` so a
    /// transient surface/GPU failure can be retried by the caller.
    ///
    /// # Safety
    /// `native_window` must be a valid `OHNativeWindow *` that outlives the attached surface
    /// (call [`Self::detach_surface`] before returning from `OnSurfaceDestroyed`) and every call
    /// must run on the ArkUI UI thread.
    pub(crate) unsafe fn from_ohos_window(
        spec: crate::platform::target_hooks::ErasedOhosSpec,
        native_window: *mut c_void,
        viewport: (f32, f32),
        scale: f32,
        dark: bool,
        wake: Waker,
    ) -> Result<Self, (crate::platform::target_hooks::ErasedOhosSpec, String)> {
        use crate::platform::target_hooks::ErasedOhosSpec;
        let transparent = spec.transparent;
        // SAFETY: caller upholds `native_window` lifetime and thread contract.
        // These two steps borrow only `Copy` fields of `spec`, so on failure `spec` is returned intact.
        let (gpu, surface) = match unsafe { ohos_gpu_and_surface(native_window) } {
            Ok(pair) => pair,
            Err(err) => return Err((spec, err)),
        };
        let (mut core, size, eff_scale, now) = match LayerHostCore::from_gpu_and_surface(
            gpu,
            surface,
            viewport,
            scale,
            spec.wide_color,
            spec.wide_color_blend,
            spec.wide_color_depth,
            transparent,
            spec.frame_latency,
            rune_gpu::Features::empty(),
        ) {
            Ok(built) => built,
            Err(err) => return Err((spec, String::from(err))),
        };
        let ErasedOhosSpec {
            key,
            color_scheme,
            transparent,
            wide_color,
            wide_color_blend,
            wide_color_depth,
            frame_latency,
            runtime,
        } = spec;
        let mut rt = runtime;
        let incoming_sinks = rt.take_mobile_incoming_sinks();
        let eff_dark = color_scheme.effective_dark(crate::ColorScheme::System, dark);
        if let Err(err) = rt.start_runtime(size, Env::new(eff_dark, eff_scale), wake.clone()) {
            return Err((
                ErasedOhosSpec { key, color_scheme, transparent, wide_color, wide_color_blend, wide_color_depth, frame_latency, runtime: rt },
                err,
            ));
        }
        let Some(core_rt) = rt.core_mut() else {
            return Err((
                ErasedOhosSpec { key, color_scheme, transparent, wide_color, wide_color_blend, wide_color_depth, frame_latency, runtime: rt },
                "OHOS runtime failed to start".to_owned(),
            ));
        };
        core_rt.set_window_key(Some(&key));
        core_rt.set_color_scheme(color_scheme);
        core_rt.set_wide_color_depth(wide_color_depth);
        core_rt.set_system_dark(eff_dark);
        core_rt.host.file_dialogs = true;
        // Open `Tx::open_url` links through the native bridge (ArkTS `startAbility` with
        // viewData) instead of recording them as headless URL requests nobody drains.
        core_rt.host.open_urls_natively = true;
        core.configure_runtime(core_rt, now);
        crate::platform::target_hooks::ohos::register_ohos_open_url(
            crate::platform::ohos_ext::links::open_external_url,
        );
        rt.shared_connect(wake.clone());
        rt.announce_created();
        if rt.has_compositor() {
            crate::gpu::register_wgsl_compiler();
        }
        let mut frame_capture = crate::frame::capture::CaptureClient::default();
        frame_capture.connect(wake.clone());
        let mut clipboard = crate::clipboard::Client::default();
        clipboard.connect(wake);
        let incoming = incoming_sinks.map(crate::open_url::incoming::listen_mobile);
        Ok(Self {
            core,
            rt,
            frame_capture,
            observability: Default::default(),
            stage_seq: 0,
            system_dark: dark,
            clipboard,
            _incoming: incoming,
            incoming_settled: false,
            key_tracker: input::KeyTracker::default(),
            last_network_gen: 0,
        })
    }

    /// Reattaches a fresh `OHNativeWindow *` after [`Self::detach_surface`], keeping runtime state.
    ///
    /// # Safety
    /// As [`Self::from_ohos_window`].
    pub(crate) unsafe fn attach_ohos(
        &mut self,
        native_window: *mut c_void,
        viewport: (f32, f32),
        scale: f32,
    ) -> Result<(), String> {
        if self.core.gpu.is_lost() {
            // SAFETY: caller upholds the native window lifetime contract.
            return unsafe { self.recover_ohos_gpu(native_window, viewport, scale) };
        }
        let surface = unsafe { create_ohos_surface(&self.core.gpu.instance, native_window) }?;
        if !self.core.gpu.adapter.is_surface_supported(&surface) {
            return Err("OHOS GPU adapter does not support this native window surface".to_owned());
        }
        self.core.detach_surface();
        let rt_core = self
            .rt
            .core_mut()
            .ok_or_else(|| "OHOS runtime is not started".to_owned())?;
        self.core.attach_surface(
            rt_core,
            surface,
            viewport,
            scale,
            "OHOS native window has no supported wgpu surface configuration",
        )
    }

    /// Recreates the GPU device, renderer, and surface after a lost Vulkan device while keeping
    /// the app's runtime and state, invalidating device-resident GPU caches.
    ///
    /// # Safety
    /// As [`Self::from_ohos_window`].
    pub(crate) unsafe fn recover_ohos_gpu(
        &mut self,
        native_window: *mut c_void,
        viewport: (f32, f32),
        scale: f32,
    ) -> Result<(), String> {
        if native_window.is_null() {
            return Err("null OHNativeWindow for OHOS GPU recovery".to_owned());
        }
        // `ohos_gpu_and_surface` passes `gpu.is_lost()` to `acquire_or_create_gpu`, evicting the
        // lost device from `OHOS_SHARED_GPU` and building a fresh `Gpu` and surface.
        let (gpu, surface) = unsafe { ohos_gpu_and_surface(native_window) }?;
        if gpu.is_lost() {
            return Err("recreated OHOS GPU device is already lost".to_owned());
        }
        let (mut new_core, size, eff_scale, now) = LayerHostCore::from_gpu_and_surface(
            gpu,
            surface,
            viewport,
            scale,
            self.core.wide_color,
            self.core.wide_color_blend,
            self.core.wide_color_depth,
            self.core.transparent,
            self.core.frame_latency,
            self.core.requested_features,
        )
        .map_err(String::from)?;
        self.rt.release_compositor_gpu();
        {
            let Some(rt_core) = self.rt.core_mut() else {
                return Err("OHOS runtime is not started".to_owned());
            };
            new_core.configure_runtime(rt_core, now);
            rt_core.invalidate_text_atlas();
            rt_core.images.invalidate();
            rt_core.set_viewport(size, eff_scale);
        }
        std::mem::swap(&mut self.core.clock, &mut new_core.clock);
        self.core = new_core;
        Ok(())
    }

    pub(crate) fn gpu_is_lost(&self) -> bool {
        self.core.gpu.is_lost()
    }

    pub(crate) fn set_system_dark(&mut self, dark: bool) {
        self.system_dark = dark;
        if let Some(core) = self.rt.core_mut() {
            let eff = core.effective_color_scheme().is_dark(dark);
            core.set_system_dark(eff);
        }
    }

    pub(crate) fn set_shared_visible(&mut self, visible: bool) {
        if !visible {
            self.key_tracker.release_all();
        }
        self.rt.set_shared_visible(visible);
    }

    pub(crate) fn has_surface(&self) -> bool {
        self.core.surface.is_some()
    }

    pub(crate) fn detach_surface(&mut self) {
        self.core.detach_surface();
    }

    pub(crate) fn resize(&mut self, viewport: (f32, f32), scale: f32) {
        if self.core.gpu.is_lost() {
            return;
        }
        run_with_release(&mut *self.rt, |rt, release| {
            self.core.resize(rt, viewport, scale, release);
        });
    }

    pub(crate) fn frame_at(&mut self, at: Instant) -> EmbedFrame {
        if let Some(rt_core) = self.rt.core_mut() {
            self.clipboard.receive_core(rt_core);
            self.frame_capture.receive_core(rt_core);
        }
        self.rt.drain_host_requests(self.system_dark);
        if let Some((status, watch_gen)) =
            crate::platform::ohos_ext::network::pending_network_change(self.last_network_gen)
        {
            self.last_network_gen = watch_gen;
            self.rt.with_driver(
                &mut |core: &mut RuntimeCore, app: &mut dyn AppDriver| {
                    if !core.set_network_status(app, status) {
                        core.notify_network_path_change_with_driver(app);
                    }
                },
            );
        }
        if !self.has_surface() || self.core.gpu.is_lost() {
            return EmbedFrame::default();
        }
        let mut out = embed_frame::run_embed_frame_at(self, Some(at));
        // `poll`/`tx.wake_at` deadlines live in logical `rt.clock` (sum of frame `dt`s), not in
        // `wall_clock` (monotonic wall elapsed). Using wall-clock here saturated overdue logical
        // deadlines to `0.0`, which the host delay helper parked with no next frame.
        out.wake_after_secs = out.wake_from_clock_secs;
        self.flush_frame_services();
        if out.drew {
            self.rt.notify_frame_presented();
            if !self.incoming_settled {
                self.incoming_settled = true;
                crate::open_url::incoming::settle();
            }
        }
        EmbedFrame::from(out)
    }

    fn flush_frame_services(&mut self) {
        let (haptic_list, dialogs) = if let Some(rt_core) = self.rt.core_mut() {
            self.clipboard.flush_core(rt_core);
            let haptic_list = rt_core.host.haptics.take();
            let mut dialogs: Vec<(u64, String)> = Vec::new();
            if let Some((id, opts)) = rt_core.take_photo_picker() {
                dialogs.push((id, picker::photo_request_json(id, &opts)));
            }
            if let Some((id, kind, multiple, opts)) = rt_core.take_file_dialog() {
                if kind == crate::file_dialog::FileDialogKind::Folder {
                    rt_core.answer_file_dialog(
                        id,
                        Err(rune_el::file_dialog::FileDialogError(
                            "folder path dialogs are not supported on OpenHarmony".into(),
                        )),
                    );
                } else {
                    dialogs.push((id, picker::file_request_json(id, kind, multiple, &opts)));
                }
            }
            (haptic_list, dialogs)
        } else {
            (Vec::new(), Vec::new())
        };
        if !haptic_list.is_empty() {
            haptics::play_batch(&haptic_list);
        }
        for (id, json) in dialogs {
            if !picker::present_request(&json) {
                if let Some(rt_core) = self.rt.core_mut() {
                    rt_core.answer_file_dialog(id, picker::unavailable_dialog_outcome());
                }
            }
        }
    }

    pub(crate) fn physical_key(&mut self, code: i32, pressed: bool) -> bool {
        let Some(mapped) = self.key_tracker.process(code, pressed) else {
            return false;
        };
        let mut mapped = Some(mapped);
        self.rt
            .with_driver(&mut |core: &mut RuntimeCore, app: &mut dyn AppDriver| {
                if let Some(m) = mapped.take() {
                    core.physical_key_input_with_modifier(
                        app,
                        m.input,
                        m.key,
                        m.base,
                        m.logical_modifier,
                    );
                }
            });
        true
    }

    pub(crate) fn mouse_event(&mut self, action: i32, button: i32, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let b = input::pointer_button(button);
        self.rt.with_driver(
            &mut |core: &mut RuntimeCore, app: &mut dyn AppDriver| match action {
                input::MOUSE_PRESS => core.button_down(app, x, y, b),
                input::MOUSE_RELEASE => core.button_up(app, x, y, b),
                input::MOUSE_MOVE => core.pointer_move(app, x, y),
                _ => {}
            },
        );
    }

    pub(crate) fn axis_event(&mut self, x: f32, y: f32, vertical: f64, horizontal: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let (dx, dy) = input::axis_wheel_delta(vertical, horizontal);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        self.with_rt_core_mut(|rt| rt.wheel_xy(x, y, dx, dy));
    }

    pub(crate) fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32, time: f64) {
        self.rt.touch(id, phase, x, y, time);
    }

    pub(crate) fn key(&mut self, ev: KeyEvent) {
        self.rt.key(ev);
    }

    /// Dispatches a committed system back gesture to the app's back handlers (topmost
    /// `El::on_back_gesture` first, then `App::on_back_gesture`) and returns whether any
    /// handler consumed it. An unhandled back returns `false` so the OS can background the app.
    pub(crate) fn back_pressed(&mut self) -> bool {
        let mut handled = false;
        self.rt.with_driver(&mut |core: &mut RuntimeCore, app: &mut dyn AppDriver| {
            handled = core.back_gesture(app, crate::BackGestureEvent::Committed);
        });
        handled
    }

    pub(crate) fn ime(&mut self, ev: Ime) {
        self.rt.ime(ev);
    }

    pub(crate) fn rt_core(&self) -> Option<&RuntimeCore> {
        self.rt.core()
    }

    pub(crate) fn with_rt_core_mut<R>(&mut self, f: impl FnOnce(&mut RuntimeCore) -> R) -> Option<R> {
        self.rt.core_mut().map(f)
    }
}

impl EmbedSurface for OhosLayerHost {
    type Drawable = rune_gpu::SurfaceTexture;
    type Prepared = PreparedEmbedFrame;

    fn suspended(&self) -> bool {
        self.core.suspended
            || self.core.surface.as_ref().is_none_or(|a| a.config.width == 0 || a.config.height == 0)
    }

    fn scope_frame_stages(&mut self) -> crate::frame::stage::StageScopeGuard {
        let seq = (!self.suspended() && self.observability.wants_stages()).then(|| {
            let seq = self.stage_seq;
            self.stage_seq = self.stage_seq.wrapping_add(1);
            seq
        });
        self.observability.scope_stages(seq)
    }

    fn surface_health_mut(&mut self) -> &mut EmbedSurfaceHealth { &mut self.core.surface_health }
    fn renderer_srgb_blend(&self) -> bool { self.core.renderer.srgb_blend() }

    fn rt_srgb_blend(&self) -> bool {
        self.rt.core().is_some_and(|rt| rt.srgb_blend())
    }

    fn needs_depth_reblend(&self) -> bool {
        self.rt.core().is_some_and(|rt| {
            self.core.wide_color_depth != rt.wide_color_depth()
                && self.core.surface.as_ref().is_some_and(|a| crate::window::is_wide_color_config(&a.config))
        })
    }

    fn reblend(&mut self) -> bool {
        run_with_release(&mut *self.rt, |rt, release| self.core.reblend(rt, release)).unwrap_or(false)
    }

    fn acquire(&mut self) -> Acquire<rune_gpu::SurfaceTexture> {
        run_with_release(&mut *self.rt, |rt, release| self.core.acquire(rt, release))
            .unwrap_or(Acquire::Missed(Missed::Unconfigured))
    }

    fn take_post_present_redraw(&mut self) -> bool {
        std::mem::replace(&mut self.core.post_present_redraw, false)
    }

    fn prepare(&mut self, drawable: rune_gpu::SurfaceTexture) -> PreparedEmbedFrame {
        let has_comp = self.rt.has_compositor();
        let core = &mut self.core;
        let rt_core = self
            .rt
            .core_mut()
            .expect("started OHOS runtime has RuntimeCore");
        core.prepare_draw(rt_core, drawable, has_comp)
    }

    fn compositor_animating(&self) -> bool {
        self.rt.compositor_animating()
    }

    fn render(&mut self, prepared: &mut PreparedEmbedFrame, dt: f64, update_ms: f64) -> bool {
        let has_comp = self.rt.has_compositor();
        let animating = if has_comp {
            let args = CompositorArgs {
                device: &self.core.gpu.device,
                queue: &self.core.gpu.queue,
                encoder: &mut prepared.encoder,
                target: &prepared.target,
                format: prepared.format,
                size: prepared.size,
                dt,
                update_ms,
                ui: &mut self.core.renderer,
            };
            self.rt.render_compositor(args)
        } else {
            if let Some(rt_core) = self.rt.core_mut() {
                self.core.draw_default(rt_core, prepared);
            }
            false
        };
        let Some(rt_core) = self.rt.core_mut() else {
            return animating;
        };
        let captures = rt_core.take_frame_captures();
        if !captures.is_empty() {
            let can_copy = self.core.surface.as_ref().is_some_and(|a| a.config.usage.contains(rune_gpu::TextureUsages::COPY_SRC));
            let scale = rt_core.env.scale;
            let srgb_blend = rt_core.srgb_blend();
            prepared.capture = crate::frame::capture::encode_gpu_captures(
                &self.core.gpu.device,
                &mut prepared.encoder,
                &prepared.frame.texture,
                can_copy,
                prepared.format,
                srgb_blend,
                prepared.size,
                scale,
                captures,
                &mut |id, res| self.frame_capture.send(id, res),
            );
        }
        self.core.damage.finish(&self.core.renderer);
        animating
    }

    fn submit_and_present(&mut self, prepared: PreparedEmbedFrame) -> Instant {
        let sink = self.frame_capture.sink();
        run_with_release(&mut *self.rt, |rt, release| {
            self.core.submit_and_present(rt, prepared, sink, release)
        })
        .unwrap_or_else(crate::time::now)
    }

    fn clock_and_rt_mut(&mut self) -> (&mut FrameClock, &mut RuntimeCore) {
        let clock = &mut self.core.clock;
        let rt = self
            .rt
            .core_mut()
            .expect("started OHOS runtime has RuntimeCore");
        (clock, rt)
    }

    fn with_driver<R>(&mut self, f: impl FnOnce(&mut FrameClock, &mut RuntimeCore, &mut dyn AppDriver) -> R) -> R {
        let clock = &mut self.core.clock;
        let mut f = Some(f);
        let mut out = None;
        self.rt.with_driver(&mut |core, app| {
            if let Some(call) = f.take() {
                out = Some(call(clock, core, app));
            }
        });
        out.expect("OhosRuntimeTarget::with_driver invokes closure once")
    }
}
