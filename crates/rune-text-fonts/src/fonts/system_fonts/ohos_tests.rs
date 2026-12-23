use super::{family_cache_key, noto_script_fragment, script_fallback_files_in, sorted_scripts};
use std::path::PathBuf;

#[test]
fn family_cache_key_strips_spaces_and_dots_and_lowercases() {
    assert_eq!(family_cache_key("HarmonyOS Sans SC"), "harmonyossanssc");
    assert_eq!(family_cache_key("  Noto Sans Mono "), "notosansmono");
    assert_eq!(family_cache_key("Font.Config"), "fontconfig");
}

#[test]
fn noto_script_fragments_cover_common_scripts_and_skip_unknown() {
    assert_eq!(noto_script_fragment(b"Arab"), Some("notosansarabic"));
    assert_eq!(noto_script_fragment(b"Cyrl"), Some("notosanscyrillic"));
    assert_eq!(noto_script_fragment(b"Zzzz"), None);
}

#[test]
fn per_script_fallback_files_never_mix_other_scripts_or_emoji() {
    // Synthetic normalized catalog names (`font_file_name` rules).
    let catalog = vec![
        ("harmonyos_sans.ttf".to_owned(), PathBuf::from("/fonts/HarmonyOS_Sans.ttf")),
        ("harmonyos_sans_sc.ttf".to_owned(), PathBuf::from("/fonts/HarmonyOS_Sans_SC.ttf")),
        ("notosansarabic-regular.ttf".to_owned(), PathBuf::from("/fonts/NotoSansArabic-Regular.ttf")),
        ("notosansgreek-regular.ttf".to_owned(), PathBuf::from("/fonts/NotoSansGreek-Regular.ttf")),
        ("hmoscoloremojicompat.ttf".to_owned(), PathBuf::from("/fonts/HMOSColorEmojiCompat.ttf")),
    ];
    let greek = script_fallback_files_in(b"Grek", &catalog);
    assert_eq!(greek, vec![PathBuf::from("/fonts/NotoSansGreek-Regular.ttf")]);
    let arab = script_fallback_files_in(b"Arab", &catalog);
    assert_eq!(arab, vec![PathBuf::from("/fonts/NotoSansArabic-Regular.ttf")]);
    let han = script_fallback_files_in(b"Hani", &catalog);
    assert_eq!(han, vec![PathBuf::from("/fonts/HarmonyOS_Sans_SC.ttf")], "per-script Han list has no emoji or Arabic");
}

#[test]
fn sorted_scripts_skips_neutral_emoji_and_dedups() {
    let scripts = sorted_scripts(&['中', '😀', '中']);
    assert_eq!(scripts, vec![*b"Hani"]);
}
