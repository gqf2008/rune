//! Pure translation of OpenHarmony `OH_NativeXComponent_KeyEvent` / mouse / axis codes into Rune
//! physical and logical input events. Mirrors Android's key-layout model: physical `KeyCode`
//! from the OHOS keycode, `Mods` tracked from left/right modifier keys, US ASCII text with Shift
//! and Caps Lock applied, and Ctrl/Command chords delivered as `Key::Command`.

use crate::{Key, KeyEvent, Modifier, Mods, PhysicalInput, PhysicalKeyCode, PointerButton};

/// NDK mouse actions (`OH_NativeXComponent_MouseEventAction`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) const MOUSE_PRESS: i32 = 1;
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) const MOUSE_RELEASE: i32 = 2;
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) const MOUSE_MOVE: i32 = 3;

const MAX_TRACKED_KEYCODE: i32 = 3200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModSide {
    ShiftLeft,
    ShiftRight,
    CtrlLeft,
    CtrlRight,
    AltLeft,
    AltRight,
    LogoLeft,
    LogoRight,
}

fn mod_side(code: i32) -> Option<(ModSide, PhysicalKeyCode, Modifier)> {
    Some(match code {
        2047 => (
            ModSide::ShiftLeft,
            PhysicalKeyCode::ShiftLeft,
            Modifier::ShiftLeft,
        ),
        2048 => (
            ModSide::ShiftRight,
            PhysicalKeyCode::ShiftRight,
            Modifier::ShiftRight,
        ),
        2072 => (
            ModSide::CtrlLeft,
            PhysicalKeyCode::ControlLeft,
            Modifier::ControlLeft,
        ),
        2073 => (
            ModSide::CtrlRight,
            PhysicalKeyCode::ControlRight,
            Modifier::ControlRight,
        ),
        2045 => (
            ModSide::AltLeft,
            PhysicalKeyCode::AltLeft,
            Modifier::AltLeft,
        ),
        2046 => (
            ModSide::AltRight,
            PhysicalKeyCode::AltRight,
            Modifier::AltRight,
        ),
        2076 => (
            ModSide::LogoLeft,
            PhysicalKeyCode::SuperLeft,
            Modifier::SuperLeft,
        ),
        2077 => (
            ModSide::LogoRight,
            PhysicalKeyCode::SuperRight,
            Modifier::SuperRight,
        ),
        _ => return None,
    })
}

const LETTERS: [PhysicalKeyCode; 26] = [
    PhysicalKeyCode::KeyA,
    PhysicalKeyCode::KeyB,
    PhysicalKeyCode::KeyC,
    PhysicalKeyCode::KeyD,
    PhysicalKeyCode::KeyE,
    PhysicalKeyCode::KeyF,
    PhysicalKeyCode::KeyG,
    PhysicalKeyCode::KeyH,
    PhysicalKeyCode::KeyI,
    PhysicalKeyCode::KeyJ,
    PhysicalKeyCode::KeyK,
    PhysicalKeyCode::KeyL,
    PhysicalKeyCode::KeyM,
    PhysicalKeyCode::KeyN,
    PhysicalKeyCode::KeyO,
    PhysicalKeyCode::KeyP,
    PhysicalKeyCode::KeyQ,
    PhysicalKeyCode::KeyR,
    PhysicalKeyCode::KeyS,
    PhysicalKeyCode::KeyT,
    PhysicalKeyCode::KeyU,
    PhysicalKeyCode::KeyV,
    PhysicalKeyCode::KeyW,
    PhysicalKeyCode::KeyX,
    PhysicalKeyCode::KeyY,
    PhysicalKeyCode::KeyZ,
];

const DIGITS: [PhysicalKeyCode; 10] = [
    PhysicalKeyCode::Digit0,
    PhysicalKeyCode::Digit1,
    PhysicalKeyCode::Digit2,
    PhysicalKeyCode::Digit3,
    PhysicalKeyCode::Digit4,
    PhysicalKeyCode::Digit5,
    PhysicalKeyCode::Digit6,
    PhysicalKeyCode::Digit7,
    PhysicalKeyCode::Digit8,
    PhysicalKeyCode::Digit9,
];

