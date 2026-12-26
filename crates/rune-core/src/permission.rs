//! Cross-platform runtime permission state machine and OpenHarmony host bridge.
//!
//! Every permission kind has one explicit [`Phase`] (`Idle` or `Prompting { request_id }`) in
//! [`Machine`]. Concurrent [`request`] calls for the same kind coalesce onto a single in-flight OS
//! prompt; stale results from superseded prompt attempts change nothing. Callbacks always run
//! outside the registry mutex so re-entrant permission queries from callbacks cannot deadlock.

#![allow(unsafe_code)]
#![cfg_attr(not(any(target_env = "ohos", test)), allow(dead_code, unused_variables))]

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Well-known runtime permissions bridged to host OS permission prompts.
///
/// Codes are part of the OpenHarmony ArkTS/C++ bridge protocol (`HostServices.ets` maps them to
/// `ohos.permission.*` names); do not renumber existing variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
#[non_exhaustive]
pub enum PermissionKind {
    /// Microphone capture (`ohos.permission.MICROPHONE`).
    Microphone = 1,
    /// Camera capture (`ohos.permission.CAMERA`).
    Camera = 2,
    /// Approximate coarse location (`ohos.permission.APPROXIMATELY_LOCATION`).
    ApproximateLocation = 3,
    /// Precise foreground location (`APPROXIMATELY_LOCATION` + `LOCATION`).
    Location = 4,
    /// Background location (`ohos.permission.LOCATION_IN_BACKGROUND`).
    LocationBackground = 5,
    /// Read images/video from the media library (`ohos.permission.READ_IMAGEVIDEO`).
    ReadImages = 6,
    /// Save images/video to the media library (`ohos.permission.WRITE_IMAGEVIDEO`).
    WriteImages = 7,
    /// Bluetooth access (`ohos.permission.ACCESS_BLUETOOTH`).
    Bluetooth = 8,
}

impl PermissionKind {
    /// Numeric bridge protocol code.
    #[must_use]
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Decodes a bridge protocol code back into a known [`PermissionKind`].
    #[must_use]
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Microphone),
            2 => Some(Self::Camera),
            3 => Some(Self::ApproximateLocation),
            4 => Some(Self::Location),
            5 => Some(Self::LocationBackground),
            6 => Some(Self::ReadImages),
            7 => Some(Self::WriteImages),
            8 => Some(Self::Bluetooth),
            _ => None,
        }
    }
}

/// Observed runtime permission grant status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PermissionState {
    /// Not determined yet (no cached OS state and no bridge query available).
    #[default]
    Unknown,
    /// Granted by the user / OS.
    Granted,
    /// Denied (or prompt could not be presented).
    Denied,
}

impl PermissionState {
    /// Bridge numeric encoding (`0` unknown, `1` granted, `2` denied).
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Granted => 1,
            Self::Denied => 2,
        }
    }

    /// Decodes bridge numeric encoding; unknown values map to [`Self::Unknown`].
    #[must_use]
    pub const fn from_code(raw: i32) -> Self {
        match raw {
            1 => Self::Granted,
            2 => Self::Denied,
            _ => Self::Unknown,
        }
    }

    /// Whether access is granted.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

/// Mode of a single permission entry in [`Machine`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No prompt in flight.
    #[default]
    Idle,
    /// An OS prompt is in flight carrying this attempt's `request_id`.
    Prompting {
        /// Unique monotonic attempt identifier.
        request_id: u64,
    },
}

/// Per-kind state inside [`Machine`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// Last observed permission status.
    pub state: PermissionState,
    /// Current prompt mode.
    pub phase: Phase,
}

/// Input events for the permission state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A synchronous OS status observation arrived from the host bridge.
    Observed {
        /// Permission kind code.
        code: i32,
        /// Observed status.
        state: PermissionState,
    },
    /// A caller asked to request permission.
    BeginPrompt {
        /// Permission kind code.
        code: i32,
        /// Fresh candidate attempt id (ignored when a prompt is already in flight).
        request_id: u64,
    },
    /// The host bridge reported the outcome of a prompt attempt.
    PromptFinished {
        /// Permission kind code.
        code: i32,
        /// Attempt id reported by the bridge.
        request_id: u64,
        /// Whether access was granted.
        granted: bool,
    },
    /// Bridge shutdown / reset: abort in-flight prompts without changing observed OS status.
    CancelAll,
}

/// Effects produced by [`Machine::step`]; performed by the caller outside locks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start the OS prompt for this attempt id.
    InvokePrompt {
        /// Permission kind code.
        code: i32,
        /// Assigned attempt id.
        request_id: u64,
    },
    /// Complete all callbacks registered for this permission kind with `state`.
    CompleteKind {
        /// Permission kind code.
        code: i32,
        /// Final state delivered to callbacks.
        state: PermissionState,
    },
    /// Complete all callbacks registered for any permission kind with `state`.
    CompleteAll {
        /// Final state delivered to callbacks.
        state: PermissionState,
    },
}

