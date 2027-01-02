use super::{DriverBridge, Host, WakeEvent, Win, Window};

impl Host {
    #[doc(hidden)] pub fn host_app_drag_screen(
        &self,
        pos: winit::dpi::PhysicalPosition<f64>,
    ) -> Option<crate::window::app_drag::AppDragScreenPoint> {
        let rt = self.app.rt();
        let s = rt.input_scale();
        let (x, y) = (pos.x as f32 / s, pos.y as f32 / s);
        let screen = rt.app_drag_screen_point(x, y)?;
        let os_top = self.query_os_top_window(screen, (x * rt.zoom(), y * rt.zoom()));
        Some(crate::window::app_drag::AppDragScreenPoint { screen, os_top })
    }

    #[doc(hidden)] pub fn host_app_drag_last_screen(
        &self,
    ) -> Option<crate::window::app_drag::AppDragScreenPoint> {
        let rt = self.app.rt();
        #[cfg(target_os = "windows")]
        let (x, y) = if let Some(l) = self.win.as_ref()
            && let Some((px, py)) = crate::platform::win32::press_point::current(&l.window)
        {
            let s = rt.input_scale();
            (px as f32 / s, py as f32 / s)
        } else {
            rt.pointer()?
        };
        #[cfg(not(target_os = "windows"))]
        let (x, y) = rt.pointer()?;
        let screen = rt.app_drag_screen_point(x, y)?;
        let os_top = self.query_os_top_window(screen, (x * rt.zoom(), y * rt.zoom()));
        Some(crate::window::app_drag::AppDragScreenPoint { screen, os_top })
    }

    fn query_os_top_window(
        &self,
        screen: (i32, i32),
        local_pt: (f32, f32),
    ) -> crate::window::app_drag::OsTopWindow {
        #[cfg(target_os = "windows")]
        {
            let _ = local_pt;
            match crate::platform::win32::top_window_at(screen.0, screen.1) {
                Some(hwnd) => crate::window::app_drag::OsTopWindow::Window(hwnd),
                None => crate::window::app_drag::OsTopWindow::None,
            }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = screen;
            let Some(l) = self.win.as_ref() else {
                return crate::window::app_drag::OsTopWindow::Unsupported;
            };
            crate::platform::macos::top_window_at_local_point(
                &l.window,
                (f64::from(local_pt.0), f64::from(local_pt.1)),
            )
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (screen, local_pt);
            crate::window::app_drag::OsTopWindow::Unsupported
        }
    }

    #[doc(hidden)] pub fn host_app_drag_target_candidate(
        &self,
        slot: usize,
        sx: i32,
        sy: i32,
    ) -> Option<crate::window::app_drag::DragTargetCandidate> {
        if self.life.finished() {
            return None;
        }
        let win = self.win.as_ref()?;
        let click_through = self.native_handle.native.click_through.load(std::sync::atomic::Ordering::Acquire);
        let concealed = self.native_handle.native.concealed.load(std::sync::atomic::Ordering::Acquire);
        let visible = crate::window::app_drag::drag_target_visible(
            self.life.shown(),
            win.is_minimized_native(),
            click_through,
            concealed,
        );
        let contains_point = visible && self.app.rt().window_point_from_screen(sx, sy).is_some();
        Some(crate::window::app_drag::DragTargetCandidate {
            slot,
            native_id: native_window_id(&win.window),
            visible,
            always_on_top: self.options.always_on_top,
            contains_point,
        })
    }

    #[doc(hidden)] pub fn host_deliver_cross_window_app_drag(
        &mut self,
        sx: i32,
        sy: i32,
        release: bool,
    ) -> bool {
        let click_through = self.native_handle.native.click_through.load(std::sync::atomic::Ordering::Acquire);
        let concealed = self.native_handle.native.concealed.load(std::sync::atomic::Ordering::Acquire);
        if !crate::window::app_drag::drag_target_visible(
            self.life.shown(),
            self.win.as_ref().is_none_or(Win::is_minimized_native),
            click_through,
            concealed,
        ) {
            return false;
        }
        if let Some((ox, oy)) = self.app.rt().window_point_from_screen(sx, sy) {
            if release {
                self.app.pointer_up(ox, oy);
            } else {
                self.app.pointer_move(ox, oy);
            }
            if let Some(w) = self.shown_win() { w.request_redraw(); }
            return true;
        }
        false
    }

    #[doc(hidden)] pub fn host_clear_cross_window_app_drag_hover(&mut self) {
        if self.app.rt().has_app_drag_hover()
            || (self.app.rt().drag_edge_scroll_active() && !self.app.rt().dragging_files())
        {
            self.app.rt_mut().pointer_leave();
            if let Some(w) = self.shown_win() { w.request_redraw(); }
        }
    }

    #[doc(hidden)] pub fn host_track_covered_app_drag_move(
        &mut self,
        pos: winit::dpi::PhysicalPosition<f64>,
    ) {
        let rt = self.app.rt_mut();
        let s = rt.input_scale();
        if rt.track_covered_app_drag_move(pos.x as f32 / s, pos.y as f32 / s)
            && let Some(w) = self.shown_win()
        {
            w.request_redraw();
        }
    }

    #[doc(hidden)] pub fn host_handoff_app_drag_to_os(
        &mut self,
        pos: winit::dpi::PhysicalPosition<f64>,
    ) -> bool {
        let s = self.app.rt().input_scale();
        if !self.app.handoff_app_drag_to_drag_out(pos.x as f32 / s, pos.y as f32 / s) {
            return false;
        }
        self.control_click = false;
        self.start_pending_drag_out();
        self.reset_frame_hold();
        if let Some(w) = self.shown_win() {
            w.request_redraw();
        }
        true
    }

    #[doc(hidden)] pub fn host_note_app_drag_in_app(&mut self) {
        self.app.rt_mut().reset_app_drag_outside_handoff();
    }

    /// Starts any armed OS drag-out session (from threshold crossing, window-exit handoff, or
    /// explicit [`Tx::handoff_drag_out`](crate::Tx::handoff_drag_out)) on this window.
    #[doc(hidden)] pub fn start_pending_drag_out(&mut self) {
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
        if self.app.rt().has_active_drag_out()
            && self.win.as_ref().is_some_and(|w| w.native.drop_target.is_none())
        {
            self.sync_wayland_drop();
        }
        if let Some(start) = self.app.rt_mut().take_drag_out() {
            if let Some(l) = self.win.as_mut() {
                let scale = l.window.scale_factor() as f32;
                begin_host_drag_out(self.gpu.as_mut(), l, self.app.rt_mut(), &self.native_handle, scale, start);
            } else {
                self.app.rt().drag_end_sink().borrow_mut().push((start.path, rune_transfer::drag_out::DragOutcome::Cancelled));
            }
        }
        self.apply_pending_drag_image();
    }

    /// Applies any queued [`Tx::set_drag_image`](crate::Tx::set_drag_image) update to the active
    /// OS drag-out session started by this window.
    #[doc(hidden)] pub fn apply_pending_drag_image(&mut self) {
        if self.app.rt().pointer.drag_image_request.is_none()
            || self.app.rt().pointer.drag_out_request.is_some()
        {
            return;
        }
        let Some(l) = self.win.as_ref() else {
            let _ = self.app.rt_mut().take_drag_image_request();
            return;
        };
        let scale = l.window.scale_factor() as f32;
        let Some(resolved) = crate::render::offscreen::take_resolved_drag_image(
            self.app.rt_mut(),
            scale,
            self.gpu.as_mut().map(|(g, r)| (&**g, r)),
        ) else {
            return;
        };
        crate::overlay::runtime_hooks::shell_presenters::drag_out_set_image(&l.window, &resolved);
    }

    #[doc(hidden)] pub fn host_finish_covered_app_drag_release(
        &mut self,
        outside: bool,
        screen: Option<(i32, i32)>,
    ) -> bool {
        self.control_click = false;
        if !self.app.rt_mut().finish_covered_app_drag_release(outside, screen) {
            return false;
        }
        self.reset_frame_hold();
        if let Some(w) = self.shown_win() {
            w.request_redraw();
        }
        true
    }

    #[doc(hidden)] pub fn host_app_drag_resume_rect(
        &self,
    ) -> Option<rune_transfer::drag_out::ResumeWindowRect> {
        if self.life.finished() {
            return None;
        }
        let win = self.win.as_ref()?;
        let click_through = self.native_handle.native.click_through.load(std::sync::atomic::Ordering::Acquire);
        let concealed = self.native_handle.native.concealed.load(std::sync::atomic::Ordering::Acquire);
        if !crate::window::app_drag::drag_target_visible(
            self.life.shown(),
            win.is_minimized_native(),
            click_through,
            concealed,
        ) {
            return None;
        }
        resume_rect_for(&win.window, self.app.rt())
    }

    #[doc(hidden)] pub fn host_resume_suspended_app_drag(
        &mut self,
    ) -> Option<crate::window::app_drag::ResumePointer> {
        let resumed_eager = self.app.rt_mut().resume_suspended_app_drag_eager();
        let needs_host = self.app.rt_mut().take_needs_host_resume();
        if (!resumed_eager && !needs_host) || !self.app.rt().owns_active_app_drag() {
            return None;
        }
        let Some(l) = self.win.as_ref() else {
            return Some(crate::window::app_drag::ResumePointer {
                screen: None,
                button_held: false,
                os_top: crate::window::app_drag::OsTopWindow::Unsupported,
            });
        };
        #[cfg(target_os = "windows")]
        let info = {
            use winit::platform::windows::WindowExtWindows;
            let button_held = l.window.win32_recapture_left_button();
            let screen = crate::platform::win32::pointer_position();
            let os_top = match screen.and_then(|(sx, sy)| crate::platform::win32::top_window_at(sx, sy)) {
                Some(hwnd) => crate::window::app_drag::OsTopWindow::Window(hwnd),
                None => crate::window::app_drag::OsTopWindow::None,
            };
            crate::window::app_drag::ResumePointer { screen, button_held, os_top }
        };
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")), feature = "x11"))]
        let info = {
            use winit::platform::x11::WindowExtX11;
            let (screen, button_held) = match l.window.x11_query_pointer() {
                Some((rx, ry, held)) => (Some((rx, ry)), held),
                None => (None, false),
            };
            if button_held && !self.wayland {
                crate::window::app_drag::note_ungrabbed_x11_drag();
            }
            crate::window::app_drag::ResumePointer {
                screen,
                button_held,
                os_top: crate::window::app_drag::OsTopWindow::Unsupported,
            }
        };
        #[cfg(not(any(
            target_os = "windows",
            all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")), feature = "x11"),
        )))]
        let info = {
            let _ = l;
            crate::window::app_drag::ResumePointer {
                screen: None,
                button_held: false,
                os_top: crate::window::app_drag::OsTopWindow::Unsupported,
            }
        };
        self.reset_frame_hold();
        if let Some(w) = self.shown_win() {
            w.request_redraw();
        }
        Some(info)
    }

    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")), feature = "x11"))]
    #[doc(hidden)] pub fn host_x11_app_drag_pointer(
        &self,
    ) -> Option<(i32, i32, bool, winit::dpi::PhysicalPosition<f64>)> {
        use winit::platform::x11::WindowExtX11;
        if self.wayland || !self.app.rt().owns_active_app_drag() {
            return None;
        }
        let l = self.win.as_ref()?;
        let (rx, ry, held) = l.window.x11_query_pointer()?;
        let (px, py) = self.app.rt().host.window_pixels.unwrap_or((0, 0));
        let local = winit::dpi::PhysicalPosition::new(f64::from(rx - px), f64::from(ry - py));
        Some((rx, ry, held, local))
    }
    #[doc(hidden)] pub fn host_wake_if_app_drag_pending(&mut self) {
        if self.app.rt().has_app_drag_pending() && let Some(w) = self.shown_win() {
            w.request_redraw();
        }
    }
}

