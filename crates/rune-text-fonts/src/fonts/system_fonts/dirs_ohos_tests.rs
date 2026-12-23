use std::path::PathBuf;

use super::{font_file_name, ohos_font_dirs};

#[test]
fn ohos_font_dirs_cover_harmonyos_system_and_sandbox_locations() {
    let dirs = ohos_font_dirs();
    for expected in [
        "/system/fonts",
        "/system/etc/font",
        "/sys_prod/etc/fonts",
        "/data/local/fonts",
    ] {
        assert!(dirs.contains(&expected), "missing {expected} in {dirs:?}");
    }
    assert_eq!(dirs.len(), 4);
    for dir in dirs {
        assert!(dir.starts_with('/') && !dir.ends_with('/'));
    }

    for sample in [
        PathBuf::from("/system/fonts/HarmonyOS_Sans.ttf"),
        PathBuf::from("/system/etc/font/NotoSansCJK-Regular.ttc"),
        PathBuf::from("/sys_prod/etc/fonts/HarmonyOS_Sans_SC.otf"),
    ] {
        assert!(font_file_name(&sample).is_some(), "should load {sample:?}");
    }
}
