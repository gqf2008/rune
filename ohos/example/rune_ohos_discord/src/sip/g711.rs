//! ITU-T G.711 A-law (`PCMA`, RTP payload type 8) and µ-law (`PCMU`, RTP payload type 0) codecs and
//! 48 kHz <-> 8 kHz resampling for SIP/RTP voice. Pure safe Rust, zero dependencies.
//!
//! Encoders match the ITU-T G.711 reference implementation for all 65,536 `i16` inputs; decoders use
//! exact reference expansion tables. 48 kHz -> 8 kHz decimation uses a 16-tap windowed-sinc low-pass
//! filter (cutoff ~3.4 kHz, Blackman window) at 6:1 decimation; 8 kHz -> 48 kHz upsampling uses 6x
//! linear interpolation (adds 0.125 ms interpolation delay).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum G711 {
    Pcma,
    Pcmu,
}

impl G711 {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn payload_type(self) -> u8 {
        match self {
            G711::Pcma => 8,
            G711::Pcmu => 0,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_payload_type(pt: u8) -> Option<Self> {
        match pt {
            8 => Some(G711::Pcma),
            0 => Some(G711::Pcmu),
            _ => None,
        }
    }

    /// Overwrites `out` with the encoded G.711 bytes.
    pub fn encode_i16(self, pcm: &[i16], out: &mut Vec<u8>) {
        out.clear();
        out.reserve(pcm.len());
        match self {
            G711::Pcma => out.extend(pcm.iter().map(|&s| alaw_encode_i16(s))),
            G711::Pcmu => out.extend(pcm.iter().map(|&s| ulaw_encode_i16(s))),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Overwrites `out` with the decoded PCM samples.
    pub fn decode_i16(self, bytes: &[u8], out: &mut Vec<i16>) {
        out.clear();
        out.reserve(bytes.len());
        match self {
            G711::Pcma => out.extend(bytes.iter().map(|&b| ALAW_DEC[b as usize])),
            G711::Pcmu => out.extend(bytes.iter().map(|&b| ULAW_DEC[b as usize])),
        }
    }

    pub fn decode_f32(self, bytes: &[u8], out: &mut Vec<f32>) {
        out.clear();
        match self {
            G711::Pcma => out.extend(bytes.iter().map(|&b| ALAW_DEC[b as usize] as f32 / 32768.0)),
            G711::Pcmu => out.extend(bytes.iter().map(|&b| ULAW_DEC[b as usize] as f32 / 32768.0)),
        }
    }
}


/// Negotiated SIP audio codec used by the RTP media session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SipCodec {
    Opus,
    Pcma,
    Pcmu,
}

impl SipCodec {
    pub fn is_opus(self) -> bool {
        matches!(self, SipCodec::Opus)
    }

    pub fn g711(self) -> Option<G711> {
        match self {
            SipCodec::Opus => None,
            SipCodec::Pcma => Some(G711::Pcma),
            SipCodec::Pcmu => Some(G711::Pcmu),
        }
    }

}

const SEG_AEND: [u32; 8] = [0x1F, 0x3F, 0x7F, 0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF];
const SEG_UEND: [u32; 8] = [0x3F, 0x7F, 0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF, 0x1FFF];

pub fn alaw_encode_i16(pcm: i16) -> u8 {
    let mut v = (pcm as i32) >> 3;
    let mask: u8 = if v >= 0 {
        0xD5
    } else {
        v = -v - 1;
        0x55
    };
    let seg = SEG_AEND.iter().position(|&e| (v as u32) <= e).unwrap_or(8);
    if seg >= 8 {
        return 0x7F ^ mask;
    }
    let quant = if seg < 2 { (v >> 1) & 0xF } else { (v >> seg) & 0xF };
    (((seg as i32) << 4) as u8 | quant as u8) ^ mask
}

pub fn ulaw_encode_i16(pcm: i16) -> u8 {
    let mut v = (pcm as i32) >> 2;
    let mask: u8 = if v < 0 {
        v = -v;
        0x7F
    } else {
        0xFF
    };
    v += 0x21;
    let seg = SEG_UEND.iter().position(|&e| (v as u32) <= e).unwrap_or(8);
    let uval: u8 = if seg >= 8 {
        0x7F
    } else {
        ((seg as u8) << 4) | (((v >> (seg + 1)) & 0xF) as u8)
    };
    uval ^ mask
}

#[rustfmt::skip]
const ALAW_DEC: [i16; 256] = [
    -5504, -5248, -6016, -5760, -4480, -4224, -4992, -4736, -7552, -7296, -8064, -7808, -6528, -6272, -7040, -6784,
    -2752, -2624, -3008, -2880, -2240, -2112, -2496, -2368, -3776, -3648, -4032, -3904, -3264, -3136, -3520, -3392,
    -22016, -20992, -24064, -23040, -17920, -16896, -19968, -18944, -30208, -29184, -32256, -31232, -26112, -25088, -28160, -27136,
    -11008, -10496, -12032, -11520, -8960, -8448, -9984, -9472, -15104, -14592, -16128, -15616, -13056, -12544, -14080, -13568,
    -344, -328, -376, -360, -280, -264, -312, -296, -472, -456, -504, -488, -408, -392, -440, -424,
    -88, -72, -120, -104, -24, -8, -56, -40, -216, -200, -248, -232, -152, -136, -184, -168,
    -1376, -1312, -1504, -1440, -1120, -1056, -1248, -1184, -1888, -1824, -2016, -1952, -1632, -1568, -1760, -1696,
    -688, -656, -752, -720, -560, -528, -624, -592, -944, -912, -1008, -976, -816, -784, -880, -848,
    5504, 5248, 6016, 5760, 4480, 4224, 4992, 4736, 7552, 7296, 8064, 7808, 6528, 6272, 7040, 6784,
    2752, 2624, 3008, 2880, 2240, 2112, 2496, 2368, 3776, 3648, 4032, 3904, 3264, 3136, 3520, 3392,
    22016, 20992, 24064, 23040, 17920, 16896, 19968, 18944, 30208, 29184, 32256, 31232, 26112, 25088, 28160, 27136,
    11008, 10496, 12032, 11520, 8960, 8448, 9984, 9472, 15104, 14592, 16128, 15616, 13056, 12544, 14080, 13568,
    344, 328, 376, 360, 280, 264, 312, 296, 472, 456, 504, 488, 408, 392, 440, 424,
    88, 72, 120, 104, 24, 8, 56, 40, 216, 200, 248, 232, 152, 136, 184, 168,
    1376, 1312, 1504, 1440, 1120, 1056, 1248, 1184, 1888, 1824, 2016, 1952, 1632, 1568, 1760, 1696,
    688, 656, 752, 720, 560, 528, 624, 592, 944, 912, 1008, 976, 816, 784, 880, 848,
];

#[rustfmt::skip]
const ULAW_DEC: [i16; 256] = [
    -32124, -31100, -30076, -29052, -28028, -27004, -25980, -24956, -23932, -22908, -21884, -20860, -19836, -18812, -17788, -16764,
    -15996, -15484, -14972, -14460, -13948, -13436, -12924, -12412, -11900, -11388, -10876, -10364, -9852, -9340, -8828, -8316,
    -7932, -7676, -7420, -7164, -6908, -6652, -6396, -6140, -5884, -5628, -5372, -5116, -4860, -4604, -4348, -4092,
    -3900, -3772, -3644, -3516, -3388, -3260, -3132, -3004, -2876, -2748, -2620, -2492, -2364, -2236, -2108, -1980,
    -1884, -1820, -1756, -1692, -1628, -1564, -1500, -1436, -1372, -1308, -1244, -1180, -1116, -1052, -988, -924,
    -876, -844, -812, -780, -748, -716, -684, -652, -620, -588, -556, -524, -492, -460, -428, -396,
    -372, -356, -340, -324, -308, -292, -276, -260, -244, -228, -212, -196, -180, -164, -148, -132,
    -120, -112, -104, -96, -88, -80, -72, -64, -56, -48, -40, -32, -24, -16, -8, 0,
    32124, 31100, 30076, 29052, 28028, 27004, 25980, 24956, 23932, 22908, 21884, 20860, 19836, 18812, 17788, 16764,
    15996, 15484, 14972, 14460, 13948, 13436, 12924, 12412, 11900, 11388, 10876, 10364, 9852, 9340, 8828, 8316,
    7932, 7676, 7420, 7164, 6908, 6652, 6396, 6140, 5884, 5628, 5372, 5116, 4860, 4604, 4348, 4092,
    3900, 3772, 3644, 3516, 3388, 3260, 3132, 3004, 2876, 2748, 2620, 2492, 2364, 2236, 2108, 1980,
    1884, 1820, 1756, 1692, 1628, 1564, 1500, 1436, 1372, 1308, 1244, 1180, 1116, 1052, 988, 924,
    876, 844, 812, 780, 748, 716, 684, 652, 620, 588, 556, 524, 492, 460, 428, 396,
    372, 356, 340, 324, 308, 292, 276, 260, 244, 228, 212, 196, 180, 164, 148, 132,
    120, 112, 104, 96, 88, 80, 72, 64, 56, 48, 40, 32, 24, 16, 8, 0,
];

/// Blackman-windowed sinc low-pass coefficients (DC gain normalized to 1.0).
pub const FIR_48_TO_8: [f32; 16] = [
    1.5391243e-19,
    0.00027057408,
    0.003820449,
    0.017275074,
    0.047993634,
    0.096363007,
    0.14944092,
    0.18483634,
    0.18483634,
    0.14944092,
    0.096363007,
    0.047993634,
    0.017275074,
    0.003820449,
    0.00027057408,
    1.5391243e-19,
];

/// Streaming 6:1 low-pass decimator from 48 kHz mono `f32` to 8 kHz mono `f32`.
pub struct Downsampler48to8 {
    hist: [f32; 16],
    phase: u8,
}

impl Downsampler48to8 {
    pub fn new() -> Self {
        Self { hist: [0.0; 16], phase: 0 }
    }

    /// Overwrites `out` with decimated 8 kHz samples.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        out.reserve(input.len() / 6 + 1);
        for &x in input {
            self.hist.copy_within(1..16, 0);
            self.hist[15] = if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 };
            if self.phase == 0 {
                let mut acc = 0.0f32;
                for i in 0..16 {
                    acc += self.hist[15 - i] * FIR_48_TO_8[i];
                }
                out.push(acc.clamp(-1.0, 1.0));
            }
            self.phase = (self.phase + 1) % 6;
        }
    }
}

impl Default for Downsampler48to8 {
    fn default() -> Self { Self::new() }
}

/// Streaming 6x linear interpolator from 8 kHz mono `f32` to 48 kHz mono `f32`.
pub struct Upsampler8to48 {
    prev: f32,
    cur: f32,
}

impl Upsampler8to48 {
    pub fn new() -> Self {
        Self { prev: 0.0, cur: 0.0 }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        out.reserve(input.len() * 6);
        for &s in input {
            let next = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
            self.prev = self.cur;
            self.cur = next;
            for k in 0..6u32 {
                let t = k as f32 / 6.0;
                out.push(self.prev * (1.0 - t) + self.cur * t);
            }
        }
    }
}

impl Default for Upsampler8to48 {
    fn default() -> Self { Self::new() }
}
