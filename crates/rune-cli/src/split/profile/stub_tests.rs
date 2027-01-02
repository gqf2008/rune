//! Unit tests for reachability-scoped and compact `Table(0)` placeholder stubs (`#14098`).

use std::collections::BTreeSet;

use wasmparser::{Parser, Payload, Validator};

use crate::split::patch::{
    encode_sleb128_i32_padded5, write_custom_section, write_section, write_sleb128_i64, write_str,
    write_uleb128_u32,
};
use crate::split::profile::stubs::inject_main_placeholder_stubs;
use crate::split::profile::{
    LOADER_SLOT_EXPORT, PlaceholderStub, ProfileSpec, build_profile_split_plan,
    compute_profile_module_hash, encode_binary_profile, inject_placeholder_stubs,
    resolve_hot_funcs,
};
use crate::split::reloc::{ParsedElemItem, ParsedElementKind, parse_wasm_module_owned};
use crate::split::split_wasm_bytes_with_profile;

fn push_body(
    sec_code: &mut Vec<u8>,
    code_relocs: &mut Vec<(u8, u32, u32, Option<i32>)>,
    body: &[u8],
    local_relocs: &[(u8, usize, u32, Option<i32>)],
) {
    write_uleb128_u32(body.len() as u32, sec_code);
    let base = sec_code.len();
    for &(ty, off, sym, addend) in local_relocs {
        code_relocs.push((ty, (base + off) as u32, sym, addend));
    }
    sec_code.extend_from_slice(body);
}

fn push_reloc_section(
    name: &str,
    target_ord: u32,
    relocs: &[(u8, u32, u32, Option<i32>)],
    wasm: &mut Vec<u8>,
) {
    let mut sec = Vec::new();
    write_uleb128_u32(target_ord, &mut sec);
    write_uleb128_u32(relocs.len() as u32, &mut sec);
    for &(ty, off, sym, addend) in relocs {
        sec.push(ty);
        write_uleb128_u32(off, &mut sec);
        write_uleb128_u32(sym, &mut sec);
        if let Some(a) = addend {
            write_sleb128_i64(i64::from(a), &mut sec);
        }
    }
    write_custom_section(name, &sec, wasm);
}

fn active_table_slots(wasm: &[u8]) -> BTreeSet<u32> {
    let parsed = parse_wasm_module_owned(wasm.to_vec()).expect("parse wasm");
    let mut out = BTreeSet::new();
    for elem in &parsed.elements {
        if let ParsedElementKind::Active { table_index: 0, offset_const: Some(base), .. } = elem.kind
        {
            for (i, item) in elem.funcs.iter().enumerate() {
                if matches!(item, ParsedElemItem::Func(_)) {
                    out.insert(base + i as u32);
                }
            }
        }
    }
    out
}

fn has_start_and_declarative_elem(wasm: &[u8]) -> (bool, bool) {
    let (mut has_start, mut has_decl) = (false, false);
    for payload in Parser::new(0).parse_all(wasm) {
        match payload.expect("parse wasm") {
            Payload::StartSection { .. } => has_start = true,
            Payload::ElementSection(reader) => {
                for elem in reader {
                    if matches!(elem.expect("elem").kind, wasmparser::ElementKind::Declared) {
                        has_decl = true;
                    }
                }
            }
            _ => {}
        }
    }
    (has_start, has_decl)
}

