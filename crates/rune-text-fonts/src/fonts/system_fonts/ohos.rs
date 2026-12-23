//! OpenHarmony / HarmonyOS NEXT system font backend.
//!
//! HarmonyOS sandboxes ship no `libfontconfig` and no `/etc/fonts`, so this backend resolves
//! families directly against the `/system/fonts` directory catalog discovered by `dirs.rs`.
//! Common CSS generic names and HarmonyOS families map to their exact font files; CJK, emoji,
//! math and non-Latin scripts fall back to HarmonyOS Sans SC/TC, HMOS Color Emoji, DejaVu Math
//! and the matching `Noto Sans <Script>` file already installed under `/system/fonts`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use rune_font::{FontRef, face_count, name_id};

use super::installed::{RawFamily, clamp_weight};
use super::{blobs, system_fonts_enabled};
use crate::fonts::fallback;

const MAX_CACHE_ENTRIES: usize = 128;

/// Bounded path-list cache (clears when full rather than growing unbounded).
struct PathListCache<K: Eq + std::hash::Hash> {
    map: Mutex<HashMap<K, Vec<PathBuf>>>,
}

impl<K: Eq + std::hash::Hash> Default for PathListCache<K> {
    fn default() -> Self {
        Self { map: Mutex::new(HashMap::new()) }
    }
}

impl<K: Eq + std::hash::Hash + Clone> PathListCache<K> {
    fn get<Q>(&self, key: &Q) -> Option<Vec<PathBuf>>
    where
        K: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq + ?Sized,
    {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
    }

    fn insert(&self, key: K, value: &[PathBuf]) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_CACHE_ENTRIES && !map.contains_key(&key) {
            map.clear();
        }
        map.insert(key, value.to_vec());
    }
}

fn family_cache() -> &'static PathListCache<String> {
    static CACHE: OnceLock<PathListCache<String>> = OnceLock::new();
    CACHE.get_or_init(PathListCache::default)
}

fn fallback_cache() -> &'static PathListCache<[u8; 4]> {
    static CACHE: OnceLock<PathListCache<[u8; 4]>> = OnceLock::new();
    CACHE.get_or_init(PathListCache::default)
}

fn push_unique(out: &mut Vec<PathBuf>, paths: impl IntoIterator<Item = PathBuf>) {
    for path in paths {
        if !out.contains(&path) {
            out.push(path);
        }
    }
}

/// Exact catalog lookup by normalized filename fragment (`font_file_name` rules).
fn match_fragment_in(catalog: &[(String, PathBuf)], fragment: &str) -> Vec<PathBuf> {
    catalog
        .iter()
        .filter(|(name, _)| {
            if name.contains(fragment) {
                return true;
            }
            // `font_file_name` keeps underscores and brackets (e.g. `harmonyos_sans_scttf`),
            // whereas CSS/file fragments omit them: compare compact ASCII letters+digits.
            let compact: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            compact.contains(fragment)
        })
        .map(|(_, path)| path.clone())
        .collect()
}

fn files_matching_fragment(fragment: &str) -> Vec<PathBuf> {
    match_fragment_in(super::dirs::font_file_catalog(), fragment)
}

fn first_nonempty_in(catalog: &[(String, PathBuf)], fragments: &[&str]) -> Vec<PathBuf> {
    for fragment in fragments {
        let found = match_fragment_in(catalog, fragment);
        if !found.is_empty() {
            return found.into_iter().take(2).collect();
        }
    }
    Vec::new()
}

fn first_nonempty(fragments: &[&str]) -> Vec<PathBuf> {
    for fragment in fragments {
        let found = files_matching_fragment(fragment);
        if !found.is_empty() {
            return found.into_iter().take(2).collect();
        }
    }
    Vec::new()
}

pub fn emoji_files() -> Vec<PathBuf> {
    if !system_fonts_enabled() {
        return Vec::new();
    }
    if let Some(cached) = family_cache().get("\u{0}emoji") {
        return cached;
    }
    let mut out = files_matching_fragment("hmoscoloremojicompat");
    push_unique(&mut out, files_matching_fragment("hmoscoloremojiflags"));
    if out.is_empty() {
        push_unique(&mut out, first_nonempty(&["notocoloremoji"]));
    }
    out.truncate(4);
    family_cache().insert("\u{0}emoji".to_owned(), &out);
    out
}

pub fn try_cached_emoji_files() -> Option<Vec<PathBuf>> {
    if !system_fonts_enabled() {
        return Some(Vec::new());
    }
    family_cache().get("\u{0}emoji")
}