const NUMPAD_DIGITS: [PhysicalKeyCode; 10] = [
    PhysicalKeyCode::Numpad0,
    PhysicalKeyCode::Numpad1,
    PhysicalKeyCode::Numpad2,
    PhysicalKeyCode::Numpad3,
    PhysicalKeyCode::Numpad4,
    PhysicalKeyCode::Numpad5,
    PhysicalKeyCode::Numpad6,
    PhysicalKeyCode::Numpad7,
    PhysicalKeyCode::Numpad8,
    PhysicalKeyCode::Numpad9,
];

const FN_KEYS: [PhysicalKeyCode; 12] = [
    PhysicalKeyCode::F1,
    PhysicalKeyCode::F2,
    PhysicalKeyCode::F3,
    PhysicalKeyCode::F4,
    PhysicalKeyCode::F5,
    PhysicalKeyCode::F6,
    PhysicalKeyCode::F7,
    PhysicalKeyCode::F8,
    PhysicalKeyCode::F9,
    PhysicalKeyCode::F10,
    PhysicalKeyCode::F11,
    PhysicalKeyCode::F12,
];

/// Maps an OHOS keycode (`native_xcomponent_key_event.h`) to a W3C physical key code.
pub(crate) fn physical_code(code: i32) -> Option<PhysicalKeyCode> {
    if let Some((_, physical, _)) = mod_side(code) {
        return Some(physical);
    }
    if (2000..=2009).contains(&code) {
        return DIGITS.get((code - 2000) as usize).copied();
    }
    if (2017..=2042).contains(&code) {
        return LETTERS.get((code - 2017) as usize).copied();
    }
    if (2090..=2101).contains(&code) {
        return FN_KEYS.get((code - 2090) as usize).copied();
    }
    if (2103..=2112).contains(&code) {
        return NUMPAD_DIGITS.get((code - 2103) as usize).copied();
    }
    Some(match code {
        2012 => PhysicalKeyCode::ArrowUp,
        2013 => PhysicalKeyCode::ArrowDown,
        2014 => PhysicalKeyCode::ArrowLeft,
        2015 => PhysicalKeyCode::ArrowRight,
        2043 => PhysicalKeyCode::Comma,
        2044 => PhysicalKeyCode::Period,
        2049 => PhysicalKeyCode::Tab,
        2050 => PhysicalKeyCode::Space,
        2054 => PhysicalKeyCode::Enter,
        2055 => PhysicalKeyCode::Backspace,
        2056 => PhysicalKeyCode::Backquote,
        2057 => PhysicalKeyCode::Minus,
        2058 => PhysicalKeyCode::Equal,
        2059 => PhysicalKeyCode::BracketLeft,
        2060 => PhysicalKeyCode::BracketRight,
        2061 => PhysicalKeyCode::Backslash,
        2062 => PhysicalKeyCode::Semicolon,
        2063 => PhysicalKeyCode::Quote,
        2064 => PhysicalKeyCode::Slash,
        2065 => PhysicalKeyCode::Digit2,
        2066 => PhysicalKeyCode::NumpadAdd,
        2067 => PhysicalKeyCode::ContextMenu,
        2068 => PhysicalKeyCode::PageUp,
        2069 => PhysicalKeyCode::PageDown,
        2070 => PhysicalKeyCode::Escape,
        2071 => PhysicalKeyCode::Delete,
        2074 => PhysicalKeyCode::CapsLock,
        2075 => PhysicalKeyCode::ScrollLock,
        2079 => PhysicalKeyCode::PrintScreen,
        2080 => PhysicalKeyCode::Pause,
        2081 => PhysicalKeyCode::Home,
        2082 => PhysicalKeyCode::End,
        2083 => PhysicalKeyCode::Insert,
        2102 => PhysicalKeyCode::NumLock,
        2113 => PhysicalKeyCode::NumpadDivide,
        2114 => PhysicalKeyCode::NumpadMultiply,
        2115 => PhysicalKeyCode::NumpadSubtract,
        2116 => PhysicalKeyCode::NumpadAdd,
        2117 => PhysicalKeyCode::NumpadDecimal,
        2119 => PhysicalKeyCode::NumpadEnter,
        _ => return None,
    })
}