/// Builds a `--emit-relocs` fixture with:
/// - func 0: `main_entry` (hot, exported) -> calls `alpha::cold_a` (1), loads `main_vt` (seg 0)
/// - func 1: `alpha::cold_a` -> calls `beta::cold_b` (2), loads `alpha_vt` (seg 1) + `shared_vt` (seg 3)
/// - func 2: `beta::cold_b` -> loads `beta_vt` (seg 2) + `shared_vt` (seg 3)
/// - func 3: `beta::cb_main`   (Table[1], referenced by `main_vt`)
/// - func 4: `beta::cb_cross`  (Table[2], referenced by `alpha_vt`)
/// - func 5: `beta::cb_self`   (Table[3], referenced ONLY by `beta_vt`)
/// - func 6: `beta::cb_shared` (Table[4], referenced by `shared_vt`)
/// - func 7: `beta::cb_orphan` (Table[5], zero `TableIndex` relocs anywhere)
fn build_reachability_fixture(import_table: bool, global_i32: Option<i32>) -> Vec<u8> {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let mut ord = 0u32;

    // Type (1): 0 = () -> i32
    write_section(1, &[0x01, 0x60, 0x00, 0x01, 0x7F], &mut wasm);
    ord += 1;

    if import_table {
        let mut imp = vec![0x01];
        write_str("env", &mut imp);
        write_str("tbl", &mut imp);
        imp.extend_from_slice(&[0x01, 0x70, 0x00, 0x06]);
        write_section(2, &imp, &mut wasm);
        ord += 1;
    }

    // Function (3): 8 defined functions
    write_section(3, &[0x08, 0, 0, 0, 0, 0, 0, 0, 0], &mut wasm);
    ord += 1;

    if !import_table {
        write_section(4, &[0x01, 0x70, 0x00, 0x06], &mut wasm);
        ord += 1;
    }

    // Memory (5): 1 page
    write_section(5, &[0x01, 0x00, 0x01], &mut wasm);
    ord += 1;

    if let Some(val) = global_i32 {
        let mut glob = vec![0x01, 0x7F, 0x00, 0x41];
        write_sleb128_i64(i64::from(val), &mut glob);
        glob.push(0x0B);
        write_section(6, &glob, &mut wasm);
        ord += 1;
    }

    // Export (7): main_entry, memory
    let mut exp = vec![0x02];
    write_str("main_entry", &mut exp);
    exp.extend_from_slice(&[0x00, 0x00]);
    write_str("memory", &mut exp);
    exp.extend_from_slice(&[0x02, 0x00]);
    write_section(7, &exp, &mut wasm);
    ord += 1;

    // Element (9): Table(0)[1..=5] = funcs 3..=7
    write_section(9, &[0x01, 0x00, 0x41, 0x01, 0x0B, 0x05, 3, 4, 5, 6, 7], &mut wasm);
    ord += 1;

    // Symbols: 0..8 funcs, 8=main_vt, 9=alpha_vt, 10=beta_vt, 11=shared_vt
    let code_ord = ord;
    let mut code = vec![0x08];
    let mut code_relocs = Vec::new();
    // 0: main_entry -> call 1 + load main_vt (1024)
    {
        let mut b = vec![0x00, 0x10, 0x01, 0x41];
        let o = b.len();
        b.extend_from_slice(&encode_sleb128_i32_padded5(1024));
        b.extend_from_slice(&[0x28, 0x02, 0x00, 0x6A, 0x0B]);
        push_body(&mut code, &mut code_relocs, &b, &[(4, o, 8, Some(0))]);
    }
    // 1: alpha::cold_a -> call 2 + load alpha_vt (2048) + load shared_vt (4096)
    {
        let mut b = vec![0x00, 0x10, 0x02, 0x41];
        let o1 = b.len();
        b.extend_from_slice(&encode_sleb128_i32_padded5(2048));
        b.extend_from_slice(&[0x28, 0x02, 0x00, 0x6A, 0x41]);
        let o2 = b.len();
        b.extend_from_slice(&encode_sleb128_i32_padded5(4096));
        b.extend_from_slice(&[0x28, 0x02, 0x00, 0x6A, 0x0B]);
        push_body(&mut code, &mut code_relocs, &b, &[(4, o1, 9, Some(0)), (4, o2, 11, Some(0))]);
    }
    // 2: beta::cold_b -> load beta_vt (3072) + load shared_vt (4096)
    {
        let mut b = vec![0x00, 0x41];
        let o1 = b.len();
        b.extend_from_slice(&encode_sleb128_i32_padded5(3072));
        b.extend_from_slice(&[0x28, 0x02, 0x00, 0x41]);
        let o2 = b.len();
        b.extend_from_slice(&encode_sleb128_i32_padded5(4096));
        b.extend_from_slice(&[0x28, 0x02, 0x00, 0x6A, 0x0B]);
        push_body(&mut code, &mut code_relocs, &b, &[(4, o1, 10, Some(0)), (4, o2, 11, Some(0))]);
    }
    // 3..=7: distinct bodies
    for v in [30i64, 40, 50, 60, 70] {
        let mut b = vec![0x00, 0x41];
        write_sleb128_i64(v, &mut b);
        b.push(0x0B);
        push_body(&mut code, &mut code_relocs, &b, &[]);
    }
    write_section(10, &code, &mut wasm);
    ord += 1;

    // Data (11): 4 segments. Pad alpha_vt and beta_vt to 120B so max_chunk_bytes=300 splits
    // alpha::* and beta::* into separate cold chunks while keeping all beta::* together.
    let data_ord = ord;
    let mut data = vec![0x04];
    let mut bases = Vec::new();
    let specs: [(i64, usize, u32); 4] = [
        (1024, 4, 1),   // seg 0: main_vt -> slot 1 (func 3)
        (2048, 120, 2), // seg 1: alpha_vt -> slot 2 (func 4)
        (3072, 100, 3), // seg 2: beta_vt -> slot 3 (func 5)
        (4096, 4, 4),   // seg 3: shared_vt -> slot 4 (func 6)
    ];
    for (off, len, slot_val) in specs {
        data.extend_from_slice(&[0x00, 0x41]);
        write_sleb128_i64(off, &mut data);
        data.push(0x0B);
        write_uleb128_u32(len as u32, &mut data);
        bases.push(data.len() as u32);
        data.extend_from_slice(&slot_val.to_le_bytes());
        data.resize(data.len() + len - 4, 0xAA);
    }
    write_section(11, &data, &mut wasm);

    // R_WASM_TABLE_INDEX_I32 = 2
    let data_relocs = [
        (2u8, bases[0], 3, None),
        (2u8, bases[1], 4, None),
        (2u8, bases[2], 5, None),
        (2u8, bases[3], 6, None),
    ];

    let names = [
        "main_entry",
        "alpha::cold_a",
        "beta::cold_b",
        "beta::cb_main",
        "beta::cb_cross",
        "beta::cb_self",
        "beta::cb_shared",
        "beta::cb_orphan",
    ];
    let mut symtab = Vec::new();
    write_uleb128_u32(12, &mut symtab);
    for (i, name) in names.iter().enumerate() {
        symtab.push(0); // SYMTAB_FUNCTION
        write_uleb128_u32(0, &mut symtab);
        write_uleb128_u32(i as u32, &mut symtab);
        write_str(name, &mut symtab);
    }
    for (seg, (name, len)) in
        [("main_vt", 4u32), ("alpha_vt", 120), ("beta_vt", 100), ("shared_vt", 4)]
            .into_iter()
            .enumerate()
    {
        symtab.push(1); // SYMTAB_DATA
        write_uleb128_u32(0, &mut symtab);
        write_str(name, &mut symtab);
        write_uleb128_u32(seg as u32, &mut symtab);
        write_uleb128_u32(0, &mut symtab);
        write_uleb128_u32(len, &mut symtab);
    }
    let mut linking = vec![2, 8]; // version 2, WASMTAB
    write_uleb128_u32(symtab.len() as u32, &mut linking);
    linking.extend_from_slice(&symtab);
    write_custom_section("linking", &linking, &mut wasm);

    push_reloc_section("reloc.CODE", code_ord, &code_relocs, &mut wasm);
    push_reloc_section("reloc.DATA", data_ord, &data_relocs, &mut wasm);

    Validator::new().validate_all(&wasm).expect("fixture validates");
    wasm
}

