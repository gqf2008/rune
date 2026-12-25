//! Pure OpenHarmony NetManager reachability classification (`NetConn_NetCapabilities` values).

use rune_core::network::NetworkKind;
pub use rune_core::network::NetworkStatus;

/// Detailed OHOS network snapshot including transport metadata and unicast local IPs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OhosNetworkDetails {
    /// Cross-platform reachability status.
    pub status: NetworkStatus,
    /// Active interface name (for example `wlan0`), empty when unknown.
    pub iface_name: String,
    /// Whether the active bearer set contains a VPN tunnel.
    pub is_vpn: bool,
    /// Whether the system marks the default network metered/expensive.
    pub metered: bool,
    /// Whether NetCapabilities marks the network validated.
    pub validated: bool,
    /// Trackable local IPv4 addresses on the default interface.
    pub ipv4: Vec<std::net::Ipv4Addr>,
    /// Trackable local IPv6 addresses on the default interface.
    pub ipv6: Vec<std::net::Ipv6Addr>,
}

/// `NetConn_NetBearerType` values from `net_connection_type.h`.
pub const BEARER_CELLULAR: i32 = 0;
pub const BEARER_WIFI: i32 = 1;
pub const BEARER_BLUETOOTH: i32 = 2;
pub const BEARER_ETHERNET: i32 = 3;
pub const BEARER_VPN: i32 = 4;

/// `NetConn_NetCap` values from `net_connection_type.h`.
pub const NETCAP_NOT_METERED: i32 = 11;
pub const NETCAP_VALIDATED: i32 = 16;

/// Maps NetManager default-net facts into the cross-platform [`NetworkStatus`].
#[must_use]
pub fn classify_status(
    has_default: bool,
    metered: bool,
    bearer_types: &[i32],
    _net_caps: &[i32],
) -> NetworkStatus {
    if !has_default {
        return NetworkStatus::OFFLINE;
    }
    let has = |b: i32| bearer_types.contains(&b);
    let kind = if has(BEARER_WIFI) {
        NetworkKind::Wifi
    } else if has(BEARER_CELLULAR) {
        NetworkKind::Cellular
    } else if has(BEARER_ETHERNET) {
        NetworkKind::Wired
    } else if has(BEARER_VPN) || has(BEARER_BLUETOOTH) {
        NetworkKind::Other
    } else if bearer_types.is_empty() {
        NetworkKind::Unknown
    } else {
        NetworkKind::Other
    };
    NetworkStatus::new(true, metered, false, kind)
}

/// Whether the active bearer set contains a VPN tunnel.
#[must_use]
pub fn is_vpn_bearer(bearer_types: &[i32]) -> bool {
    bearer_types.contains(&BEARER_VPN)
}

/// Whether NetCapabilities carries `NETCONN_NET_CAPABILITY_VALIDATED`.
#[must_use]
pub fn is_validated(net_caps: &[i32]) -> bool {
    net_caps.contains(&NETCAP_VALIDATED)
}

#[cfg(test)]
#[path = "ohos_tests.rs"]
mod tests;
