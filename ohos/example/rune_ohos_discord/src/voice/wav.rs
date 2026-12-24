//! Pure PCM helpers: 16-bit mono WAV encode/decode, waveform peak extraction and deterministic
//! synthesized demo voice notes (so demo bubbles play real audio and show matching waveforms).

pub const SAMPLE_RATE: u32 = 48_000;

pub fn encode_wav_mono16(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = samples.len().saturating_mul(2);
    let mut out = Vec::with_capacity(44 + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Decodes a PCM16 RIFF/WAVE file (mono or stereo, stereo downmixed to mono).
pub fn decode_wav_mono16(bytes: &[u8]) -> Option<(u32, Vec<f32>)> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut rate = 0u32;
    let mut channels = 0u16;
    let mut bits = 0u16;
    let mut format = 0u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        pos += 8;
        let end = pos.checked_add(size)?;
        if end > bytes.len() {
            return None;
        }
        let chunk = &bytes[pos..end];
        match id {
            b"fmt " if chunk.len() >= 16 => {
                format = u16::from_le_bytes([chunk[0], chunk[1]]);
                channels = u16::from_le_bytes([chunk[2], chunk[3]]);
                rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            }
            b"data" => data = Some(chunk),
            _ => {}
        }
        pos = end + (size & 1);
    }
    let raw = data?;
    if format != 1 || bits != 16 || rate == 0 || !(channels == 1 || channels == 2) {
        return None;
    }
    let ch = usize::from(channels);
    let frame_bytes = ch * 2;
    let mut out = Vec::with_capacity(raw.len() / frame_bytes);
    for frame in raw.chunks_exact(frame_bytes) {
        let l = f32::from(i16::from_le_bytes([frame[0], frame[1]])) / 32768.0;
        if ch == 1 {
            out.push(l);
        } else {
            let r = f32::from(i16::from_le_bytes([frame[2], frame[3]])) / 32768.0;
            out.push((l + r) * 0.5);
        }
    }
    Some((rate, out))
}

/// Computes `bars` normalized RMS peaks (`4..=100`), preserving relative loudness and leaving
/// tiny floor ticks on silent stretches so the waveform outline stays legible.
pub fn compute_peaks(samples: &[f32], bars: usize) -> Vec<u8> {
    if bars == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![5; bars];
    }
    let mut rms = vec![0.0f32; bars];
    let bucket = samples.len() as f64 / bars as f64;
    let mut max_rms = 0.0f32;
    for (b, slot) in rms.iter_mut().enumerate() {
        let start = ((b as f64 * bucket) as usize).min(samples.len());
        let end = (((b + 1) as f64 * bucket) as usize).clamp(start + 1, samples.len());
        let slice = &samples[start..end];
        let sum_sq: f64 = slice.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
        let v = (sum_sq / slice.len().max(1) as f64).sqrt() as f32;
        *slot = if v.is_finite() { v } else { 0.0 };
        if *slot > max_rms {
            max_rms = *slot;
        }
    }
    rms.into_iter()
        .map(|v| {
            if max_rms <= 1e-6 {
                5
            } else {
                let norm = (v / max_rms).clamp(0.0, 1.0);
                (8.0 + norm * 92.0).round() as u8
            }
        })
        .collect()
}

fn demo_freq(step_idx: usize, seed: u64) -> f32 {
    const SCALE: [f32; 8] = [261.63, 329.63, 392.00, 523.25, 440.00, 392.00, 329.63, 293.66];
    const ALT: [f32; 8] = [329.63, 392.00, 493.88, 587.33, 523.25, 493.88, 440.00, 392.00];
    let table = if seed % 2 == 0 { &SCALE } else { &ALT };
    table[step_idx % table.len()]
}

/// Deterministic marimba-like chime phrase (pure math; no external assets or I/O).
pub fn demo_voice_samples(seed: u64, duration_ms: u64) -> Vec<f32> {
    let n = (duration_ms as usize).saturating_mul(SAMPLE_RATE as usize) / 1000;
    let mut out = Vec::with_capacity(n);
    let inv_sr = 1.0 / SAMPLE_RATE as f32;
    for i in 0..n {
        let t = i as f32 * inv_sr;
        let step_f = t * 3.2;
        let step_idx = step_f as usize;
        let local = step_f.fract(); // 0..1 within note
        let env = if local < 0.04 {
            local / 0.04
        } else {
            (-(local - 0.04) * 3.4).exp() * (if local > 0.88 { (1.0 - local) / 0.12 } else { 1.0 })
        };
        let f = demo_freq(step_idx, seed);
        let phase = 2.0 * std::f32::consts::PI * f * (local / 3.2);
        let v = env * (0.62 * phase.sin() + 0.24 * (2.0 * phase).sin() + 0.08 * (3.0 * phase).sin());
        out.push(v * 0.75);
    }
    out
}