fn ascii_pair(code: i32) -> Option<(char, char)> {
    if (2017..=2042).contains(&code) {
        let base = b'a' + (code - 2017) as u8;
        return Some((base as char, base.to_ascii_uppercase() as char));
    }
    Some(match code {
        2000 => ('0', ')'),
        2001 => ('1', '!'),
        2002 => ('2', '@'),
        2003 => ('3', '#'),
        2004 => ('4', '$'),
        2005 => ('5', '%'),
        2006 => ('6', '^'),
        2007 => ('7', '&'),
        2008 => ('8', '*'),
        2009 => ('9', '('),
        2043 => (',', '<'),
        2044 => ('.', '>'),
        2050 => (' ', ' '),
        2056 => ('`', '~'),
        2057 => ('-', '_'),
        2058 => ('=', '+'),
        2059 => ('[', '{'),
        2060 => (']', '}'),
        2061 => ('\\', '|'),
        2062 => (';', ':'),
        2063 => ('\'', '"'),
        2064 => ('/', '?'),
        2065 => ('@', '@'),
        2066 => ('+', '+'),
        2103..=2112 => (
            (b'0' + (code - 2103) as u8) as char,
            (b'0' + (code - 2103) as u8) as char,
        ),
        2113 => ('/', '/'),
        2114 => ('*', '*'),
        2115 => ('-', '-'),
        2116 => ('+', '+'),
        2117 => ('.', '.'),
        _ => return None,
    })
}

fn named_key(code: i32) -> Option<Key> {
    Some(match code {
        2012 => Key::Up,
        2013 => Key::Down,
        2014 => Key::Left,
        2015 => Key::Right,
        2049 => Key::Tab,
        2054 | 2119 => Key::Enter,
        2055 => Key::Backspace,
        2071 => Key::Delete,
        2070 => Key::Escape,
        2067 => Key::ContextMenu,
        2068 => Key::PageUp,
        2069 => Key::PageDown,
        2081 => Key::Home,
        2082 => Key::End,
        2083 => Key::Insert,
        2074 => Key::CapsLock,
        2075 => Key::ScrollLock,
        2079 => Key::PrintScreen,
        2080 => Key::Pause,
        2102 => Key::NumLock,
        2090..=2101 => Key::Function((code - 2090 + 1) as u8),
        _ => return None,
    })
}

/// Logical `Mods` for OpenHarmony (Linux-style desktop: `cmd` mirrors `ctrl`).
pub(crate) fn mods_from_bools(shift: bool, ctrl: bool, alt: bool, logo: bool) -> Mods {
    Mods {
        shift,
        cmd: ctrl,
        ctrl,
        alt,
        logo,
    }
}

/// A translated hardware key ready to feed `RuntimeCore::physical_key_input_with_modifier`.
#[derive(Clone, Debug)]
pub(crate) struct MappedKey {
    pub(crate) input: PhysicalInput,
    pub(crate) key: Option<KeyEvent>,
    pub(crate) base: Option<char>,
    pub(crate) logical_modifier: Option<Modifier>,
}

/// Per-surface held-key and modifier tracker (repeat detection + Shift/Ctrl/Alt/Super state).
pub(crate) struct KeyTracker {
    shift_l: bool,
    shift_r: bool,
    ctrl_l: bool,
    ctrl_r: bool,
    alt_l: bool,
    alt_r: bool,
    logo_l: bool,
    logo_r: bool,
    caps_lock: bool,
    held: Vec<u64>,
}

impl Default for KeyTracker {
    fn default() -> Self {
        Self {
            shift_l: false,
            shift_r: false,
            ctrl_l: false,
            ctrl_r: false,
            alt_l: false,
            alt_r: false,
            logo_l: false,
            logo_r: false,
            caps_lock: false,
            held: vec![0u64; (MAX_TRACKED_KEYCODE as usize).div_ceil(64)],
        }
    }
}

impl KeyTracker {
    fn held(&self, code: i32) -> bool {
        if code < 0 || code >= MAX_TRACKED_KEYCODE {
            return false;
        }
        let idx = (code as usize) / 64;
        (self.held.get(idx).copied().unwrap_or(0) & (1u64 << (code as u32 % 64))) != 0
    }

    fn set_held(&mut self, code: i32, down: bool) {
        if code < 0 || code >= MAX_TRACKED_KEYCODE {
            return;
        }
        let idx = (code as usize) / 64;
        if let Some(word) = self.held.get_mut(idx) {
            if down {
                *word |= 1u64 << (code as u32 % 64);
            } else {
                *word &= !(1u64 << (code as u32 % 64));
            }
        }
    }

    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    pub(crate) fn release_all(&mut self) {
        self.shift_l = false;
        self.shift_r = false;
        self.ctrl_l = false;
        self.ctrl_r = false;
        self.alt_l = false;
        self.alt_r = false;
        self.logo_l = false;
        self.logo_r = false;
        self.held.fill(0);
    }

