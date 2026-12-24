//! Real-time audio hardware engine for RuneCord voice: microphone capture (`AudioInputStream`),
//! speaker loopback and voice-note playback (`AudioOutput`), bounded session PCM cache and
//! background-thread WAV persistence (never touches the filesystem on the UI frame loop).

use std::time::Duration;

use rune::{AudioInputConfig, AudioInputStream, AudioOutput, AudioOutputSpec, SampleFormat};

use super::machine::{MAX_VOICE_NOTE_MS, RECORDING_LIVE_BARS, SAMPLE_RATE};

const MAX_CACHED_NOTES: usize = 14;
const MAX_RECORD_SAMPLES: usize = (SAMPLE_RATE as usize) * (MAX_VOICE_NOTE_MS as usize / 1000);

#[cfg(target_env = "ohos")]
mod hilog_io {
    #![allow(unsafe_code)]
    use std::ffi::CString;

    #[link(name = "hilog_ndk.z")]
    unsafe extern "C" {
        fn OH_LOG_Print(ty: u32, level: u32, domain: u32, tag: *const std::ffi::c_char, fmt: *const std::ffi::c_char, ...) -> i32;
    }

    pub fn info(msg: &str) {
        let clean = msg.replace('%', "%%");
        let Ok(c_msg) = CString::new(clean) else { return };
        // SAFETY: constant C strings and a single NUL-terminated public string argument.
        unsafe {
            OH_LOG_Print(0, 4, 0x5202, c"RuneCordVoice".as_ptr(), c"%{public}s".as_ptr(), c_msg.as_ptr());
        }
    }
}

#[cfg(not(target_env = "ohos"))]
mod hilog_io {
    pub fn info(_msg: &str) {}
}

pub fn log_event(msg: &str) {
    hilog_io::info(msg);
}

/// Snapshot of the latest microphone read, returned once per pump.
#[derive(Clone, Copy, Debug, Default)]
pub struct MicPump {
    pub rms: f32,
    pub peak: f32,
    pub samples_read: usize,
    pub loopback_pushed: bool,
}

pub struct AudioEngine {
    input: Option<AudioInputStream>,
    loop_out: Option<AudioOutput>,
    play_out: Option<AudioOutput>,
    pcm_cache: Vec<(u64, Vec<f32>)>,
    rec_samples: Vec<f32>,
    pub rec_bars: Vec<u8>,
    mic_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    play_cursor: usize,
    play_base_cursor: usize,
    play_baseline_heard: u64,
    play_anchor_ms: u64,
    level_log_accum: f32,
    level_log_window_s: f32,
    #[cfg(test)]
    pub feeder: Option<rune::AudioInputFeeder>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self {
            input: None,
            loop_out: None,
            play_out: None,
            pcm_cache: Vec::new(),
            rec_samples: Vec::with_capacity(SAMPLE_RATE as usize * 10),
            rec_bars: vec![6; RECORDING_LIVE_BARS],
            mic_scratch: vec![0.0; 16_384],
            out_scratch: vec![0.0; 32_768],
            play_cursor: 0,
            play_base_cursor: 0,
            play_baseline_heard: 0,
            play_anchor_ms: 0,
            level_log_accum: 0.0,
            level_log_window_s: 0.0,
            #[cfg(test)]
            feeder: None,
        }
    }
}

impl AudioEngine {
    pub fn input_open(&self) -> bool {
        self.input.is_some()
    }

