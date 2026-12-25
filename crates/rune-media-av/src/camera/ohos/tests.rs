use super::profiles::{choose_profile_index, default_device_index, position_from_raw};
use crate::camera::CameraPosition;

#[test]
fn profile_choice_matches_target_and_penalizes_distortion() {
    let candidates = [(640, 480), (1280, 720), (1920, 1080), (1440, 1080)];
    assert_eq!(choose_profile_index(&candidates, Some(1280), Some(720)), Some(1));
    assert_eq!(choose_profile_index(&candidates, None, None), Some(1));
    assert_eq!(choose_profile_index(&candidates, Some(1920), Some(1080)), Some(2));
    assert_eq!(choose_profile_index(&[], Some(640), Some(480)), None);
}

#[test]
fn default_device_prefers_rear_then_front() {
    assert_eq!(default_device_index(&[2, 1]), Some(1));
    assert_eq!(default_device_index(&[2, 0]), Some(0));
    assert_eq!(default_device_index(&[0, 2]), Some(1));
    assert_eq!(default_device_index(&[]), None);
    assert_eq!(position_from_raw(1), CameraPosition::Back);
    assert_eq!(position_from_raw(2), CameraPosition::Front);
    assert_eq!(position_from_raw(99), CameraPosition::Unknown);
}