/// Pure per-kind permission state machine with no I/O or global state.
#[derive(Debug, Default)]
pub struct Machine {
    entries: BTreeMap<i32, Entry>,
}

impl Machine {
    /// Current entry snapshot for a permission code.
    #[must_use]
    pub fn entry(&self, code: i32) -> Entry {
        self.entries.get(&code).copied().unwrap_or_default()
    }

    /// Advances the state machine and returns effects to execute outside locks.
    pub fn step(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Observed { code, state } => {
                let entry = self.entries.entry(code).or_default();
                entry.state = state;
                Vec::new()
            }
            Event::BeginPrompt { code, request_id } => {
                let entry = self.entries.entry(code).or_default();
                match entry.phase {
                    Phase::Prompting { .. } => Vec::new(),
                    Phase::Idle => {
                        entry.phase = Phase::Prompting { request_id };
                        vec![Effect::InvokePrompt { code, request_id }]
                    }
                }
            }
            Event::PromptFinished {
                code,
                request_id,
                granted,
            } => {
                let entry = self.entries.entry(code).or_default();
                if entry.phase != (Phase::Prompting { request_id }) {
                    return Vec::new();
                }
                entry.phase = Phase::Idle;
                entry.state = if granted {
                    PermissionState::Granted
                } else {
                    PermissionState::Denied
                };
                vec![Effect::CompleteKind {
                    code,
                    state: entry.state,
                }]
            }
            Event::CancelAll => {
                let mut had_prompt = false;
                for entry in self.entries.values_mut() {
                    if matches!(entry.phase, Phase::Prompting { .. }) {
                        entry.phase = Phase::Idle;
                        entry.state = PermissionState::Unknown;
                        had_prompt = true;
                    }
                }
                if had_prompt {
                    vec![Effect::CompleteAll {
                        state: PermissionState::Unknown,
                    }]
                } else {
                    Vec::new()
                }
            }
        }
    }
}

type Callback = Box<dyn FnOnce(PermissionState) + Send + 'static>;
const CACHE_LEN: usize = 16;
const CACHE_LEN_MAX_CODE: i32 = CACHE_LEN as i32;

static CACHE: [AtomicI32; CACHE_LEN] = [const { AtomicI32::new(0) }; CACHE_LEN];
static REQ_CB: AtomicUsize = AtomicUsize::new(0);
static CHECK_CB: AtomicUsize = AtomicUsize::new(0);
static WAKE_CB: AtomicUsize = AtomicUsize::new(0);
static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);

struct Registry {
    machine: Machine,
    callbacks: HashMap<i32, Vec<Callback>>,
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| {
        Mutex::new(Registry {
            machine: Machine::default(),
            callbacks: HashMap::new(),
        })
    })
}

fn lock_registry() -> MutexGuard<'static, Registry> {
    match registry().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn cache_store(code: i32, state: PermissionState) {
    if (0..CACHE_LEN_MAX_CODE).contains(&code) {
        CACHE[code as usize].store(state.code(), Ordering::Release);
    }
}

fn cache_load(code: i32) -> PermissionState {
    if (0..CACHE_LEN_MAX_CODE).contains(&code) {
        PermissionState::from_code(CACHE[code as usize].load(Ordering::Acquire))
    } else {
        PermissionState::Unknown
    }
}

fn wake_host() {
    let cb = WAKE_CB.load(Ordering::Acquire);
    if cb != 0 {
        let f: extern "C" fn() = unsafe { std::mem::transmute(cb) };
        f();
    }
}

/// Runs machine effects outside the registry lock, draining and invoking callbacks.
fn apply_effects(effects: Vec<Effect>) -> bool {
    let mut any_completed = false;
    for effect in effects {
        match effect {
            Effect::InvokePrompt { .. } => {}
            Effect::CompleteKind { code, state } => {
                cache_store(code, state);
                let callbacks = {
                    let mut reg = lock_registry();
                    reg.callbacks.remove(&code).unwrap_or_default()
                };
                if !callbacks.is_empty() {
                    any_completed = true;
                }
                for cb in callbacks {
                    cb(state);
                }
            }
            Effect::CompleteAll { state } => {
                for i in 1..CACHE_LEN {
                    CACHE[i].store(0, Ordering::Release);
                }
                let groups: Vec<Vec<Callback>> = {
                    let mut reg = lock_registry();
                    reg.callbacks.drain().map(|(_, v)| v).collect()
                };
                for group in groups {
                    for cb in group {
                        any_completed = true;
                        cb(state);
                    }
                }
            }
        }
    }
    any_completed
}

fn start_prompt_effect(effects: &[Effect]) -> Option<(i32, u64)> {
    effects.iter().find_map(|e| match e {
        Effect::InvokePrompt { code, request_id } => Some((*code, *request_id)),
        _ => None,
    })
}

