use super::*;

#[test]
fn ohos_status_classification_and_vpn_flags() {
    let wifi = classify_status(true, false, &[BEARER_WIFI], &[NETCAP_VALIDATED]);
    assert!(wifi.online && !wifi.expensive && wifi.kind == NetworkKind::Wifi);

    let cell = classify_status(true, true, &[BEARER_CELLULAR], &[NETCAP_VALIDATED]);
    assert!(cell.online && cell.expensive && cell.kind == NetworkKind::Cellular);

    let offline = classify_status(false, false, &[BEARER_WIFI], &[]);
    assert!(!offline.online && offline.kind == NetworkKind::Offline);

    // VPN bearer maps to Other with is_vpn flag reported by helper.
    let vpn = classify_status(true, true, &[BEARER_VPN], &[]);
    assert!(vpn.online && vpn.kind == NetworkKind::Other);
    assert!(is_vpn_bearer(&[BEARER_VPN]) && !is_vpn_bearer(&[BEARER_WIFI]));

    let wired = classify_status(true, false, &[BEARER_ETHERNET], &[]);
    assert_eq!(wired.kind, NetworkKind::Wired);

    assert!(is_validated(&[NETCAP_VALIDATED]));
    assert!(!is_validated(&[NETCAP_NOT_METERED]));
}