    pub(crate) fn mods(&self) -> Mods {
        mods_from_bools(
            self.shift_l || self.shift_r,
            self.ctrl_l || self.ctrl_r,
            self.alt_l || self.alt_r,
            self.logo_l || self.logo_r,
        )
    }

    pub(crate) fn process(&mut self, code: i32, pressed: bool) -> Option<MappedKey> {
        if let Some((side, _physical, modifier)) = mod_side(code) {
            match (side, pressed) {
                (ModSide::ShiftLeft, d) => self.shift_l = d,
                (ModSide::ShiftRight, d) => self.shift_r = d,
                (ModSide::CtrlLeft, d) => self.ctrl_l = d,
                (ModSide::CtrlRight, d) => self.ctrl_r = d,
                (ModSide::AltLeft, d) => self.alt_l = d,
                (ModSide::AltRight, d) => self.alt_r = d,
                (ModSide::LogoLeft, d) => self.logo_l = d,
                (ModSide::LogoRight, d) => self.logo_r = d,
            }
            self.set_held(code, pressed);
            let mods = self.mods();
            return Some(MappedKey {
                input: PhysicalInput::Modifiers(mods),
                key: None,
                base: None,
                logical_modifier: Some(modifier),
            });
        }
        let physical = physical_code(code)?;
        let repeat = pressed && self.held(code) && code != 2074;
        self.set_held(code, pressed);
        if pressed && code == 2074 {
            self.caps_lock = !self.caps_lock;
        }
        let mods = self.mods();
        let base = ascii_pair(code).map(|p| p.0);
        let text = if mods.ctrl || mods.logo || mods.alt {
            None
        } else {
            ascii_pair(code).map(|(lo, hi)| {
                let ch = if mods.shift != self.caps_lock { hi } else { lo };
                ch.to_string()
            })
        };
        let logical_key = if mods.cmd && !mods.alt {
            ascii_pair(code)
                .map(|(lo, _)| Key::Command(lo.to_ascii_lowercase()))
                .or_else(|| named_key(code))
        } else {
            match text.as_ref() {
                Some(t) => Some(Key::Text(t.clone())),
                None => named_key(code),
            }
        };
        let consumed_mods = if text.is_some() && mods.shift {
            Mods::SHIFT
        } else {
            Mods::NONE
        };
        let key_event = logical_key.map(|key| KeyEvent { key, mods });
        Some(MappedKey {
            input: PhysicalInput::Key {
                key: physical,
                mods,
                pressed,
                repeat,
                text,
                consumed_mods,
            },
            key: key_event,
            base,
            logical_modifier: None,
        })
    }

    /// Keys currently down, used by tests to assert release pairing.
    #[cfg(test)]
    pub(crate) fn held_codes(&self) -> std::collections::HashSet<i32> {
        let mut out = std::collections::HashSet::new();
        for code in 0..MAX_TRACKED_KEYCODE {
            if self.held(code) {
                out.insert(code);
            }
        }
        out
    }
}

/// Maps NDK mouse button bit (`OH_NativeXComponent_MouseEventButton`) to Rune `PointerButton`.
pub(crate) fn pointer_button(button: i32) -> PointerButton {
    match button {
        2 => PointerButton::Secondary,
        4 => PointerButton::Middle,
        8 => PointerButton::Back,
        16 => PointerButton::Forward,
        1 | 0 => PointerButton::Primary,
        other => PointerButton::Other(other.max(0) as u16),
    }
}

/// Converts an OHOS axis event's `(vertical, horizontal)` values into `wheel_xy` content deltas.
/// One axis notch (`±1.0`) moves content by `24` points; wheel down (`vertical > 0`) scrolls
/// content up (`dy < 0`).
pub(crate) fn axis_wheel_delta(vertical: f64, horizontal: f64) -> (f32, f32) {
    let conv = |v: f64| -> f32 {
        if v.is_finite() {
            (-v.clamp(-200.0, 200.0)) as f32 * 24.0
        } else {
            0.0
        }
    };
    (conv(horizontal), conv(vertical))
}