#[test]
fn main_omits_self_only_and_cold_to_cold_stubs_and_keeps_reachable_ones() {
    let wasm = build_reachability_fixture(false, None);
    let hash = compute_profile_module_hash(&wasm);
    let spec = ProfileSpec {
        profiles: vec![("start.prof".into(), encode_binary_profile(hash, 8, &[0b1]))],
        default_keep: false,
        max_chunk_bytes: 300,
        ..ProfileSpec::default()
    };

    let parsed = parse_wasm_module_owned(wasm.clone()).unwrap();
    let hot = resolve_hot_funcs(&parsed, hash, &spec).unwrap();
    let plan = build_profile_split_plan(&parsed, &hot, spec.max_chunk_bytes).unwrap();
    assert_eq!(plan.plan.chunks.len(), 2, "expected alpha and beta in separate cold chunks");

    let alpha_idx = plan
        .plan
        .chunks
        .iter()
        .position(|c| c.defined_funcs.contains(&1))
        .expect("alpha chunk");
    let beta_idx = plan
        .plan
        .chunks
        .iter()
        .position(|c| c.defined_funcs.contains(&2))
        .expect("beta chunk");
    assert_ne!(alpha_idx, beta_idx);
    assert!(plan.plan.chunks[beta_idx].defined_funcs.contains(&5), "cb_self in beta chunk");

    let cold_a_slot = plan.plan.dispatch_slots[&1];
    let cold_b_slot = plan.plan.dispatch_slots[&2];

    let main_slots: BTreeSet<u32> = plan.stubs.iter().map(|s| s.slot).collect();
    // main reaches: cold_a (direct), cb_main (slot 1), cb_orphan (slot 5, no relocs).
    assert_eq!(main_slots, BTreeSet::from([1, 5, cold_a_slot]));

    // shared_vt references cb_shared (slot 4) -> deferred to shared, not main.
    let shared_slots: BTreeSet<u32> = plan.shared_stubs.iter().map(|s| s.slot).collect();
    assert_eq!(shared_slots, BTreeSet::from([4]));
    assert!(plan.plan.shared.as_ref().unwrap().import_table.is_some());

    // alpha calls cold_b (direct) and references cb_cross (slot 2) -> deferred to alpha.
    let alpha_slots: BTreeSet<u32> = plan.chunk_stubs[alpha_idx].iter().map(|s| s.slot).collect();
    assert_eq!(alpha_slots, BTreeSet::from([2, cold_b_slot]));

    // beta's cb_self (slot 3) is referenced only by beta -> NO stub anywhere!
    assert!(plan.chunk_stubs[beta_idx].is_empty());
    assert!(!main_slots.contains(&3) && !shared_slots.contains(&3) && !alpha_slots.contains(&3));

    // --slots-out map covers every stub across main, shared, and deferred chunks (excluding slot 3).
    let mapped_slots: BTreeSet<u32> = plan.slot_map.iter().map(|e| e.slot).collect();
    let mut expected_mapped = main_slots.clone();
    expected_mapped.extend(&shared_slots);
    expected_mapped.extend(&alpha_slots);
    assert_eq!(mapped_slots, expected_mapped);

    // Full emission validates and installs start + declarative element on alpha and shared only.
    let out = split_wasm_bytes_with_profile(&wasm, false, None, &spec).expect("split succeeds");
    for (name, bytes) in &out.files {
        Validator::new().validate_all(bytes).unwrap_or_else(|e| panic!("{name} invalid: {e}"));
    }
    let main_active = active_table_slots(&out.files["main.wasm"]);
    assert_eq!(main_active, main_slots);

    let shared_file = &out.manifest.shared.as_ref().unwrap().file;
    assert_eq!(has_start_and_declarative_elem(&out.files[shared_file]), (true, true));
    let alpha_file = &out.manifest.chunks[alpha_idx].file;
    assert_eq!(has_start_and_declarative_elem(&out.files[alpha_file]), (true, true));
    let beta_file = &out.manifest.chunks[beta_idx].file;
    assert_eq!(has_start_and_declarative_elem(&out.files[beta_file]), (false, false));
}

