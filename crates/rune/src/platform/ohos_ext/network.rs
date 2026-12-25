//! OpenHarmony network reachability, bearer/IP metadata and change callbacks via NetManager NDK
//! (`libnet_connection.so`).
//!
//! Pure string/IP/status logic compiles on host test targets. On OHOS a default-network callback
//! registered once via `OH_NetConn_RegisterDefaultNetConnCallback` flips an atomic `DIRTY` flag
//! and wakes the OHOS host (thread-safe `uv_async` wake). Refresh (`HasDefaultNet` /
//! `GetNetCapabilities` / `GetConnectionProperties` getters) runs on the UI thread at frame start
//! only when `DIRTY` is set, then pushes `RuntimeCore::set_network_status` (and path-generation
//! notifications for same-kind IP/VPN changes) so `Cx::network_status` and `App::on_network_change`
//! update with zero idle work.

#![allow(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub use rune_core::network::{NetworkKind, NetworkStatus};

pub use rune_host::platform::network::ohos::OhosNetworkDetails;

/// Whether an IP is a non-loopback, non-link-local unicast address suitable for peer binding.
#[cfg(any(target_env = "ohos", test))]
fn is_trackable_unicast(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_unspecified()
                && !v4.is_broadcast()
                && !v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && (v6.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

/// Converts a fixed-size NUL-padded C char buffer to a Rust `String` without reading past it.
#[cfg(any(target_env = "ohos", test))]
pub(crate) fn fixed_cstr(raw: &[i8]) -> String {
    let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let bytes: Vec<u8> = raw[..len].iter().map(|&b| b as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Parses an IP string and keeps only trackable unicast addresses.
#[cfg(any(target_env = "ohos", test))]
pub(crate) fn parse_unicast_ip(text: &str) -> Option<IpAddr> {
    let ip: IpAddr = text.trim().parse().ok()?;
    is_trackable_unicast(ip).then_some(ip)
}

#[cfg(target_env = "ohos")]
mod imp {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    use rune_host::platform::network::ohos::{
        BEARER_CELLULAR, classify_status, is_validated, is_vpn_bearer,
    };
    use rune_host::platform::network::{pack_status, unpack_status};

    const MAX_ADDR_SIZE: usize = 32;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct NetHandle {
        pub net_id: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct NetCapabilities {
        pub link_up_kbps: u32,
        pub link_down_kbps: u32,
        pub net_caps: [i32; 32],
        pub net_caps_size: i32,
        pub bearer_types: [i32; 32],
        pub bearer_types_size: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct NetAddr {
        pub family: u8,
        pub prefixlen: u8,
        pub port: u8,
        pub address: [i8; 256],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct NetRoute {
        pub iface: [i8; 256],
        pub destination: NetAddr,
        pub gateway: NetAddr,
        pub has_gateway: i32,
        pub is_default_route: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HttpProxy {
        pub host: [i8; 256],
        pub exclusion_list: [[i8; 256]; 256],
        pub exclusion_list_size: i32,
        pub port: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ConnectionProperties {
        pub iface_name: [i8; 256],
        pub domain: [i8; 256],
        pub tcp_buffer_sizes: [i8; 256],
        pub mtu: u16,
        pub net_addr_list: [NetAddr; MAX_ADDR_SIZE],
        pub net_addr_list_size: i32,
        pub dns_list: [NetAddr; MAX_ADDR_SIZE],
        pub dns_list_size: i32,
        pub route_list: [NetRoute; 64],
        pub route_list_size: i32,
        pub http_proxy: HttpProxy,
    }

    type CbHandle = extern "C" fn(*mut NetHandle);
    type CbCaps = extern "C" fn(*mut NetHandle, *mut NetCapabilities);
    type CbProps = extern "C" fn(*mut NetHandle, *mut ConnectionProperties);
    type CbNone = extern "C" fn();
    type CbBlock = extern "C" fn(*mut NetHandle, bool);

    #[repr(C)]
    pub struct NetConnCallback {
        pub on_available: Option<CbHandle>,
        pub on_caps_change: Option<CbCaps>,
        pub on_props_change: Option<CbProps>,
        pub on_lost: Option<CbHandle>,
        pub on_unavailable: Option<CbNone>,
        pub on_block_status: Option<CbBlock>,
    }

    const _: () = {
        assert!(std::mem::size_of::<NetHandle>() == 4);
        assert!(std::mem::size_of::<NetCapabilities>() == 272);
        assert!(std::mem::size_of::<NetAddr>() == 259);
        assert!(std::mem::size_of::<NetRoute>() == 784);
        assert!(std::mem::size_of::<HttpProxy>() == 65_800);
        assert!(std::mem::size_of::<ConnectionProperties>() == 133_336);
        assert!(std::mem::size_of::<NetConnCallback>() == 48);
    };

    #[link(name = "net_connection")]
    unsafe extern "C" {
        fn OH_NetConn_HasDefaultNet(has_default_net: *mut i32) -> i32;
        fn OH_NetConn_GetDefaultNet(net_handle: *mut NetHandle) -> i32;
        fn OH_NetConn_IsDefaultNetMetered(is_metered: *mut i32) -> i32;
        fn OH_NetConn_GetConnectionProperties(
            net_handle: *mut NetHandle,
            prop: *mut ConnectionProperties,
        ) -> i32;
        fn OH_NetConn_GetNetCapabilities(
            net_handle: *mut NetHandle,
            caps: *mut NetCapabilities,
        ) -> i32;
        fn OH_NetConn_RegisterDefaultNetConnCallback(
            callback: *mut NetConnCallback,
            callback_id: *mut u32,
        ) -> i32;
    }

    static STARTED: AtomicBool = AtomicBool::new(false);
    static DIRTY: AtomicBool = AtomicBool::new(true);
    static GEN: AtomicU64 = AtomicU64::new(0);
    static STATUS_BITS: AtomicU32 = AtomicU32::new(0);
    static CALLBACK_ID: AtomicU32 = AtomicU32::new(0);

    fn details_slot() -> &'static Mutex<OhosNetworkDetails> {
        static SLOT: OnceLock<Mutex<OhosNetworkDetails>> = OnceLock::new();
        SLOT.get_or_init(|| Mutex::new(OhosNetworkDetails::default()))
    }

    fn mark_dirty() {
        DIRTY.store(true, Ordering::Release);
        crate::platform::ohos::wake_ohos_host_now();
    }

    extern "C" fn on_available(_h: *mut NetHandle) {
        mark_dirty();
    }
    extern "C" fn on_caps(_h: *mut NetHandle, _c: *mut NetCapabilities) {
        mark_dirty();
    }
    extern "C" fn on_props(_h: *mut NetHandle, _p: *mut ConnectionProperties) {
        mark_dirty();
    }
    extern "C" fn on_lost(_h: *mut NetHandle) {
        mark_dirty();
    }
    extern "C" fn on_unavailable() {
        mark_dirty();
    }
    extern "C" fn on_block(_h: *mut NetHandle, _blocked: bool) {
        mark_dirty();
    }

    fn bounded_len(n: i32) -> usize {
        (n.max(0) as usize).min(MAX_ADDR_SIZE)
    }

    fn refresh_now() {
        let mut has_default: i32 = 0;
        let mut metered: i32 = 0;
        let mut out = OhosNetworkDetails::default();
        let mut bearers: [i32; 32] = [0; 32];
        let mut caps: [i32; 32] = [0; 32];
        let mut n_bearers = 0usize;
        let mut n_caps = 0usize;

        let has_ok = unsafe { OH_NetConn_HasDefaultNet(&mut has_default) } == 0;
        let mut handle = NetHandle::default();
        let handle_ok = has_ok
            && has_default != 0
            && unsafe { OH_NetConn_GetDefaultNet(&mut handle) } == 0;

        if handle_ok {
            unsafe { OH_NetConn_IsDefaultNetMetered(&mut metered) };
            let mut nc = NetCapabilities {
                link_up_kbps: 0,
                link_down_kbps: 0,
                net_caps: [0; 32],
                net_caps_size: 0,
                bearer_types: [0; 32],
                bearer_types_size: 0,
            };
            if unsafe { OH_NetConn_GetNetCapabilities(&mut handle, &mut nc) } == 0 {
                n_bearers = bounded_len(nc.bearer_types_size);
                bearers[..n_bearers].copy_from_slice(&nc.bearer_types[..n_bearers]);
                n_caps = bounded_len(nc.net_caps_size).min(32);
                caps[..n_caps].copy_from_slice(&nc.net_caps[..n_caps]);
            }
            let mut props = ConnectionProperties {
                iface_name: [0; 256],
                domain: [0; 256],
                tcp_buffer_sizes: [0; 256],
                mtu: 0,
                net_addr_list: [NetAddr { family: 0, prefixlen: 0, port: 0, address: [0; 256] }; MAX_ADDR_SIZE],
                net_addr_list_size: 0,
                dns_list: [NetAddr { family: 0, prefixlen: 0, port: 0, address: [0; 256] }; MAX_ADDR_SIZE],
                dns_list_size: 0,
                route_list: [NetRoute {
                    iface: [0; 256],
                    destination: NetAddr { family: 0, prefixlen: 0, port: 0, address: [0; 256] },
                    gateway: NetAddr { family: 0, prefixlen: 0, port: 0, address: [0; 256] },
                    has_gateway: 0,
                    is_default_route: 0,
                }; 64],
                route_list_size: 0,
                http_proxy: HttpProxy {
                    host: [0; 256],
                    exclusion_list: [[0; 256]; 256],
                    exclusion_list_size: 0,
                    port: 0,
                },
            };
            if unsafe { OH_NetConn_GetConnectionProperties(&mut handle, &mut props) } == 0 {
                out.iface_name = fixed_cstr(&props.iface_name);
                for item in props.net_addr_list.iter().take(bounded_len(props.net_addr_list_size)) {
                    let text = fixed_cstr(&item.address);
                    match parse_unicast_ip(&text) {
                        Some(IpAddr::V4(v4)) => {
                            if !out.ipv4.contains(&v4) {
                                out.ipv4.push(v4);
                            }
                        }
                        Some(IpAddr::V6(v6)) => {
                            if !out.ipv6.contains(&v6) {
                                out.ipv6.push(v6);
                            }
                        }
                        None => {}
                    }
                }
            }
        }

        let online = handle_ok;
        let is_metered = metered != 0;
        out.status = classify_status(online, is_metered, &bearers[..n_bearers], &caps[..n_caps]);
        out.metered = is_metered;
        out.is_vpn = is_vpn_bearer(&bearers[..n_bearers]);
        out.validated = is_validated(&caps[..n_caps]);

        let changed_status = pack_status(Some(out.status)) != STATUS_BITS.load(Ordering::Acquire);
        let mut slot = match details_slot().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let changed_ips = slot.ipv4 != out.ipv4 || slot.ipv6 != out.ipv6 || slot.iface_name != out.iface_name;
        if changed_status || changed_ips || GEN.load(Ordering::Acquire) == 0 {
            STATUS_BITS.store(pack_status(Some(out.status)), Ordering::Release);
            *slot = out;
            GEN.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub(super) fn ensure_started() {
        if STARTED.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut cb = NetConnCallback {
            on_available: Some(on_available),
            on_caps_change: Some(on_caps),
            on_props_change: Some(on_props),
            on_lost: Some(on_lost),
            on_unavailable: Some(on_unavailable),
            on_block_status: Some(on_block),
        };
        let mut cb_id: u32 = 0;
        let rc = unsafe { OH_NetConn_RegisterDefaultNetConnCallback(&mut cb, &mut cb_id) };
        if rc == 0 {
            CALLBACK_ID.store(cb_id, Ordering::Release);
        }
        DIRTY.store(false, Ordering::Release);
        refresh_now();
    }

    pub(super) fn pending_change(last_gen: u64) -> Option<(NetworkStatus, u64)> {
        ensure_started();
        if DIRTY.swap(false, Ordering::AcqRel) {
            refresh_now();
        }
        let watch_gen = GEN.load(Ordering::Acquire);
        if watch_gen == 0 || watch_gen == last_gen {
            return None;
        }
        unpack_status(STATUS_BITS.load(Ordering::Acquire)).map(|st| (st, watch_gen))
    }

    pub(super) fn current_details() -> OhosNetworkDetails {
        ensure_started();
        if DIRTY.swap(false, Ordering::AcqRel) {
            refresh_now();
        }
        details_slot()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    #[allow(dead_code)]
    pub(super) fn is_cellular_only(bearer_types: &[i32]) -> bool {
        bearer_types.contains(&BEARER_CELLULAR) && !bearer_types.contains(&rune_host::platform::network::ohos::BEARER_WIFI)
    }
}

/// Current cross-platform network status reported by the OHOS monitor (`UNKNOWN` off OHOS).
#[must_use]
pub fn status() -> NetworkStatus {
    #[cfg(target_env = "ohos")]
    {
        imp::current_details().status
    }
    #[cfg(not(target_env = "ohos"))]
    {
        NetworkStatus::default()
    }
}

/// Full OHOS network details snapshot (interface name, VPN/metered/validated flags, local IPs).
#[must_use]
pub fn details() -> OhosNetworkDetails {
    #[cfg(target_env = "ohos")]
    {
        imp::current_details()
    }
    #[cfg(not(target_env = "ohos"))]
    {
        OhosNetworkDetails::default()
    }
}

#[cfg(target_env = "ohos")]
pub(crate) fn pending_network_change(last_gen: u64) -> Option<(NetworkStatus, u64)> {
    imp::pending_change(last_gen)
}

#[cfg(not(target_env = "ohos"))]
pub(crate) fn pending_network_change(_last_gen: u64) -> Option<(NetworkStatus, u64)> {
    None
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