    pub fn backend_label(&self) -> &'static str {
        if cfg!(target_env = "ohos") {
            "OHAudio · 手机麦克风"
        } else if cfg!(target_os = "windows") {
            "WASAPI 音频输入"
        } else {
            "系统麦克风输入"
        }
    }

    pub fn ensure_input(&mut self) -> Result<(), String> {
        if self.input.is_some() {
            return Ok(());
        }
        let cfg = AudioInputConfig::new(SAMPLE_RATE, 1)
            .buffer_duration(Duration::from_millis(320));
        #[cfg(test)]
        {
            let (stream, feeder) = AudioInputStream::open_synthetic(cfg).map_err(|e| format!("{e}"))?;
            self.input = Some(stream);
            self.feeder = Some(feeder);
        }
        #[cfg(not(test))]
        {
            let stream = AudioInputStream::open(cfg).map_err(|e| {
                let m = format!("打开麦克风失败：{e}");
                log_event(&format!("mic open failed: {e}"));
                m
            })?;
            self.input = Some(stream);
        }
        log_event(&format!("mic input opened sr={SAMPLE_RATE} ch=1 ohos={}", cfg!(target_env = "ohos")));
        Ok(())
    }

    pub fn release_input(&mut self) {
        if let Some(s) = self.input.take() {
            s.stop();
            log_event("mic input released");
        }
        self.loop_out = None;
    }

    pub fn clear_recording(&mut self) {
        self.rec_samples.clear();
        self.rec_bars.clear();
        self.rec_bars.resize(RECORDING_LIVE_BARS, 6);
    }

    pub fn rec_len_samples(&self) -> usize {
        self.rec_samples.len()
    }

    pub fn rec_is_full(&self) -> bool {
        self.rec_samples.len() >= MAX_RECORD_SAMPLES
    }

    /// Drains captured mic samples once, routing them to the recording buffer and/or the
    /// speaker loopback queue according to the current session mode.
    pub fn pump_input(&mut self, record: bool, loopback: bool, muted: bool, gain: f32, dt: f32) -> MicPump {
        let mut out = MicPump::default();
        let Some(input) = self.input.as_ref() else { return out };
        let avail = input.available_samples().min(self.mic_scratch.len());
        let n = if avail > 0 { input.try_read_samples(&mut self.mic_scratch[..avail]) } else { 0 };
        out.rms = input.rms_level().clamp(0.0, 1.0);
        out.peak = input.peak_level().clamp(0.0, 1.0);
        out.samples_read = n;

        if record && n > 0 {
            let remaining = MAX_RECORD_SAMPLES.saturating_sub(self.rec_samples.len());
            let take = n.min(remaining);
            for &s in &self.mic_scratch[..take] {
                self.rec_samples.push(s * gain);
            }
            let (r, p) = rms_peak(&self.mic_scratch[..take]);
            let _ = r;
            let bar = ((p * 2.4).clamp(0.05, 1.0) * 100.0) as u8;
            self.rec_bars.push(bar);
            while self.rec_bars.len() > RECORDING_LIVE_BARS {
                self.rec_bars.remove(0);
            }
        }

        if loopback && n > 0 && !muted {
            if self.loop_out.is_none() {
                self.loop_out = open_stereo_output().ok();
            }
            if let Some(lo) = self.loop_out.as_ref() {
                let free = lo.free_frames().min(n);
                if free > 0 {
                    let (a, b) = self.out_scratch.split_at_mut(free * 2);
                    let _ = b;
                    for (i, &s) in self.mic_scratch[..free].iter().enumerate() {
                        let v = (s * gain).clamp(-1.0, 1.0);
                        a[i * 2] = v;
                        a[i * 2 + 1] = v;
                    }
                    if let Ok(pushed) = lo.push_f32(&a[..free * 2]) {
                        out.loopback_pushed = pushed > 0;
                    }
                }
            }
        }

        // Once-per-second window peak telemetry for on-device verification in hilog.
        self.level_log_window_s += dt.max(0.001);
        if out.peak > self.level_log_accum {
            self.level_log_accum = out.peak;
        }
        if self.level_log_window_s >= 1.0 {
            log_event(&format!(
                "mic level peak_milli={} rms_milli={} loopback={}",
                (self.level_log_accum * 1000.0) as u32,
                (out.rms * 1000.0) as u32,
                loopback
            ));
            self.level_log_accum = 0.0;
            self.level_log_window_s = 0.0;
        }
        out
    }

    /// Encodes WAV in memory (fast) and writes the file on a background thread so UI never blocks.
    pub fn finish_recording(&mut self, note_id: u64) -> (u64, Vec<u8>) {
        let samples = std::mem::take(&mut self.rec_samples);
        self.clear_recording();
        let duration_ms = ((samples.len() as u64) * 1000 / SAMPLE_RATE as u64).max(1);
        let peaks = super::wav::compute_peaks(&samples, super::machine::WAVE_BARS);
        #[cfg(not(test))]
        persist_wav_background(note_id, samples.clone());
        self.cache_put(note_id, samples);
        (duration_ms, peaks)
    }

    pub fn cache_put(&mut self, note_id: u64, samples: Vec<f32>) {
        self.pcm_cache.retain(|(id, _)| *id != note_id);
        self.pcm_cache.push((note_id, samples));
        while self.pcm_cache.len() > MAX_CACHED_NOTES {
            self.pcm_cache.remove(0);
        }
    }

    pub fn has_cached(&self, note_id: u64) -> bool {
        self.pcm_cache.iter().any(|(id, _)| *id == note_id)
    }

    pub fn start_play_segment(&mut self, note_id: u64, from_ms: u64) -> Result<(), String> {
        let idx = self.pcm_cache.iter().position(|(id, _)| *id == note_id)
            .ok_or_else(|| "语音缓存不存在".to_string())?;
        if self.play_out.is_none() {
            self.play_out = Some(open_stereo_output()?);
        }
        let out = self.play_out.as_ref().unwrap();
        out.flush();
        out.play();
        self.play_baseline_heard = out.heard_frames();
        self.play_anchor_ms = from_ms;
        let start = ((from_ms as usize) * SAMPLE_RATE as usize / 1000).min(self.pcm_cache[idx].1.len());
        self.play_base_cursor = start;
        self.play_cursor = start;
        self.pump_play_buffer(note_id);
        log_event(&format!("voice play start note={note_id} from_ms={from_ms} cursor={}", self.play_cursor));
        Ok(())
    }

    fn pump_play_buffer(&mut self, note_id: u64) {
        let Some(idx) = self.pcm_cache.iter().position(|(id, _)| *id == note_id) else { return };
        let Some(out) = self.play_out.as_ref() else { return };
        loop {
            let total = self.pcm_cache[idx].1.len();
            if self.play_cursor >= total {
                break;
            }
            let free = out.free_frames().min(2048);
            if free < 128 {
                break;
            }
            let take = free.min(total - self.play_cursor);
            let mut filled = 0usize;
            for i in 0..take {
                let v = self.pcm_cache[idx].1[self.play_cursor + i].clamp(-1.0, 1.0);
                self.out_scratch[i * 2] = v;
                self.out_scratch[i * 2 + 1] = v;
                filled += 1;
            }
            let accepted = match out.push_f32(&self.out_scratch[..filled * 2]) {
                Ok(k) => k,
                Err(_) => break,
            };
            self.play_cursor += accepted;
            if accepted < filled {
                break;
            }
        }
    }

    /// Pumps playback buffers and returns `(position_ms, finished)`.
    pub fn pump_playback(&mut self, note_id: u64, duration_ms: u64) -> (u64, bool) {
        if !self.has_cached(note_id) {
            return (0, true);
        }
        self.pump_play_buffer(note_id);
        let heard = self.play_out.as_ref().map(|o| o.heard_frames().saturating_sub(self.play_baseline_heard)).unwrap_or(0);
        let total_segment = (self.pcm_cache.len_frames(note_id) as u64).saturating_sub(self.play_base_cursor as u64);
        if heard >= total_segment || (self.play_base_cursor as u64 + heard) >= (duration_ms as u64 * SAMPLE_RATE as u64 / 1000) {
            log_event(&format!("voice play finished note={note_id} heard_frames={heard}"));
            return (duration_ms, true);
        }
        let pos = (self.play_anchor_ms + heard * 1000 / SAMPLE_RATE as u64).min(duration_ms);
        (pos, false)
    }

    pub fn pause_play(&mut self) {
        if let Some(out) = self.play_out.as_ref() {
            out.pause();
            out.flush();
        }
    }

    pub fn stop_play(&mut self) {
        self.pause_play();
        log_event("voice play stopped");
    }

    pub fn set_deafened(&mut self, deaf: bool) {
        if let Some(lo) = self.loop_out.as_ref() {
            lo.set_muted(deaf);
        }
        if let Some(po) = self.play_out.as_ref() {
            po.set_muted(deaf);
        }
    }
}