#[test]
fn global_i32_and_imported_table_keep_existing_slots_safe() {
    // A constant i32 global equal to slot 3 (cb_self) keeps slot 3 stubbed in main,
    // while a negative i32 global (-1) does not force all existing slots into main.
    for (gval, expect_slot3, expect_slot2) in [(Some(3), true, false), (Some(-1), false, false)] {
        let wasm = build_reachability_fixture(false, gval);
        let hash = compute_profile_module_hash(&wasm);
        let parsed = parse_wasm_module_owned(wasm).unwrap();
        let spec = ProfileSpec {
            profiles: vec![("s.prof".into(), encode_binary_profile(hash, 8, &[0b1]))],
            default_keep: false,
            max_chunk_bytes: 300,
            ..ProfileSpec::default()
        };
        let hot = resolve_hot_funcs(&parsed, hash, &spec).unwrap();
        let plan = build_profile_split_plan(&parsed, &hot, 300).unwrap();
        let main_slots: BTreeSet<u32> = plan.stubs.iter().map(|s| s.slot).collect();
        assert_eq!(main_slots.contains(&3), expect_slot3, "global={gval:?}");
        assert_eq!(main_slots.contains(&2), expect_slot2, "global={gval:?}");
    }

    // An imported Table(0) conservatively keeps every cold stub in main.
    let wasm = build_reachability_fixture(true, None);
    let hash = compute_profile_module_hash(&wasm);
    let parsed = parse_wasm_module_owned(wasm).unwrap();
    let spec = ProfileSpec {
        profiles: vec![("s.prof".into(), encode_binary_profile(hash, 8, &[0b1]))],
        default_keep: false,
        max_chunk_bytes: 300,
        ..ProfileSpec::default()
    };
    let hot = resolve_hot_funcs(&parsed, hash, &spec).unwrap();
    let plan = build_profile_split_plan(&parsed, &hot, 300).unwrap();
    assert!(plan.shared_stubs.is_empty());
    assert!(plan.chunk_stubs.iter().all(Vec::is_empty));
    let main_slots: BTreeSet<u32> = plan.stubs.iter().map(|s| s.slot).collect();
    for s in 1..=5 {
        assert!(main_slots.contains(&s), "missing slot {s} in main for imported table");
    }
}

