//! SIP 设置页内「外设与网络自测」卡片：现场验证鸿蒙网络桥、通用运行时权限桥、
//! CameraKit 摄像头后端与 AVScreenCapture 录屏后端。默认折叠，不干扰日常聊天/通话布局。

use std::sync::mpsc;
use std::time::Duration;

use rune::network_info::{self, NetworkKind, NetworkStatus, OhosNetworkDetails};
use rune::permission::{PermissionKind, PermissionState};
use rune::{Camera, CameraConfig, MediaPermission, ScreenCapture, ScreenCaptureConfig, ScreenTarget, SurfaceFit, Tx};

use crate::State;
use crate::theme::Palette;
use rune::El;

fn label(s: impl Into<String>, size: f32, weight: f32, color: rune::Color) -> El {
    rune::text(s.into()).font(rune::TextStyle::new(size, weight)).color(color)
}

pub struct PeriphDiag {
    pub open: bool,
    cam: Option<Camera>,
    screen: Option<ScreenCapture>,
    cam_perm_rx: Option<mpsc::Receiver<PermissionState>>,
    pub cam_perm_text: String,
    pub cam_status: String,
    pub screen_status: String,
    pub net_line: String,
    last_cam_rev: u64,
    last_screen_rev: u64,
}

impl Default for PeriphDiag {
    fn default() -> Self {
        Self {
            open: false,
            cam: None,
            screen: None,
            cam_perm_rx: None,
            cam_perm_text: "相机权限：未检查".into(),
            cam_status: "相机预览：未启动".into(),
            screen_status: "录屏：未启动".into(),
            net_line: String::new(),
            last_cam_rev: 0,
            last_screen_rev: 0,
        }
    }
}

/// Pure formatter for the network summary row (unit-testable without platform calls).
pub fn network_summary_text(status: NetworkStatus, d: &OhosNetworkDetails) -> String {
    let kind = match status.kind {
        NetworkKind::Wifi => "Wi-Fi",
        NetworkKind::Cellular => "蜂窝网络",
        NetworkKind::Wired => "有线网络",
        NetworkKind::Offline => "离线",
        NetworkKind::Other => "其他网络",
        NetworkKind::Unknown => "未知",
        _ => "其他网络",
    };
    let ip = if d.ipv4.is_empty() {
        "无 IPv4".to_string()
    } else {
        d.ipv4.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")
    };
    let mut flags = String::new();
    if d.is_vpn {
        flags.push_str(" · VPN");
    }
    if d.metered || status.expensive {
        flags.push_str(" · 计费");
    }
    if !status.online {
        flags.push_str(" · 当前离线");
    }
    format!("网络：{kind} · {ip} · {} ({}){flags}", if d.iface_name.is_empty() { "接口未知" } else { &d.iface_name }, if d.validated { "已验证" } else { "未验证" })
}

pub fn permission_state_text(st: PermissionState) -> &'static str {
    match st {
        PermissionState::Granted => "已授权",
        PermissionState::Denied => "已拒绝",
        PermissionState::Unknown => "未决定",
    }
}

pub fn frame_stats_text(label: &str, revision: u64, cam_active: bool) -> String {
    if !cam_active {
        return format!("{label}：已停止");
    }
    format!("{label}：运行中 · 已收帧序号 {revision}")
}

impl PeriphDiag {
    pub fn refresh_net_line(&mut self) {
        let status = network_info::status();
        let details = network_info::details();
        self.net_line = network_summary_text(status, &details);
    }

    pub fn toggle_open(&mut self, tx: &mut Tx) {
        self.open = !self.open;
        if !self.open {
            self.stop_all();
        } else {
            self.refresh_net_line();
            self.cam_perm_text = format!("相机权限：{}", permission_state_text(rune::permission::state(PermissionKind::Camera)));
            tx.wake_after(Duration::from_millis(500));
        }
    }

    pub fn cam_active(&self) -> bool {
        self.cam.as_ref().is_some_and(|c| c.is_active())
    }

    pub fn screen_active(&self) -> bool {
        self.screen.as_ref().is_some_and(|s| s.is_active())
    }


    pub fn stop_all(&mut self) {
        if let Some(cam) = self.cam.take() {
            cam.stop();
        }
        if let Some(sc) = self.screen.take() {
            sc.stop();
        }
    }

    pub fn request_camera_perm(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.cam_perm_rx = Some(rx);
        self.cam_perm_text = "相机权限：请求中…".into();
        rune::permission::request(PermissionKind::Camera, move |st| {
            let _ = tx.send(st);
        });
    }

    pub fn toggle_camera(&mut self) {
        if self.cam.is_some() {
            if let Some(cam) = self.cam.take() {
                cam.stop();
            }
            self.cam_status = "相机预览：已停止".into();
            return;
        }
        if rune::Camera::permission() != MediaPermission::Granted {
            self.cam_status = "相机权限未授予，请先点「请求相机权限」".into();
            return;
        }
        match Camera::start(CameraConfig::new().size(1280, 720).fps(30)) {
            Ok(cam) => {
                self.last_cam_rev = 0;
                self.cam_status = "相机预览：启动成功，等待帧…".into();
                self.cam = Some(cam);
            }
            Err(err) => {
                self.cam_status = format!("相机启动失败：{err}");
            }
        }
    }