/// Starts an armed OS drag-out session from a pointer or touch move event.
#[doc(hidden)] pub fn begin_host_drag_out(
    mut gpu: Option<&mut (std::sync::Arc<crate::render::Gpu>, crate::render::Renderer)>,
    l: &mut crate::window::surface::Win,
    rt: &mut crate::runtime::RuntimeCore,
    native_handle: &crate::window::handle::WindowHandle,
    scale: f32,
    mut start: rune_transfer::drag_out::DragOutStart,
) {
    crate::render::offscreen::resolve_drag_item_image(
        &mut start.item,
        rt,
        start.bounds,
        scale,
        gpu.as_deref_mut().map(|(g, r)| (&**g, r)),
    );
    let source = gpu.as_deref().map(|(gpu, renderer)| crate::overlay::runtime_hooks::shell_presenters::SnapshotSource {
        gpu, renderer, size: (l.config.width, l.config.height), scale,
    });
    if rt.has_suspended_app_drag()
        && let Some(rect) = resume_rect_for(&l.window, rt)
    {
        crate::window::app_drag::upsert_resume_window(rect);
    }
    let handle = native_handle.clone();
    crate::overlay::runtime_hooks::shell_presenters::drag_out_begin_from(&l.window, rt, start, source, move || handle.send(WakeEvent::App));
    l.apply_cursor_core(rt, false);
}

fn native_window_id(window: &Window) -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        crate::platform::win32::hwnd(window)
            .map(|h| h as usize as u64)
            .filter(|&h| h != 0)
    }
    #[cfg(target_os = "macos")]
    {
        crate::platform::macos::window_number(window)
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")), feature = "x11"))]
    {
        crate::platform::x11::window_ids(window).map(|(xid, _)| u64::from(xid))
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")), feature = "x11"),
    )))]
    {
        let _ = window;
        None
    }
}

fn resume_rect_for(
    window: &Window,
    rt: &crate::runtime::RuntimeCore,
) -> Option<rune_transfer::drag_out::ResumeWindowRect> {
    let native_id = native_window_id(window)?;
    let (px, py) = rt.host.window_pixels?;
    let s = rt.input_scale();
    if !s.is_finite() || s <= 0.0 {
        return None;
    }
    let (vw, vh) = rt.viewport();
    let w = (vw * s).round() as i32;
    let h = (vh * s).round() as i32;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(rune_transfer::drag_out::ResumeWindowRect {
        native_id,
        rect_px: [px, py, w, h],
        scale: window.scale_factor() as f32,
    })
}