fn run_prompt_and_complete(code: i32, request_id: u64, req_cb: usize) {
    let dispatched = if req_cb != 0 {
        let f: extern "C" fn(i32, i64) -> i32 = unsafe { std::mem::transmute(req_cb) };
        f(code, request_id as i64) == 1
    } else {
        false
    };
    if !dispatched {
        // Bridge missing or failed to dispatch: finish only if this attempt is still in flight
        // (a synchronous completion inside `req_cb` already advanced the machine to Idle).
        let effects = lock_registry().machine.step(Event::PromptFinished {
            code,
            request_id,
            granted: false,
        });
        let completed = apply_effects(effects);
        if completed {
            wake_host();
        }
    }
}

/// Current cached runtime permission status. On non-OHOS production builds returns
/// [`PermissionState::Granted`] (permissions are negotiated by native media/OS APIs). On OHOS a
/// synchronous `checkAccessTokenSync` query through the host bridge refreshes `Unknown` entries.
#[must_use]
pub fn state(kind: PermissionKind) -> PermissionState {
    #[cfg(all(not(target_env = "ohos"), not(test)))]
    {
        let _ = kind;
        PermissionState::Granted
    }
    #[cfg(any(target_env = "ohos", test))]
    {
        let code = kind.code();
        let check_cb = CHECK_CB.load(Ordering::Acquire);
        if check_cb != 0 {
            let f: extern "C" fn(i32) -> i32 = unsafe { std::mem::transmute(check_cb) };
            let state = PermissionState::from_code(f(code));
            if state != PermissionState::Unknown {
                lock_registry().machine.step(Event::Observed { code, state });
                cache_store(code, state);
                return state;
            }
        }
        cache_load(code)
    }
}

/// Requests runtime permission and delivers the final status to `callback` (outside locks).
///
/// Returns immediately (and runs `callback` before returning) when access is already granted.
/// Multiple concurrent callers for the same kind share one OS prompt. On non-OHOS production
/// targets invokes `callback(PermissionState::Granted)` synchronously.
pub fn request(kind: PermissionKind, callback: impl FnOnce(PermissionState) + Send + 'static) {
    #[cfg(all(not(target_env = "ohos"), not(test)))]
    {
        callback(PermissionState::Granted);
    }
    #[cfg(any(target_env = "ohos", test))]
    {
        let boxed: Callback = Box::new(callback);
        if state(kind) == PermissionState::Granted {
            boxed(PermissionState::Granted);
            return;
        }
        let code = kind.code();
        let req_cb = REQ_CB.load(Ordering::Acquire);
        let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed).max(1);
        let effects = {
            let mut reg = lock_registry();
            reg.callbacks.entry(code).or_default().push(boxed);
            reg.machine.step(Event::BeginPrompt {
                code,
                request_id: req_id,
            })
        };
        if let Some((start_code, start_id)) = start_prompt_effect(&effects) {
            run_prompt_and_complete(start_code, start_id, req_cb);
        }
    }
}

/// C++ bridge callback signature `extern "C" fn(kind: i32, request_id: i64) -> i32` (`1` = dispatched)
/// and synchronous check `extern "C" fn(kind: i32) -> i32` (`0` unknown, `1` granted, `2` denied),
/// plus an optional thread-safe frame wake hook `extern "C" fn()`.
#[cfg(any(target_env = "ohos", test))]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_permission_set_bridge(
    req_cb: usize,
    check_cb: usize,
    wake_cb: usize,
) {
    if req_cb != 0 {
        REQ_CB.store(req_cb, Ordering::Release);
    }
    CHECK_CB.store(check_cb, Ordering::Release);
    if wake_cb != 0 {
        WAKE_CB.store(wake_cb, Ordering::Release);
    }
}

/// Called by C++ `libentry.so` from `NativeBridge.completeOhosRuntimePermission` on the UI thread.
#[cfg(any(target_env = "ohos", test))]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_permission_result(kind: i32, request_id: i64, granted: i32) {
    if request_id < 0 {
        return;
    }
    let effects = lock_registry().machine.step(Event::PromptFinished {
        code: kind,
        request_id: request_id as u64,
        granted: granted == 1,
    });
    let completed = apply_effects(effects);
    if completed {
        wake_host();
    }
}

#[cfg(test)]
pub(crate) fn test_reset_bridge() {
    let effects = lock_registry().machine.step(Event::CancelAll);
    let _ = apply_effects(effects);
    lock_registry().callbacks.clear();
    lock_registry().machine = Machine::default();
    for slot in &CACHE {
        slot.store(0, Ordering::Release);
    }
    REQ_CB.store(0, Ordering::Release);
    CHECK_CB.store(0, Ordering::Release);
    WAKE_CB.store(0, Ordering::Release);
}

#[cfg(test)]
#[path = "permission_tests.rs"]
mod tests;
