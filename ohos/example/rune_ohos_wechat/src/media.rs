//! Real device media for the mocked-server WeChat demo.
//!
//! Voice messages record from the real microphone (`Recorder`, WAV in memory) and play through
//! the real output (`AudioClipPlayer`). Calls capture the microphone with live loopback to the
//! speaker/earpiece (`AudioInputStream` + `AudioOutput`) and, for video calls, stream the live
//! camera into the call overlay (`Camera` + `El::native_surface`). Photo-library picks, system
//! camera photos/recordings and the barcode scanner arrive through [`crate::device`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use rune::{
    AudioClip, AudioClipPlayer, AudioInputConfig, AudioInputStream, AudioOutput, AudioOutputSpec,
    Camera, CameraConfig, Drag, ImageCache, Phase, PhotoFilter, PhotoPickerOptions,
    Recorder, RecorderConfig, RecordFormat, SampleFormat, Tx, Waker,
    permission::{PermissionKind, PermissionState},
};

use crate::Page;
use crate::Panel;
use crate::State;
use crate::backend::MsgKind;
use crate::device::{self, DeviceEvt};

/// Recorded voice clip kept in memory for playback.
#[derive(Clone)]
pub struct VoiceClip {
    pub bytes: Arc<Vec<u8>>,
    pub duration: f64,
}

/// Recorded video saved by the system camera into the app cache.
#[derive(Clone)]
pub struct VideoClip {
    pub path: String,
    pub uri: String,
    pub duration_ms: u32,
    pub size: u64,
}

/// Live call audio: real microphone capture, optional real speaker loopback.
pub struct CallAudio {
    pub input: AudioInputStream,
    pub output: Option<AudioOutput>,
    buf: Vec<f32>,
}

/// Runtime permission prompt state: 0 idle, 1 asking, 2 granted, 3 denied.
/// (`rune::permission::state` reports a never-asked permission as denied on OpenHarmony, so
/// the prompt is driven by an explicit request + callback instead.)
static MIC_RESULT: AtomicU8 = AtomicU8::new(0);
static CAM_RESULT: AtomicU8 = AtomicU8::new(0);

fn store_result(slot: &AtomicU8, state: PermissionState) {
    slot.store(if state == PermissionState::Granted { 2 } else { 3 }, Ordering::Release);
}

/// Installs the app waker on the image cache used for picked/captured photos.
pub fn setup(s: &mut State, waker: Waker) {
    s.media_cache = ImageCache::new(waker.clone());
    s.media_waker = Some(waker);
}

fn file_name(path: &str, fallback: &str) -> String {
    path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(fallback).to_string()
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt()
}

impl State {
    fn next_device_id(&mut self) -> u64 {
        self.next_device_id += 1;
        self.next_device_id
    }

    /// Whether a hold-to-talk voice recording is in progress (view shows the recording banner).
    pub fn voice_recording(&self) -> bool {
        self.voice_rec.is_some()
    }

    /// Seconds elapsed in the active voice recording, or 0.
    pub fn voice_elapsed(&self) -> f64 {
        self.voice_rec.as_ref().map(|r| r.elapsed()).unwrap_or(0.0)
    }

    /// Smoothed input level (0..=1) of the active voice recording.
    pub fn voice_level(&self) -> f32 {
        if let Some(rec) = &self.voice_rec {
            rec.level().meter()
        } else {
            0.0
        }
    }

    // ---- Scanner ----

    /// Starts the real system camera scanner (or album QR decoding). Falls back to the offline
    /// demo scan when no device bridge exists (desktop preview).
    pub fn start_scan(&mut self, from_album: bool, tx: &mut Tx) {
        if self.page != Some(Page::Scan) {
            return;
        }
        if !device::available() {
            self.mock_scan(tx);
            if from_album {
                self.show_toast("已从相册选取二维码", tx);
            }
            return;
        }
        let id = self.next_device_id();
        let ok = if from_album { device::scan_album(id) } else { device::scan(id) };
        if ok {
            self.scan_requested = true;
            self.mock.scan_state = 2;
            self.mock.scan_result = None;
        } else {
            self.scan_requested = false;
            self.mock.scan_state = 0;
            self.show_toast("无法打开相机或相册", tx);
        }
    }