trait CacheExt {
    fn len_frames(&self, note_id: u64) -> usize;
}

impl CacheExt for Vec<(u64, Vec<f32>)> {
    fn len_frames(&self, note_id: u64) -> usize {
        self.iter().find(|(id, _)| *id == note_id).map(|(_, s)| s.len()).unwrap_or(0)
    }
}

fn open_stereo_output() -> Result<AudioOutput, String> {
    let spec = AudioOutputSpec::new(SampleFormat::F32, SAMPLE_RATE, 2)
        .buffer_duration(Duration::from_millis(140))
        .app_name("RuneCord")
        .stream_name("rune-cord-voice");
    #[cfg(test)]
    {
        AudioOutput::open_silent(spec).map_err(|e| format!("{e}"))
    }
    #[cfg(not(test))]
    {
        let out = AudioOutput::open(spec).map_err(|e| {
            log_event(&format!("audio output open failed: {e}"));
            format!("打开扬声器失败：{e}")
        })?;
        out.play();
        Ok(out)
    }
}

pub fn rms_peak(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum = 0.0f64;
    let mut peak = 0.0f32;
    for &s in samples {
        let a = s.abs().min(1.0);
        if a > peak {
            peak = a;
        }
        sum += f64::from(s) * f64::from(s);
    }
    ((sum / samples.len() as f64).sqrt() as f32, peak)
}

pub fn persist_wav_background(note_id: u64, samples: Vec<f32>) {
    std::thread::spawn(move || {
        let bytes = super::wav::encode_wav_mono16(&samples, SAMPLE_RATE);
        let len = bytes.len();
        let dir = rune::dirs::AppDirs::new("rune-cord").map(|d| d.cache().to_path_buf());
        if let Some(dir) = dir {
            if std::fs::create_dir_all(&dir).is_err() {
                log_event("voice wav cache dir create failed");
                return;
            }
            let path = dir.join(format!("voice-{note_id}.wav"));
            match std::fs::write(&path, &bytes) {
                Ok(()) => {
                    // Off-thread read-back check confirms the WAV decodes cleanly.
                    match std::fs::read(&path).ok().and_then(|b| super::wav::decode_wav_mono16(&b)) {
                        Some((sr, pcm)) => log_event(&format!("voice wav saved+verified note={note_id} bytes={len} sr={sr} samples={}", pcm.len())),
                        None => log_event(&format!("voice wav saved but decode check failed note={note_id} bytes={len}")),
                    }
                }
                Err(e) => log_event(&format!("voice wav write failed: {e}")),
            }
        }
    });
}
