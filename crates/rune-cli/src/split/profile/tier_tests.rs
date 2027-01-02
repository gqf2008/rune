//! Unit tests for tiered `rune split --profile [first-frame=|interactive=]<path>` (#14102).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use wasmparser::Validator;

use crate::args::{Command, parse};
use crate::split::abi::SPLIT_POINTS_SECTION;
use crate::split::manifest::{SplitManifest, finalize_manifest_dir};
use crate::split::patch::{write_custom_section, write_section, write_str, write_uleb128_u32};
use crate::split::profile::{
    DEFAULT_MAX_CHUNK_BYTES, INTERACTIVE_TIER, ProfileOptions, ProfileSpec, ProfileTier,
    compute_profile_module_hash, encode_binary_profile, parse_profile_arg,
};
use crate::split::reloc::parse_wasm_module_owned;
use crate::split::{SplitArgs, SplitMode, format_tier_summary, split_wasm_bytes_with_profile};

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn temp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rune-split-tier-{tag}-{}-{id}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Builds a minimal `--emit-relocs` module with 5 independent defined functions:
/// - 0: `main_entry` (exported) -> calls 1, 2, 3, 4
/// - 1: `first_frame_fn` -> returns 11
/// - 2: `interactive_a` -> returns 22 (padded with `nop`s so it has distinct size)
/// - 3: `interactive_b` -> returns 33 (padded with `nop`s)
/// - 4: `cold_fn` -> returns 44
fn build_tiered_fixture(split_points: Option<&str>) -> Vec<u8> {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

    // Type (1): 0 = () -> i32
    write_section(1, &[1, 0x60, 0, 1, 0x7F], &mut wasm);
    // Function (3): 5 defined functions of type 0
    write_section(3, &[5, 0, 0, 0, 0, 0], &mut wasm);
    // Table (4): 1 funcref table, initial = 1
    write_section(4, &[1, 0x70, 0, 1], &mut wasm);
    // Memory (5): 1 memory, initial = 1
    write_section(5, &[1, 0, 1], &mut wasm);

    // Export (7): main_entry, memory
    let mut sec_exp = Vec::new();
    write_uleb128_u32(2, &mut sec_exp);
    write_str("main_entry", &mut sec_exp);
    sec_exp.extend_from_slice(&[0x00, 0x00]);
    write_str("memory", &mut sec_exp);
    sec_exp.extend_from_slice(&[0x02, 0x00]);
    write_section(7, &sec_exp, &mut wasm);

    // Code (10)
    let mut sec_code = Vec::new();
    write_uleb128_u32(5, &mut sec_code);
    let push = |out: &mut Vec<u8>, body: &[u8]| {
        write_uleb128_u32(body.len() as u32, out);
        out.extend_from_slice(body);
    };
    push(
        &mut sec_code,
        &[0x00, 0x10, 1, 0x10, 2, 0x6A, 0x10, 3, 0x6A, 0x10, 4, 0x6A, 0x0B],
    );
    push(&mut sec_code, &[0x00, 0x41, 11, 0x0B]);
    let mut ia = vec![0x00];
    ia.extend(std::iter::repeat_n(0x01, 200));
    ia.extend_from_slice(&[0x41, 22, 0x0B]);
    push(&mut sec_code, &ia);
    let mut ib = vec![0x00];
    ib.extend(std::iter::repeat_n(0x01, 200));
    ib.extend_from_slice(&[0x41, 33, 0x0B]);
    push(&mut sec_code, &ib);
    push(&mut sec_code, &[0x00, 0x41, 44, 0x0B]);
    write_section(10, &sec_code, &mut wasm);

    // Name section (function names subsection = 1)
    let names = ["main_entry", "first_frame_fn", "app_a::interactive_a", "app_b::interactive_b", "cold_fn"];
    let mut fn_names = Vec::new();
    write_uleb128_u32(names.len() as u32, &mut fn_names);
    for (idx, name) in names.iter().enumerate() {
        write_uleb128_u32(idx as u32, &mut fn_names);
        write_str(name, &mut fn_names);
    }
    let mut sec_name = vec![0x01];
    write_uleb128_u32(fn_names.len() as u32, &mut sec_name);
    sec_name.extend_from_slice(&fn_names);
    write_custom_section("name", &sec_name, &mut wasm);

    // Minimal linking section (version 2, WASM_SYMBOL_TABLE = 8)
    let mut symtab = Vec::new();
    write_uleb128_u32(names.len() as u32, &mut symtab);
    for (idx, name) in names.iter().enumerate() {
        symtab.push(0x00); // SYMTAB_FUNCTION
        write_uleb128_u32(0, &mut symtab); // flags
        write_uleb128_u32(idx as u32, &mut symtab);
        write_str(name, &mut symtab);
    }
    let mut linking = Vec::new();
    write_uleb128_u32(2, &mut linking);
    linking.push(8);
    write_uleb128_u32(symtab.len() as u32, &mut linking);
    linking.extend_from_slice(&symtab);
    write_custom_section("linking", &linking, &mut wasm);
    // Empty reloc.CODE targeting Code section (ordinal 5: Type, Function, Table, Memory, Export, Code).
    write_custom_section("reloc.CODE", &[5, 0], &mut wasm);

    if let Some(sp) = split_points {
        write_custom_section(SPLIT_POINTS_SECTION, sp.as_bytes(), &mut wasm);
    }
    Validator::new().validate_all(&wasm).expect("fixture must be valid wasm");
    wasm
}