#[test]
fn compact_stubs_use_shared_helpers_and_shrink_main() {
    let mut base = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    // Type 0: (i32, i32) -> i32 (hot signature), Type 1: (i32, i32, i32) -> i32 (rare signature)
    write_section(
        1,
        &[
            0x02,
            0x60, 0x02, 0x7F, 0x7F, 0x01, 0x7F,
            0x60, 0x03, 0x7F, 0x7F, 0x7F, 0x01, 0x7F,
        ],
        &mut base,
    );
    // Table(0): initial = 65536
    let mut tbl = vec![0x01, 0x70, 0x00];
    write_uleb128_u32(65_536, &mut tbl);
    write_section(4, &tbl, &mut base);

    let parsed = parse_wasm_module_owned(base.clone()).unwrap();
    let mut stubs = Vec::new();
    for i in 0..1000u32 {
        stubs.push(PlaceholderStub {
            slot: 20_000 + i,
            chunk_idx: i % 4,
            input_type_idx: if i < 4 { 1 } else { 0 },
        });
    }
    let out = inject_placeholder_stubs(&base, &parsed, &stubs, 60_000).expect("inject stubs");
    Validator::new().validate_all(&out).expect("compact stubs validate");

    let mut code_bytes = 0usize;
    let mut fn_count = 0u32;
    for payload in Parser::new(0).parse_all(&out) {
        if let Payload::CodeSectionStart { count, range, .. } = payload.unwrap() {
            fn_count = count;
            code_bytes = range.len();
        }
    }
    // 4 chunk loader helpers + 4 (chunk, type 0) dispatch helpers + 1000 stubs + 1 getter = 1009.
    assert_eq!(fn_count, 1009);
    // Legacy encoding is ~27 bytes/stub in the code section (~27,000 B); compact is ~13-14 B/stub.
    assert!(code_bytes < 15_000, "expected compact code section < 15000 B, got {code_bytes}");
}

#[test]
fn main_exports_loader_slot_even_when_only_chunks_have_stubs() {
    let mut base = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    write_section(4, &[0x01, 0x70, 0x00, 0x08], &mut base);
    let parsed = parse_wasm_module_owned(base.clone()).unwrap();

    // Public helper stays a no-op on empty stubs.
    assert_eq!(inject_placeholder_stubs(&base, &parsed, &[], 5).unwrap(), base);

    // Internal main injector still exports __rune_split_loader_slot for deferred chunk stubs.
    let out = inject_main_placeholder_stubs(&base, &parsed, &[], 5).unwrap();
    Validator::new().validate_all(&out).unwrap();
    let parsed_out = parse_wasm_module_owned(out).unwrap();
    assert!(parsed_out.exports.iter().any(|e| e.name == LOADER_SLOT_EXPORT));
}
