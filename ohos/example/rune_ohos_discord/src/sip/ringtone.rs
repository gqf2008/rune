//! Synthesized incoming-call ringtone on a dedicated audio thread.
//!
//! No files are read on the UI thread (or anywhere else): one 2.4 s stereo cycle of 48 kHz
//! PCM is synthesized once in memory. The worker parks on a `Condvar` while silent, so an
//! idle SIP stack costs zero timer wakeups, and stops within ~20 ms of answer/reject/hangup.

use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use rune::{AudioOutput, AudioOutputSpec, SampleFormat};

struct RingtoneControl {
    ringing: bool,
}

fn control() -> &'static Arc<(Mutex<RingtoneControl>, Condvar)> {
    static CTRL: OnceLock<Arc<(Mutex<RingtoneControl>, Condvar)>> = OnceLock::new();
    CTRL.get_or_init(|| {
        let pair = Arc::new((Mutex::new(RingtoneControl { ringing: false }), Condvar::new()));
        let worker_pair = pair.clone();
        std::thread::Builder::new()
            .name("runcord-sip-ringtone".to_string())
            .stack_size(512 * 1024)
            .spawn(move || ring_worker(&worker_pair))
            .expect("spawn sip ringtone thread");
        pair
    })
}

/// Pure tone synthesis for unit tests: 2.4 s stereo cycle, two dual-tone bursts + silence tail.
pub fn build_ring_cycle(sample_rate: u32) -> Vec<f32> {
    let sr = sample_rate.max(8_000) as f32;
    let total_frames = (sr * 2.4) as usize;
    let mut out = Vec::with_capacity(total_frames * 2);
    let burst_frames = (sr * 0.42) as usize;
    let fade = (sr * 0.02).max(1.0) as f32;
    for frame in 0..total_frames {
        let t = frame as f32 / sr;
        // Two bell-like bursts at 0.00..0.42s and 0.60..1.02s, then 1.38 s silence.
        let local = if (0.0..0.42).contains(&t) {
            Some(frame as f32)
        } else if (0.60..1.02).contains(&t) {
            Some((frame - (sr * 0.60) as usize) as f32)
        } else {
            None
        };
        let s = if let Some(idx) = local {
            if (idx as usize) >= burst_frames {
                0.0
            } else {
                let env = (idx / fade).min(1.0) * ((burst_frames as f32 - idx) / fade).min(1.0);
                let w = idx / sr * std::f32::consts::TAU;
                let bell = (w * 523.25).sin() + (w * 659.25).sin() * 0.75 + (w * 1318.5).sin() * 0.18;
                bell * env * 0.12
            }
        } else {
            0.0
        };
        out.push(s);
        out.push(s);
    }
    out
}

fn open_ring_output() -> Option<AudioOutput> {
    let spec = AudioOutputSpec::new(SampleFormat::F32, 48_000, 2)
        .buffer_duration(Duration::from_millis(250))
        .app_name("RuneCord")
        .stream_name("rune-cord-sip-ring");
    let out = if cfg!(test) {
        AudioOutput::open_silent(spec).ok()
    } else {
        AudioOutput::open(spec).ok()
    };
    if let Some(o) = out.as_ref() {
        o.play();
    }
    out
}

fn is_ringing(pair: &Arc<(Mutex<RingtoneControl>, Condvar)>) -> bool {
    pair.0.lock().map(|g| g.ringing).unwrap_or(false)
}

fn ring_worker(pair: &Arc<(Mutex<RingtoneControl>, Condvar)>) {
    let cycle = build_ring_cycle(48_000);
    let cycle_frames = cycle.len() / 2;
    loop {
        {
            let g = pair.0.lock().unwrap_or_else(|e| e.into_inner());
            let g = match pair.1.wait_while(g, |st| !st.ringing) {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            drop(g);
        }
        let mut o = open_ring_output();
        let mut pos = 0usize;
        while is_ringing(pair) {
            if let Some(out) = o.as_ref() {
                let want = 960.min(cycle_frames - pos);
                let accepted = out.push_f32(&cycle[pos * 2..(pos + want) * 2]).unwrap_or(0);
                pos = (pos + accepted) % cycle_frames;
                if accepted < want {
                    std::thread::sleep(Duration::from_millis(6));
                }
            } else {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if let Some(out) = o.take() {
            out.pause();
            drop(out);
        }
    }
}

/// Sets desired ringing state and wakes the worker Condvar.
pub fn set_ringing(on: bool) {
    if cfg!(test) {
        return;
    }
    let pair = control();
    {
        let mut g = pair.0.lock().unwrap_or_else(|e| e.into_inner());
        g.ringing = on;
    }
    pair.1.notify_one();
}