fn defined_names(bytes: &[u8]) -> Vec<String> {
    let parsed = parse_wasm_module_owned(bytes.to_vec()).unwrap();
    let mut out = Vec::new();
    for def in 0..parsed.bodies.len() {
        let f = parsed.num_imported_funcs + def as u32;
        if let Some(n) = parsed.func_names.get(f) {
            out.push(n.to_string());
        }
    }
    out.sort();
    out
}

#[test]
fn parse_profile_arg_and_cli_tiers() {
    assert_eq!(parse_profile_arg("a.prof").unwrap(), (ProfileTier::FirstFrame, PathBuf::from("a.prof")));
    assert_eq!(
        parse_profile_arg("first-frame=a.prof").unwrap(),
        (ProfileTier::FirstFrame, PathBuf::from("a.prof"))
    );
    assert_eq!(
        parse_profile_arg("interactive=b.prof").unwrap(),
        (ProfileTier::Interactive, PathBuf::from("b.prof"))
    );
    assert_eq!(
        parse_profile_arg("./a=b.prof").unwrap(),
        (ProfileTier::FirstFrame, PathBuf::from("./a=b.prof"))
    );
    assert!(parse_profile_arg("").is_err());
    assert!(parse_profile_arg("first-frame=").is_err());
    assert!(parse_profile_arg("interactive=").is_err());
    assert!(parse_profile_arg("warm=b.prof").is_err());

    let parsed = parse(&svec(&[
        "rune", "split", "in.wasm", "-o", "dist",
        "--profile", "first-frame=a.prof",
        "--profile=interactive=b.prof",
        "--profile", "c.prof",
    ]))
    .unwrap();
    assert_eq!(
        parsed,
        Command::Split(SplitArgs {
            mode: SplitMode::SplitProfile {
                input: PathBuf::from("in.wasm"),
                out_dir: PathBuf::from("dist"),
                pre_opt: false,
                chunk_tag: None,
                profile: ProfileOptions {
                    profiles: vec![PathBuf::from("a.prof"), PathBuf::from("c.prof")],
                    interactive_profiles: vec![PathBuf::from("b.prof")],
                    keep: Vec::new(),
                    default_keep: true,
                    max_chunk_bytes: DEFAULT_MAX_CHUNK_BYTES,
                    previous_layout: None,
                    layout_out: None,
                    slots_out: None,
                },
            },
            manifest: None,
            stable_names: false,
        })
    );
}