    // ---- Photo library and system camera ----

    /// Opens the system photo picker; chosen photos are read off-thread and sent to the chat.
    pub fn pick_album_photo(&mut self, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("仅演示模式支持发送照片", tx);
            return;
        }
        if !device::available() {
            self.send_mock(MsgKind::Image, "相册照片.jpg", tx);
            return;
        }
        let Some(thread) = self.selected.clone() else { return };
        self.panel = Panel::None;
        tx.pick_photos(PhotoPickerOptions::new().filter(PhotoFilter::Images), move |st: &mut State, res, tx: &mut Tx| {
            match res {
                Ok(Some(handles)) => {
                    if handles.is_empty() {
                        return;
                    }
                    for h in handles.into_iter().take(9) {
                        device::read_album_photo(h, thread.clone());
                    }
                    st.show_toast("正在载入所选照片…", tx);
                }
                Ok(None) => {}
                Err(e) => st.show_toast(format!("打开相册失败：{e}"), tx),
            }
        });
    }

    /// Opens the system camera in photo mode; the capture is sent to the open chat.
    pub fn capture_photo(&mut self, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("仅演示模式支持发送照片", tx);
            return;
        }
        if !device::available() {
            self.send_mock(MsgKind::Image, "刚拍的照片.jpg", tx);
            return;
        }
        let Some(thread) = self.selected.clone() else { return };
        let id = self.next_device_id();
        self.panel = Panel::None;
        if device::capture_photo(id) {
            self.media_target = Some(thread);
            self.show_toast("正在打开相机…", tx);
        } else {
            self.show_toast("无法打开相机", tx);
        }
    }

    /// Opens the system camera in video mode; the recording is sent as a video message.
    pub fn capture_video(&mut self, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("仅演示模式支持发送视频", tx);
            return;
        }
        if !device::available() {
            self.send_mock(MsgKind::Video, "我的视频.mp4", tx);
            return;
        }
        let Some(thread) = self.selected.clone() else { return };
        let id = self.next_device_id();
        self.panel = Panel::None;
        if device::capture_video(id) {
            self.media_target = Some(thread);
            self.show_toast("正在打开相机录制…", tx);
        } else {
            self.show_toast("无法打开相机", tx);
        }
    }

    /// Plays a recorded video in the system player (mock video cards open the built-in viewer).
    pub fn open_video(&mut self, id: &str, tx: &mut Tx) {
        if let Some(clip) = self.videos.get(id).cloned() {
            let uri = if clip.uri.is_empty() { clip.path.clone() } else { clip.uri.clone() };
            let nid = self.next_device_id();
            if !device::open_media(nid, &uri) {
                self.show_toast("无法打开系统播放器", tx);
            }
        } else {
            self.mock.view_image = Some(id.to_string());
            tx.wake_after(Duration::from_millis(40));
        }
    }

    fn send_photo(&mut self, thread: &str, name: String, bytes: Vec<u8>, tx: &mut Tx) {
        let img = self.media_cache.load(bytes);
        let id = self.push_outgoing_to(thread, MsgKind::Image, name, tx);
        self.images.insert(id, img);
    }

    fn send_video(&mut self, thread: &str, clip: VideoClip, tx: &mut Tx) {
        let name = file_name(&clip.path, "视频.mp4");
        let id = self.push_outgoing_to(thread, MsgKind::Video, name, tx);
        self.videos.insert(id, clip);
    }

    // ---- Voice messages ----

    /// Hold-to-talk gesture on the composer microphone: press starts capturing, release sends,
    /// sliding up cancels.
    pub fn mic_drag(&mut self, d: &mut Drag, tx: &mut Tx) {
        match d.phase {
            Phase::Down => {
                self.panel = Panel::None;
                self.start_voice_record(tx);
            }
            Phase::Move => {}
            Phase::Up => {
                if self.voice_rec.is_none() {
                    return;
                }
                let cancel = d.cancelled() || d.dy < -60.0;
                self.finish_voice_record(cancel, tx);
            }
        }
    }

    /// Starts capturing from the real microphone into memory (WAV).
    pub fn start_voice_record(&mut self, tx: &mut Tx) {
        if self.voice_rec.is_some() {
            return;
        }
        if !self.demo {
            self.show_toast("仅演示模式支持发送语音消息", tx);
            return;
        }
        if self.selected.is_none() {
            return;
        }
        if rune::permission::state(PermissionKind::Microphone) != PermissionState::Granted {
            match MIC_RESULT.load(Ordering::Acquire) {
                0 => {
                    MIC_RESULT.store(1, Ordering::Release);
                    let _ = rune::permission::request(PermissionKind::Microphone, |st| store_result(&MIC_RESULT, st));
                    tx.wake_after(Duration::from_millis(120));
                    self.show_toast("请允许使用麦克风，然后再按住说话", tx);
                }
                3 => self.show_toast("麦克风权限被拒绝，请在系统设置中开启", tx),
                _ => self.show_toast("请在弹出的系统提示中允许使用麦克风", tx),
            }
            return;
        }
        let cfg = RecorderConfig::new(RecordFormat::Wav)
            .sample_rate(48_000)
            .channels(1)
            .require_device(true);
        match Recorder::to_memory_with_config(cfg) {
            Ok(rec) => {
                if let Some(w) = &self.media_waker {
                    rec.set_waker(w.clone());
                }
                rec.start();
                self.voice_rec = Some(rec);
                self.voice_auto_stop = None;
                tx.wake_after(Duration::from_millis(33));
            }
            Err(e) => self.show_toast(format!("无法打开麦克风：{e}"), tx),
        }
    }

    /// Stops recording; sends a real voice message (real duration + WAV bytes) unless too short.
    pub fn finish_voice_record(&mut self, cancel: bool, tx: &mut Tx) {
        let Some(rec) = self.voice_rec.take() else { return };
        self.voice_auto_stop = None;
        self.panel = Panel::None;
        if cancel {
            rec.cancel();
            self.show_toast("已取消录音", tx);
            return;
        }
        match rec.stop() {
            Ok(recording) => {
                let dur = recording.duration;
                let bytes = recording.bytes.unwrap_or_default();
                if dur < 0.35 || bytes.is_empty() {
                    self.show_toast("说话时间太短", tx);
                    return;
                }
                let Some(thread) = self.selected.clone() else { return };
                let secs = dur.round().max(1.0) as u32;
                let id = self.push_outgoing_to(&thread, MsgKind::Voice, format!("{secs}″"), tx);
                self.voices.insert(id, VoiceClip { bytes: Arc::new(bytes), duration: dur });
            }
            Err(e) => self.show_toast(format!("录音失败：{e}"), tx),
        }
    }

    /// "语音输入" plus-panel item: tap starts a real mic recording, tap again sends it.
    pub fn toggle_voice_input(&mut self, tx: &mut Tx) {
        if self.voice_rec.is_some() {
            self.finish_voice_record(false, tx);
            return;
        }
        self.start_voice_record(tx);
        if self.voice_rec.is_some() {
            let until = tx.clock + 20.0;
            self.voice_auto_stop = Some(until);
            tx.wake_at(until + 0.01);
        }
    }

    /// Plays a recorded voice clip through the real audio output; mock clips keep the demo toast.
    pub fn play_voice(&mut self, id: &str, label: &str, tx: &mut Tx) {
        let Some(clip) = self.voices.get(id).cloned() else {
            self.show_toast(format!("正在播放语音 {label}（演示）"), tx);
            return;
        };
        match AudioClip::from_wav_bytes(&clip.bytes) {
            Ok(audio) => match AudioClipPlayer::open(audio) {
                Ok(player) => {
                    player.play();
                    self.voice_playing = Some((id.to_string(), player));
                    self.show_toast(format!("正在播放语音 {label}"), tx);
                    tx.wake_after(Duration::from_millis(120));
                }
                Err(e) => self.show_toast(format!("播放失败：{e}"), tx),
            },
            Err(e) => self.show_toast(format!("语音解码失败：{e}"), tx),
        }
    }

    // ---- Calls: real microphone (loopback to speaker/earpiece) and real camera preview ----

    /// Stops all media attached to a call.
    pub fn stop_call_media(&mut self) {
        self.call_audio = None;
        self.call_camera = None;
        self.call_audio_error = None;
        self.call_camera_failed = None;
        self.call_mic_level = 0.0;
        MIC_RESULT.store(0, Ordering::Release);
        CAM_RESULT.store(0, Ordering::Release);
    }

    fn poll_call_media(&mut self, tx: &mut Tx) -> bool {
        let Some(call) = self.mock.call.clone() else {
            self.stop_call_media();
            return false;
        };
        let mut changed = false;
        // Microphone capture + loopback output.
        if self.call_audio.is_none() && self.call_audio_error.is_none() {
            if rune::permission::state(PermissionKind::Microphone) == PermissionState::Granted {
                match AudioInputStream::open(AudioInputConfig::new(48_000, 1)) {
                    Ok(input) => {
                        if let Some(w) = &self.media_waker {
                            input.set_waker(w.clone());
                        }
                        let output = match AudioOutput::open(AudioOutputSpec::new(SampleFormat::F32, 48_000, 1)) {
                            Ok(out) => {
                                out.play();
                                out.set_muted(!self.mock.call_speaker);
                                Some(out)
                            }
                            Err(e) => {
                                self.call_audio_error = Some(format!("扬声器不可用：{e}"));
                                None
                            }
                        };
                        self.call_audio = Some(CallAudio { input, output, buf: vec![0.0; 2400] });
                        changed = true;
                    }
                    Err(e) => {
                        self.call_audio_error = Some(format!("麦克风打开失败：{e}"));
                        changed = true;
                    }
                }
            } else {
                match MIC_RESULT.load(Ordering::Acquire) {
                    0 => {
                        MIC_RESULT.store(1, Ordering::Release);
                        let _ = rune::permission::request(PermissionKind::Microphone, |st| store_result(&MIC_RESULT, st));
                        tx.wake_after(Duration::from_millis(120));
                    }
                    3 => {
                        self.call_audio_error = Some("未授予麦克风权限".to_string());
                        changed = true;
                    }
                    _ => {
                        tx.wake_after(Duration::from_millis(120));
                    }
                }
            }
        }
        if let Some(audio) = self.call_audio.as_mut() {
            let muted = self.mock.call_muted;
            let speaker = self.mock.call_speaker;
            if let Some(out) = audio.output.as_ref() {
                out.set_muted(!speaker);
                if !out.is_playing() {
                    out.play();
                }
            }
            let mut peak = 0.0f32;
            let mut reads = 0;
            loop {
                let n = audio.input.try_read_samples(&mut audio.buf);
                if n == 0 {
                    break;
                }
                if muted {
                    continue;
                }
                peak = peak.max(rms(&audio.buf[..n]));
                if speaker && let Some(out) = audio.output.as_ref() {
                    if out.free_frames() >= n {
                        let _ = out.push_f32(&audio.buf[..n]);
                    }
                }
                reads += 1;
                if reads > 64 {
                    break;
                }
            }
            let raw = if muted { 0.0 } else { audio.input.rms_level() };
            let next = if muted { 0.0 } else { raw.max(peak).clamp(0.0, 1.0) };
            let old_bucket = (self.call_mic_level * 10.0) as i32;
            let new_bucket = (next * 10.0) as i32;
            self.call_mic_level = if next > self.call_mic_level {
                self.call_mic_level * 0.35 + next * 0.65
            } else {
                self.call_mic_level * 0.75 + next * 0.25
            };
            if old_bucket != new_bucket {
                changed = true;
            }
            tx.wake_after(Duration::from_millis(40));
        }
        // Camera preview for video calls.
        if call.video && self.call_camera.is_none() && self.call_camera_failed.is_none() {
            if rune::permission::state(PermissionKind::Camera) == PermissionState::Granted {
                match Camera::start(CameraConfig::new().size(640, 480).fps(24)) {
                    Ok(cam) => {
                        if let Some(w) = &self.media_waker {
                            cam.surface().set_waker(w.clone());
                        }
                        self.call_camera = Some(cam);
                        changed = true;
                    }
                    Err(e) => {
                        self.call_camera_failed = Some(format!("摄像头启动失败：{e}"));
                        self.show_toast("摄像头启动失败", tx);
                        changed = true;
                    }
                }
            } else {
                match CAM_RESULT.load(Ordering::Acquire) {
                    0 => {
                        CAM_RESULT.store(1, Ordering::Release);
                        let _ = rune::permission::request(PermissionKind::Camera, |st| store_result(&CAM_RESULT, st));
                        tx.wake_after(Duration::from_millis(120));
                    }
                    3 => {
                        self.call_camera_failed = Some("未授予相机权限".to_string());
                        changed = true;
                    }
                    _ => {
                        tx.wake_after(Duration::from_millis(120));
                    }
                }
            }
        }
        if let Some(cam) = &self.call_camera {
            if cam.is_stopped() {
                self.call_camera_failed = Some("摄像头已停止".to_string());
                self.call_camera = None;
                changed = true;
            }
        }
        changed
    }

    fn on_device_evt(&mut self, evt: DeviceEvt, tx: &mut Tx) -> bool {
        match evt {
            DeviceEvt::Scan { value, from_album } => {
                if self.page == Some(Page::Scan) {
                    self.scan_requested = false;
                    self.mock.scan_state = 1;
                    self.mock.scan_result = Some(value);
                    self.show_toast(if from_album { "相册识别成功" } else { "扫描成功" }, tx);
                }
                true
            }
            DeviceEvt::Photo { bytes, name } => {
                if let Some(thread) = self.media_target.take() {
                    self.send_photo(&thread, name, bytes, tx);
                }
                true
            }
            DeviceEvt::Video { path, uri, duration_ms, size } => {
                if let Some(thread) = self.media_target.take() {
                    self.send_video(&thread, VideoClip { path, uri, duration_ms, size }, tx);
                }
                true
            }
            DeviceEvt::AlbumPhoto { bytes, name, thread } => {
                self.send_photo(&thread, name, bytes, tx);
                true
            }
            DeviceEvt::Cancelled { op } => {
                if op == "scan" || op == "scan_album" {
                    self.scan_requested = false;
                    if self.page == Some(Page::Scan) && self.mock.scan_state == 2 {
                        self.mock.scan_state = 0;
                    }
                }
                true
            }
            DeviceEvt::Error { op, message } => {
                if op == "scan" || op == "scan_album" {
                    self.scan_requested = false;
                    if self.page == Some(Page::Scan) && self.mock.scan_state == 2 {
                        self.mock.scan_state = 0;
                    }
                } else {
                    self.media_target = None;
                }
                self.show_toast(message, tx);
                true
            }
            DeviceEvt::MediaOpened { error } => {
                if let Some(msg) = error {
                    self.show_toast(msg, tx);
                }
                true
            }
        }
    }

    /// Per-frame device work: drains bridge events, ticks the active recording and keeps call
    /// audio/camera alive. Returns true when visible state changed.
    pub fn poll_media(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        for evt in device::poll_events() {
            changed |= self.on_device_evt(evt, tx);
        }
        if self.demo && self.scan_auto_pending {
            self.scan_auto_pending = false;
            if self.page == Some(Page::Scan) && self.mock.scan_state == 0 && !self.scan_requested {
                self.start_scan(false, tx);
                changed = true;
            }
        }
        if let Some(rec) = self.voice_rec.clone() {
            if let Some(err) = rec.error() {
                self.voice_rec = None;
                self.voice_auto_stop = None;
                rec.cancel();
                self.show_toast(format!("录音失败：{err}"), tx);
                changed = true;
            } else {
                let auto_done = self.voice_auto_stop.is_some_and(|at| now >= at);
                if auto_done {
                    self.finish_voice_record(false, tx);
                    changed = true;
                } else {
                    tx.wake_after(Duration::from_millis(33));
                    changed = true;
                }
            }
        }
        if self.mock.call.is_some() && self.poll_call_media(tx) {
            changed = true;
        }
        if self.voice_auto_stop.is_some() {
            tx.wake_after(Duration::from_millis(100));
        }
        changed
    }
}