fn family_cache_key(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.trim().chars() {
        if !ch.is_whitespace() && ch != '.' {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

/// Resolves one requested family name to system font files on HarmonyOS.
fn resolve_family_files(name: &str) -> Vec<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() || !system_fonts_enabled() {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let out = match lower.as_str() {
        "sans-serif" | "system-ui" | "ui-sans-serif" | "sans" | "harmonyos sans" => {
            first_nonempty(&["harmonyossansttf", "harmonyossansscttf"])
        }
        "harmonyos sans sc" => first_nonempty(&["harmonyossansscttf"]),
        "harmonyos sans tc" => first_nonempty(&["harmonyossanstcttf"]),
        "monospace" | "ui-monospace" => {
            first_nonempty(&["notosansmono", "dejavusansmono", "harmonyossansttf"])
        }
        "noto sans mono" => first_nonempty(&["notosansmono"]),
        "dejavu sans mono" => first_nonempty(&["dejavusansmono"]),
        "emoji" | "noto color emoji" | "hmos color emoji" => emoji_files(),
        _ => {
            let frag: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
            if frag.len() >= 3 { files_matching_fragment(&frag) } else { Vec::new() }
        }
    };
    out.into_iter().take(8).collect()
}

pub fn family_files(names: &[&str]) -> Vec<PathBuf> {
    if !system_fonts_enabled() || names.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &name in names {
        let key = family_cache_key(name);
        let files = match family_cache().get(&key) {
            Some(hit) => hit,
            None => {
                let resolved = resolve_family_files(name);
                family_cache().insert(key, &resolved);
                resolved
            }
        };
        push_unique(&mut out, files);
    }
    out
}

pub fn try_cached_family_files(names: &[&str]) -> Option<Vec<PathBuf>> {
    if !system_fonts_enabled() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for &name in names {
        let files = family_cache().get(&family_cache_key(name))?;
        push_unique(&mut out, files);
    }
    Some(out)
}

/// `Noto Sans <Script>` filename fragment for a non-Han script tag such as `Arab` or `Cyrl`.
fn noto_script_fragment(script: &[u8; 4]) -> Option<&'static str> {
    Some(match script {
        b"Arab" => "notosansarabic",
        b"Armn" => "notosansarmenian",
        b"Beng" => "notosansbengali",
        b"Deva" => "notosansdevanagari",
        b"Ethi" => "notosansethiopic",
        b"Geor" => "notosansgeorgian",
        b"Grek" => "notosansgreek",
        b"Gujr" => "notosansgujarati",
        b"Guru" => "notosansgurmukhi",
        b"Hebr" => "notosanshebrew",
        b"Jpan" => "notosansjapanese",
        b"Khmr" => "notosanskhmer",
        b"Knda" => "notosanskannada",
        b"Kore" => "notosanskorean",
        b"Laoo" => "notosanslao",
        b"Latn" => "notosanslatin",
        b"Cyrl" => "notosanscyrillic",
        b"Mlym" => "notosansmalayalam",
        b"Mymr" => "notosansmyanmar",
        b"Orya" => "notosansoriya",
        b"Sinh" => "notosanssinhala",
        b"Taml" => "notosanstamil",
        b"Telu" => "notosanstelugu",
        b"Thai" => "notosansthai",
        _ => return None,
    })
}

fn sorted_scripts(chars: &[char]) -> Vec<[u8; 4]> {
    let mut scripts = super::coverage::script_tags(chars);
    scripts.sort_unstable();
    scripts.dedup();
    scripts
}

/// Resolves fallback font files for ONE script only (cached per script tag). Emoji and math
/// additions depend on the whole character batch and are applied outside this per-script cache.
fn script_fallback_files_in(script: &[u8; 4], catalog: &[(String, PathBuf)]) -> Vec<PathBuf> {
    if script == b"Hani" || script == b"Hira" || script == b"Kana" || script == b"Bopo" {
        let mut out = Vec::new();
        // Simplified Chinese HarmonyOS Sans first; Traditional Chinese second for rare TC-only code points.
        push_unique(&mut out, first_nonempty_in(catalog, &["harmonyossansscttf"]));
        push_unique(&mut out, first_nonempty_in(catalog, &["harmonyossanstcttf"]));
        out
    } else if let Some(frag) = noto_script_fragment(script) {
        match_fragment_in(catalog, frag).into_iter().take(2).collect()
    } else {
        Vec::new()
    }
}

/// Shared implementation for `fallback_family_files` and `try_cached_fallback_family_files`.
/// With `cache_only = true`, returns `None` on any cache miss and never walks disk or blocks.
fn fallback_files_impl(chars: &[char], cache_only: bool) -> Option<Vec<PathBuf>> {
    let catalog = if cache_only {
        super::dirs::try_font_file_catalog()?
    } else {
        super::dirs::font_file_catalog()
    };
    let mut out = Vec::new();
    let needs_emoji = chars.iter().any(|&ch| {
        let mut buf = [0u8; 4];
        fallback::is_emoji(ch.encode_utf8(&mut buf)) || fallback::is_pictographic(ch)
    });
    if needs_emoji {
        let emoji = if cache_only {
            family_cache().get("\u{0}emoji")?
        } else {
            emoji_files()
        };
        push_unique(&mut out, emoji);
    }
    for script in &sorted_scripts(chars) {
        let paths = if cache_only {
            fallback_cache().get(script)?
        } else if let Some(hit) = fallback_cache().get(script) {
            hit
        } else {
            let resolved = script_fallback_files_in(script, catalog);
            fallback_cache().insert(*script, &resolved);
            resolved
        };
        push_unique(&mut out, paths);
    }
    if chars.iter().any(|&ch| fallback::is_math_symbol(ch)) {
        push_unique(&mut out, first_nonempty_in(catalog, &["dejavumathtexgyre"]));
    }
    // Broad HarmonyOS Sans SC / Latin catch-all (covers Cyrillic, Greek, kana and keyboard symbols).
    push_unique(&mut out, first_nonempty_in(catalog, &["harmonyossansscttf"]));
    push_unique(&mut out, first_nonempty_in(catalog, &["harmonyossansttf"]));
    out.truncate(16);
    Some(out)
}

pub fn fallback_family_files(chars: &[char], _locale: Option<&str>) -> Vec<PathBuf> {
    if !system_fonts_enabled() || chars.is_empty() {
        return Vec::new();
    }
    fallback_files_impl(chars, false).unwrap_or_default()
}

pub fn try_cached_fallback_family_files(
    chars: &[char],
    _locale: Option<&str>,
) -> Option<Vec<PathBuf>> {
    if !system_fonts_enabled() || chars.is_empty() {
        return Some(Vec::new());
    }
    fallback_files_impl(chars, true)
}

/// Reads SFNT family names for all files in the system font catalog (called once per process).
pub fn installed_families() -> Vec<RawFamily> {
    if !system_fonts_enabled() {
        return Vec::new();
    }
    let mut merged: HashMap<String, RawFamily> = HashMap::new();
    let catalog = super::dirs::font_file_catalog();
    for (_, path) in catalog {
        let Some(blob) = blobs::load_blob(path) else { continue };
        let data: &[u8] = blob.as_ref();
        let Ok(count) = face_count(data) else { continue };
        for index in 0..count {
            let Ok(face) = FontRef::from_index(data, index) else { continue };
            let Some(names) = face.name().ok() else { continue };
            let Some(raw_name) = [name_id::TYPO_FAMILY, name_id::FAMILY].into_iter().find_map(|id| {
                names.localized_strings(id).next().map(|s| s.chars().collect::<String>())
            }) else {
                continue;
            };
            let name = raw_name.trim().to_owned();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            let lower = name.to_lowercase();
            let (_, _, weight) = crate::fonts::collection::scan::read_attributes(&face);
            let w = u16::from(clamp_weight(weight.value()));
            let mono = lower.contains("mono");
            let entry = merged.entry(lower).or_insert_with(|| RawFamily {
                name: name.clone(),
                monospace: mono,
                weights: Vec::new(),
            });
            if !entry.weights.contains(&w) {
                entry.weights.push(w);
            }
        }
    }
    let mut out: Vec<RawFamily> = merged.into_values().map(|mut r| {
        r.weights.sort_unstable();
        r
    }).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn prewarm() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            for name in super::SYMBOL_FAMILIES.iter().chain(super::SYSTEM_MONO_FAMILIES.iter()) {
                let _ = family_files(&[*name]);
            }
            let _ = family_files(&["sans-serif", "monospace"]);
            let paths = fallback_family_files(&['中'], None);
            for path in paths {
                let _: Option<_> = super::blobs::load_blob(&path);
            }
            let emoji = emoji_files();
            for path in emoji {
                let _: Option<_> = super::blobs::load_blob(&path);
            }
        });
    });
}

#[cfg(test)]
#[path = "ohos_tests.rs"]
mod tests;