#[test]
fn tiered_split_keeps_main_same_size_and_marks_interactive_chunk() {
    let wasm = build_tiered_fixture(None);
    let hash = compute_profile_module_hash(&wasm);

    let baseline = split_wasm_bytes_with_profile(
        &wasm,
        true,
        None,
        &ProfileSpec {
            profiles: vec![("ff.prof".into(), encode_binary_profile(hash, 5, &[0b00011]))],
            ..ProfileSpec::default()
        },
    )
    .unwrap();
    assert!(!baseline.manifest.to_json_string().unwrap().contains("\"tier\""));
    assert_eq!(format_tier_summary(&baseline.manifest, false), "");

    let tiered = split_wasm_bytes_with_profile(
        &wasm,
        true,
        None,
        &ProfileSpec {
            profiles: vec![("ff.prof".into(), encode_binary_profile(hash, 5, &[0b00011]))],
            // Overlap with first-frame (bit 1) stays in main; bits 2 & 3 go to interactive; bit 4 stays cold.
            interactive_profiles: vec![("int.prof".into(), encode_binary_profile(hash, 5, &[0b01110]))],
            ..ProfileSpec::default()
        },
    )
    .unwrap();

    // `main` keeps the exact same named functions as the first-frame-only split; the only extra
    // bytes are the single shared `(slot: i32) -> i32` per-chunk loader helper for `interactive`
    // (15 bytes), while both ~204-byte interactive bodies stay out of `main`.
    assert_eq!(
        defined_names(&tiered.files["main.wasm"]),
        defined_names(&baseline.files["main.wasm"]),
    );
    assert!(
        tiered.manifest.main.raw_bytes <= baseline.manifest.main.raw_bytes + 24,
        "tiered main ({}) grew beyond one per-chunk loader helper over first-frame-only main ({})",
        tiered.manifest.main.raw_bytes,
        baseline.manifest.main.raw_bytes,
    );
    let unioned = split_wasm_bytes_with_profile(
        &wasm,
        true,
        None,
        &ProfileSpec {
            profiles: vec![
                ("ff.prof".into(), encode_binary_profile(hash, 5, &[0b00011])),
                ("int.prof".into(), encode_binary_profile(hash, 5, &[0b01110])),
            ],
            ..ProfileSpec::default()
        },
    )
    .unwrap();
    assert!(
        tiered.manifest.main.raw_bytes < unioned.manifest.main.raw_bytes,
        "tiered main ({}) must be smaller than unioned main ({})",
        tiered.manifest.main.raw_bytes,
        unioned.manifest.main.raw_bytes,
    );
    assert_eq!(tiered.manifest.chunks.len(), 2);
    let interactive = &tiered.manifest.chunks[0];
    let cold = &tiered.manifest.chunks[1];
    assert_eq!(interactive.name, "interactive");
    assert_eq!(interactive.tier.as_deref(), Some(INTERACTIVE_TIER));
    assert_eq!(cold.name, "cold-0");
    assert_eq!(cold.tier, None);

    assert_eq!(
        defined_names(&tiered.files[&interactive.file]),
        vec!["app_a::interactive_a", "app_b::interactive_b"]
    );
    assert_eq!(defined_names(&tiered.files[&cold.file]), vec!["cold_fn"]);

    let summary = format_tier_summary(&tiered.manifest, false);
    assert!(summary.contains(&format!("main_bytes={}", tiered.manifest.main.raw_bytes)));
    assert!(summary.contains(&format!("interactive_bytes={} (1 chunk)", interactive.raw_bytes)));
    assert!(summary.contains(&format!("cold_bytes={}", cold.raw_bytes)));

    // Manifest JSON round-trip and --finalize-manifest preserve `tier`.
    let json = tiered.manifest.to_json_string().unwrap();
    let reparsed = SplitManifest::from_json_str(&json).unwrap();
    assert_eq!(reparsed, tiered.manifest);
    let bad_json = json.replace("\"interactive\"", "\"bogus\"");
    assert!(SplitManifest::from_json_str(&bad_json).is_err());

    let dir = temp_dir("finalize");
    for (name, bytes) in &tiered.files {
        fs::write(dir.join(name), bytes).unwrap();
    }
    fs::write(dir.join("split-manifest.json"), &json).unwrap();
    let finalized = finalize_manifest_dir(&dir, None).unwrap();
    assert_eq!(finalized.chunks[0].name, "interactive");
    assert_eq!(finalized.chunks[0].tier.as_deref(), Some(INTERACTIVE_TIER));
    assert_eq!(finalized.chunks[1].tier, None);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn interactive_tier_respects_max_chunk_bytes_and_explicit_split_points() {
    let wasm = build_tiered_fixture(None);
    let hash = compute_profile_module_hash(&wasm);

    // Each interactive function is ~204 body bytes + 16 overhead = ~220 bytes; cap at 250 forces 2 chunks.
    let split = split_wasm_bytes_with_profile(
        &wasm,
        true,
        None,
        &ProfileSpec {
            profiles: vec![("ff.prof".into(), encode_binary_profile(hash, 5, &[0b00011]))],
            interactive_profiles: vec![("int.prof".into(), encode_binary_profile(hash, 5, &[0b01100]))],
            max_chunk_bytes: 250,
            ..ProfileSpec::default()
        },
    )
    .unwrap();
    let names_and_tiers: Vec<(&str, Option<&str>)> = split
        .manifest
        .chunks
        .iter()
        .map(|c| (c.name.as_str(), c.tier.as_deref()))
        .collect();
    assert_eq!(
        names_and_tiers,
        vec![
            ("interactive-0", Some(INTERACTIVE_TIER)),
            ("interactive-1", Some(INTERACTIVE_TIER)),
            ("cold-0", None),
        ]
    );

    // Explicit #[rune::split("interactive")] keeps its own chunk and avoids name collision.
    let wasm_sp = build_tiered_fixture(Some("app_a::interactive_a\tinteractive\n"));
    let hash_sp = compute_profile_module_hash(&wasm_sp);
    let split_sp = split_wasm_bytes_with_profile(
        &wasm_sp,
        true,
        None,
        &ProfileSpec {
            profiles: vec![("ff.prof".into(), encode_binary_profile(hash_sp, 5, &[0b00011]))],
            interactive_profiles: vec![("int.prof".into(), encode_binary_profile(hash_sp, 5, &[0b01100]))],
            ..ProfileSpec::default()
        },
    )
    .unwrap();
    let sp_tiers: Vec<(&str, Option<&str>)> = split_sp
        .manifest
        .chunks
        .iter()
        .map(|c| (c.name.as_str(), c.tier.as_deref()))
        .collect();
    assert_eq!(
        sp_tiers,
        vec![
            ("interactive", None),
            ("interactive-0", Some(INTERACTIVE_TIER)),
            ("cold-0", None),
        ]
    );
    assert_eq!(defined_names(&split_sp.files[&split_sp.manifest.chunks[0].file]), vec!["app_a::interactive_a"]);
    assert_eq!(defined_names(&split_sp.files[&split_sp.manifest.chunks[1].file]), vec!["app_b::interactive_b"]);
}
