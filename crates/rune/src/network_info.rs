//! Host network reachability and local IP snapshots. On OpenHarmony backed by the NetManager
//! monitor (`NetworkStatus` also flows into `Cx::network_status` and `App::on_network_change`).

pub use rune_core::network::{NetworkKind, NetworkStatus};
pub use rune_host::platform::network::ohos::OhosNetworkDetails;

/// Current cross-platform network status from the OHOS NetManager monitor (`UNKNOWN` off OHOS).
#[must_use]
pub fn status() -> NetworkStatus {
    #[cfg(any(target_env = "ohos", test))]
    {
        crate::platform::ohos_ext::network::status()
    }
    #[cfg(all(not(target_env = "ohos"), not(test)))]
    {
        NetworkStatus::default()
    }
}

/// Full OHOS network details snapshot (interface name, VPN/metered/validated flags, local IPs).
#[must_use]
pub fn details() -> OhosNetworkDetails {
    #[cfg(any(target_env = "ohos", test))]
    {
        crate::platform::ohos_ext::network::details()
    }
    #[cfg(all(not(target_env = "ohos"), not(test)))]
    {
        OhosNetworkDetails::default()
    }
}

/// Trackable local IPv4 addresses on the default interface (useful for SIP/RTP host candidates).
#[must_use]
pub fn local_ipv4() -> Vec<std::net::Ipv4Addr> {
    details().ipv4
}

/// Trackable local IPv6 addresses on the default interface.
#[must_use]
pub fn local_ipv6() -> Vec<std::net::Ipv6Addr> {
    details().ipv6
}