    pub fn toggle_screen(&mut self) {
        if self.screen.is_some() {
            if let Some(sc) = self.screen.take() {
                sc.stop();
            }
            self.screen_status = "录屏：已停止".into();
            return;
        }
        match ScreenCapture::start(ScreenTarget::system_picker(), ScreenCaptureConfig::new().fps(15)) {
            Ok(sc) => {
                self.last_screen_rev = 0;
                self.screen_status = "录屏：已请求（在系统弹窗点「允许」）".into();
                self.screen = Some(sc);
            }
            Err(err) => {
                self.screen_status = format!("录屏启动失败：{err}");
            }
        }
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        if !self.open {
            return false;
        }
        let mut changed = false;
        if let Some(rx) = &self.cam_perm_rx {
            if let Ok(st) = rx.try_recv() {
                self.cam_perm_text = format!("相机权限：{}", permission_state_text(st));
                self.cam_perm_rx = None;
                changed = true;
            }
        }

        let cam_next = match &self.cam {
            Some(cam) => {
                let rev = cam.surface().revision();
                if let Some(err) = cam.last_error() {
                    format!("相机异常停止：{err}")
                } else {
                    frame_stats_text("相机预览", rev, true)
                }
            }
            None => self.cam_status.clone(),
        };
        if cam_next != self.cam_status {
            self.cam_status = cam_next;
            changed = true;
        }
        if let Some(cam) = &self.cam {
            self.last_cam_rev = cam.surface().revision();
        }

        let screen_next = match &self.screen {
            Some(sc) => {
                if let Some(err) = sc.last_error() {
                    format!("录屏结束：{err}")
                } else {
                    let rev = sc.surface().revision();
                    frame_stats_text("录屏", rev, sc.is_active())
                }
            }
            None => self.screen_status.clone(),
        };
        if screen_next != self.screen_status {
            self.screen_status = screen_next;
            changed = true;
        }
        if let Some(sc) = &self.screen {
            self.last_screen_rev = sc.surface().revision();
        }

        let status = network_info::status();
        let details = network_info::details();
        let net_next = network_summary_text(status, &details);
        if net_next != self.net_line {
            self.net_line = net_next;
            changed = true;
        }

        if self.cam.is_some() || self.screen.is_some() || self.cam_perm_rx.is_some() {
            tx.wake_after(Duration::from_millis(400));
        }
        changed
    }
}

/// Builds the expandable peripheral diagnostic card inside the SIP account modal.
pub fn card(s: &State, p: Palette) -> El {
    let mut box_el = rune::col().w_full().padding(10.0).gap(6.0).radius(8.0).fill(p.bg_input)
        .child(label("外设与网络自测（OHOS 库能力）", 12.5, 700.0, p.text))
        .child(label(&s.periph.net_line, 11.0, 500.0, p.text_muted));

    if s.periph.open {
        box_el = box_el
            .child(
                rune::row().w_full().gap(8.0).center_y()
                    .child(small_btn("periph-cam-perm", "请求相机权限", p.blurp, |s, _tx| s.periph.request_camera_perm()))
                    .child(label(&s.periph.cam_perm_text, 11.5, 600.0, p.text_muted).grow(1.0)),
            )
            .child(small_btn(
                "periph-cam-toggle",
                if s.periph.cam_active() { "关闭相机预览" } else { "开启相机预览 (1280×720)" },
                if s.periph.cam_active() { p.red } else { p.green },
                |s, _tx| s.periph.toggle_camera(),
            ))
            .child(label(&s.periph.cam_status, 11.0, 500.0, p.text_muted));
        if let Some(cam) = s.periph.cam.as_ref().map(|c| c.surface()) {
            box_el = box_el.child(
                rune::el().w_full().h(190.0).key("periph-cam-preview").radius(6.0).fill(p.bg_sidebar)
                    .native_surface(cam, SurfaceFit::Fit),
            );
        }
        box_el = box_el
            .child(small_btn(
                "periph-screen-toggle",
                if s.periph.screen_active() { "停止录屏测试" } else { "开始录屏测试（系统授权）" },
                if s.periph.screen_active() { p.red } else { p.green },
                |s, _tx| s.periph.toggle_screen(),
            ))
            .child(label(&s.periph.screen_status, 11.0, 500.0, p.text_muted));
        if let Some(sc) = s.periph.screen.as_ref().map(|s| s.surface()) {
            box_el = box_el.child(
                rune::el().w_full().h(170.0).key("periph-screen-preview").radius(6.0).fill(p.bg_sidebar)
                    .native_surface(sc, SurfaceFit::Fit),
            );
        }
        box_el = box_el.child(label("说明：录屏麦克风已强制关闭；IP 取自 NetManager 默认网络接口。", 10.0, 400.0, p.text_dim));
    }

    let toggle_label = if s.periph.open { "收起外设自测" } else { "展开相机 / 录屏 / 网络自测" };
    rune::col().w_full().gap(6.0)
        .child(small_btn("periph-open-toggle", toggle_label, p.blurp, |s, tx| s.periph.toggle_open(tx)))
        .child(box_el)
}

fn small_btn(key: &str, text: &str, bg: rune::Color, on_press: fn(&mut State, &mut Tx)) -> El {
    rune::el().key(key.to_string()).px(12.0).h(34.0).center().radius(7.0).fill(bg)
        .child(label(text, 12.5, 600.0, rune::Color::WHITE))
        .on_press(on_press)
}
