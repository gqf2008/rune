use super::*;

#[test]
fn fixed_cstr_and_unicast_filter_handle_edge_cases() {
    let mut raw = [0i8; 16];
    for (i, b) in b"192.168.1.9".iter().enumerate() {
        raw[i] = *b as i8;
    }
    assert_eq!(fixed_cstr(&raw), "192.168.1.9");

    let full = [b'a' as i8; 16];
    assert_eq!(fixed_cstr(&full).len(), 16);

    assert_eq!(parse_unicast_ip("10.0.0.5"), Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
    assert_eq!(parse_unicast_ip("127.0.0.1"), None);
    assert_eq!(parse_unicast_ip("169.254.1.2"), None);
    assert_eq!(parse_unicast_ip("0.0.0.0"), None);
    assert_eq!(parse_unicast_ip("fe80::1"), None);
    assert_eq!(parse_unicast_ip("  2001:db8::42  "), Some(IpAddr::V6("2001:db8::42".parse().unwrap())));
    assert_eq!(parse_unicast_ip("not-an-ip"), None);

    // Off-OHOS public helpers return safe defaults without touching NDK.
    assert!(crate::network_info::local_ipv4().is_empty() || cfg!(target_env = "ohos"));
}

#[test]
fn host_ohos_classifier_maps_bearers_metering_and_vpn() {
    use rune_host::platform::network::ohos::{
        BEARER_CELLULAR, BEARER_VPN, BEARER_WIFI, NETCAP_VALIDATED, classify_status, is_validated, is_vpn_bearer,
    };
    let wifi = classify_status(true, false, &[BEARER_WIFI], &[NETCAP_VALIDATED]);
    assert!(wifi.online && !wifi.expensive);
    let cell = classify_status(true, true, &[BEARER_CELLULAR], &[NETCAP_VALIDATED]);
    assert!(cell.online && cell.expensive);
    let offline = classify_status(false, false, &[BEARER_WIFI], &[]);
    assert!(!offline.online);
    assert!(is_vpn_bearer(&[BEARER_VPN]) && !is_vpn_bearer(&[BEARER_WIFI]));
    assert!(is_validated(&[NETCAP_VALIDATED]) && !is_validated(&[]));
}
