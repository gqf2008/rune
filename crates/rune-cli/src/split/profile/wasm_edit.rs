//! Zero-remap WebAssembly binary section editors for `rune split --instrument` and
//! `rune split --profile` placeholder-stub injection.
//!
//! Both passes only append new types, globals, functions, exports, and active element segments
//! (and in `--instrument`, prepend a 4-instruction bitset store to each non-descriptor body and
//! coalesce adjacent active data segments, remapping any `memory.init`/`data.drop` indices and
//! `DataCount`), so every existing type, function, global, table, and memory index stays unchanged.

use std::fs;
use std::path::Path;

use rune_core::fx::FxHashMap;
use wasmparser::{FuncType, ValType};

use crate::CliError;
use crate::args::error_fmt;
use crate::split::abi::BUILD_ID_SECTION;
use crate::split::data::{
    EmittedDataGroups, coalesce_data_segment_list, collect_indexed_data_segments,
    remap_bulk_data_ops, write_raw_data_section,
};
use crate::split::dense::{DenseBitSet, DenseMap, checked_dense_value};
use crate::split::emit::validate_wasm;
use crate::split::graph::classify_wbindgen_descriptors;
use crate::split::patch::{
    encode_func_type, read_uleb128_u32, write_section, write_sleb128_i64, write_str,
    write_uleb128_u32,
};
use crate::split::profile::{
    PROFILE_HASH_HI_EXPORT, PROFILE_HASH_LO_EXPORT, PROFILE_LEN_EXPORT, PROFILE_WORD_EXPORT,
    compute_profile_module_hash,
};
use crate::split::reloc::{ParsedModule, parse_wasm_module_owned};

const WASM_HEADER: [u8; 8] = [0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

/// Summary returned by [`instrument_wasm_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentSummary {
    pub module_hash: u64,
    pub defined_funcs: u32,
    pub instrumented_funcs: u32,
    pub bitset_words: u32,
}

/// Reads `input`, instruments every non-descriptor defined function to record execution in a
/// mutable `i32` global bitset (no new imports, no linear-memory changes), and writes `output`.
pub fn instrument_wasm_file(input: &Path, output: &Path) -> Result<InstrumentSummary, CliError> {
    let bytes = fs::read(input).map_err(|err| {
        error_fmt(format_args!("failed to read input wasm {}: {err}", input.display()))
    })?;
    let (instrumented, summary) = instrument_wasm_bytes(&bytes)?;
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            error_fmt(format_args!("failed to create output directory {}: {err}", parent.display()))
        })?;
    }
    fs::write(output, instrumented).map_err(|err| {
        error_fmt(format_args!("failed to write instrumented wasm {}: {err}", output.display()))
    })?;
    Ok(summary)
}

/// Instruments an in-memory pre-`wasm-bindgen` WebAssembly module for startup recording.
///
/// Appends `ceil(num_defined / 32)` mutable `i32` globals, prepends a bit-set sequence to every
/// defined function except compile-time `wasm-bindgen` descriptors, coalesces active data segments
/// (so `--no-merge-data-segments` inputs above the 100,000-segment limit validate while still
/// stamping the original input's hash), strips `linking`/`reloc.*` and `rune_build_id` custom
/// sections, and exports `__rune_profile_len`, `__rune_profile_word`, `__rune_profile_hash_lo`,
/// and `__rune_profile_hash_hi`.
pub fn instrument_wasm_bytes(bytes: &[u8]) -> Result<(Vec<u8>, InstrumentSummary), CliError> {
    let module_hash = compute_profile_module_hash(bytes);
    let parsed = parse_wasm_module_owned(bytes.to_vec())?;
    for exp in &parsed.exports {
        if matches!(
            exp.name.as_str(),
            PROFILE_LEN_EXPORT
                | PROFILE_WORD_EXPORT
                | PROFILE_HASH_LO_EXPORT
                | PROFILE_HASH_HI_EXPORT
        ) {
            return Err(error_fmt(format_args!(
                "input wasm already exports `{}`; refusing to instrument twice",
                exp.name
            )));
        }
    }

    let wbg = classify_wbindgen_descriptors(&parsed, &DenseBitSet::new())?;
    let num_defined = u32::try_from(parsed.bodies.len())
        .map_err(|_| CliError::new("defined function count exceeds u32"))?;
    let num_words = num_defined.div_ceil(32);
    let base_global = parsed
        .num_imported_globals
        .checked_add(parsed.defined_globals.len() as u32)
        .ok_or_else(|| CliError::new("global index overflow while instrumenting"))?;
    let base_func = parsed.total_funcs();

    let mut type_pool = TypeAppender::new(&parsed.types);
    let ty_void_to_i32 = type_pool.intern(&FuncType::new([], [ValType::I32]))?;
    let ty_i32_to_i32 = type_pool.intern(&FuncType::new([ValType::I32], [ValType::I32]))?;

    let mut added_funcs = Vec::with_capacity(16);
    for ty in [ty_void_to_i32, ty_i32_to_i32, ty_void_to_i32, ty_void_to_i32] {
        write_uleb128_u32(ty, &mut added_funcs);
    }

    let mut added_globals = Vec::with_capacity(num_words as usize * 5);
    for _ in 0..num_words {
        // (global (mut i32) (i32.const 0))
        added_globals.extend_from_slice(&[0x7F, 0x01, 0x41, 0x00, 0x0B]);
    }

    let mut added_exports = Vec::with_capacity(128);
    let helper_exports = [
        (PROFILE_LEN_EXPORT, base_func),
        (PROFILE_WORD_EXPORT, base_func + 1),
        (PROFILE_HASH_LO_EXPORT, base_func + 2),
        (PROFILE_HASH_HI_EXPORT, base_func + 3),
    ];
    for (name, f_idx) in helper_exports {
        write_str(name, &mut added_exports);
        added_exports.push(0x00);
        write_uleb128_u32(f_idx, &mut added_exports);
    }

    let mut helper_bodies = Vec::new();
    let mut body_buf = Vec::new();
    emit_const_i32_body(num_defined as i32, &mut body_buf);
    push_len_prefixed(&body_buf, &mut helper_bodies);
    emit_profile_word_body(num_words, base_global, &mut body_buf);
    push_len_prefixed(&body_buf, &mut helper_bodies);
    emit_const_i32_body((module_hash as u32) as i32, &mut body_buf);
    push_len_prefixed(&body_buf, &mut helper_bodies);
    emit_const_i32_body(((module_hash >> 32) as u32) as i32, &mut body_buf);
    push_len_prefixed(&body_buf, &mut helper_bodies);

    let (coalesced_data, data_map) = plan_instrument_data_coalesce(&parsed)?;
    let mut instrumented_funcs = 0u32;
    let edits = SectionEdits {
        added_types: (type_pool.added_count, type_pool.added_bytes),
        added_funcs: (4, added_funcs),
        added_globals: (num_words, added_globals),
        added_exports: (4, added_exports),
        start_func: None,
        added_elements: (0, Vec::new()),
        coalesced_data: coalesced_data.map(|groups| (&parsed, groups)),
        code_mode: CodeEdit::Instrument {
            parsed: &parsed,
            skip_descriptors: &wbg,
            base_global,
            data_map: data_map.as_ref(),
            helper_count: 4,
            helper_bodies,
            instrumented_count: &mut instrumented_funcs,
        },
        strip_linking: true,
    };

    let out = rewrite_wasm_sections(bytes, edits)?;
    validate_wasm(&out, "instrumented")?;
    Ok((
        out,
        InstrumentSummary {
            module_hash,
            defined_funcs: num_defined,
            instrumented_funcs,
            bitset_words: num_words,
        },
    ))
}

pub(super) struct TypeAppender {
    by_sig: FxHashMap<FuncType, u32>,
    next_idx: u32,
    pub(super) added_count: u32,
    pub(super) added_bytes: Vec<u8>,
}

impl TypeAppender {
    pub(super) fn new(existing: &[FuncType]) -> Self {
        let mut by_sig = FxHashMap::default();
        for (i, ty) in existing.iter().enumerate() {
            by_sig.entry(ty.clone()).or_insert(i as u32);
        }
        Self {
            by_sig,
            next_idx: existing.len() as u32,
            added_count: 0,
            added_bytes: Vec::new(),
        }
    }

    pub(super) fn intern(&mut self, ty: &FuncType) -> Result<u32, CliError> {
        if let Some(&idx) = self.by_sig.get(ty) {
            return Ok(idx);
        }
        let idx = self.next_idx;
        self.next_idx = self
            .next_idx
            .checked_add(1)
            .ok_or_else(|| CliError::new("wasm type index overflows u32"))?;
        encode_func_type(ty, &mut self.added_bytes)?;
        self.added_count += 1;
        self.by_sig.insert(ty.clone(), idx);
        Ok(idx)
    }
}

pub(super) fn push_len_prefixed(body: &[u8], out: &mut Vec<u8>) {
    write_uleb128_u32(body.len() as u32, out);
    out.extend_from_slice(body);
}

pub(super) fn emit_const_i32_body(value: i32, buf: &mut Vec<u8>) {
    buf.clear();
    buf.push(0x00); // 0 locals
    buf.push(0x41); // i32.const
    write_sleb128_i64(i64::from(value), buf);
    buf.push(0x0B); // end
}

fn emit_profile_word_body(num_words: u32, base_global: u32, buf: &mut Vec<u8>) {
    buf.clear();
    buf.push(0x00); // 0 locals
    if num_words == 0 {
        buf.extend_from_slice(&[0x41, 0x00, 0x0B]);
        return;
    }
    // if (idx >=u num_words) return 0;
    buf.extend_from_slice(&[0x20, 0x00, 0x41]);
    write_sleb128_i64(i64::from(num_words as i32), buf);
    buf.extend_from_slice(&[0x4F, 0x04, 0x40, 0x41, 0x00, 0x0F, 0x0B]);
    emit_word_lookup(0, num_words, base_global, buf);
    buf.push(0x0B); // end
}

fn emit_word_lookup(lo: u32, hi: u32, base_global: u32, buf: &mut Vec<u8>) {
    if hi - lo == 1 {
        buf.push(0x23); // global.get
        write_uleb128_u32(base_global + lo, buf);
        return;
    }
    let mid = lo + (hi - lo) / 2;
    buf.extend_from_slice(&[0x20, 0x00, 0x41]); // local.get 0; i32.const mid
    write_sleb128_i64(i64::from(mid as i32), buf);
    buf.extend_from_slice(&[0x49, 0x04, 0x7F]); // i32.lt_u; if (result i32)
    emit_word_lookup(lo, mid, base_global, buf);
    buf.push(0x05); // else
    emit_word_lookup(mid, hi, base_global, buf);
    buf.push(0x0B); // end
}

pub(super) enum CodeEdit<'a> {
    Append {
        count: u32,
        bytes: Vec<u8>,
    },
    Instrument {
        parsed: &'a ParsedModule,
        skip_descriptors: &'a crate::split::graph::WbindgenDescriptors,
        base_global: u32,
        data_map: Option<&'a DenseMap>,
        helper_count: u32,
        helper_bodies: Vec<u8>,
        instrumented_count: &'a mut u32,
    },
}

pub(super) struct SectionEdits<'a> {
    pub(super) added_types: (u32, Vec<u8>),
    pub(super) added_funcs: (u32, Vec<u8>),
    pub(super) added_globals: (u32, Vec<u8>),
    pub(super) added_exports: (u32, Vec<u8>),
    pub(super) start_func: Option<u32>,
    pub(super) added_elements: (u32, Vec<u8>),
    pub(super) coalesced_data: Option<(&'a ParsedModule, EmittedDataGroups)>,
    pub(super) code_mode: CodeEdit<'a>,
    pub(super) strip_linking: bool,
}

fn plan_instrument_data_coalesce(
    parsed: &ParsedModule,
) -> Result<(Option<EmittedDataGroups>, Option<DenseMap>), CliError> {
    let seg_count = parsed.data_segments.len();
    if seg_count <= 1 {
        return Ok((None, None));
    }
    let seg_count_u32 = u32::try_from(seg_count)
        .map_err(|_| CliError::new("data segment count exceeds u32"))?;
    let indexed = if parsed.bodies.iter().any(|b| b.uses_bulk_data) {
        let all_funcs: Vec<u32> = (parsed.num_imported_funcs..parsed.total_funcs()).collect();
        collect_indexed_data_segments(parsed, &all_funcs)?
    } else {
        DenseBitSet::new()
    };
    let all_data: Vec<u32> = (0..seg_count_u32).collect();
    let groups = coalesce_data_segment_list(parsed, &all_data, true, &indexed);
    if groups.len() == seg_count {
        return Ok((None, None));
    }
    let data_map = if indexed.is_empty() {
        None
    } else {
        let mut map = DenseMap::with_capacity(seg_count);
        for (out_idx, group) in groups.iter().enumerate() {
            let out_data = checked_dense_value(out_idx, "data segment index")?;
            for &in_idx in groups.members(group) {
                map.insert(in_idx, out_data);
            }
        }
        Some(map)
    };
    Ok((Some(groups), data_map))
}

const MANAGED_IDS: [u8; 7] = [1, 3, 6, 7, 8, 9, 10];

fn section_order(id: u8) -> u8 {
    match id {
        1 => 1,
        2 => 2,
        3 => 3,
        4 => 4,
        5 => 5,
        13 => 6,
        6 => 7,
        7 => 8,
        8 => 9,
        9 => 10,
        12 => 11,
        10 => 12,
        11 => 13,
        _ => 255,
    }
}

fn managed_slot(id: u8) -> Option<usize> {
    MANAGED_IDS.iter().position(|&m| m == id)
}

pub(super) fn rewrite_wasm_sections(
    bytes: &[u8],
    mut edits: SectionEdits<'_>,
) -> Result<Vec<u8>, CliError> {
    if bytes.len() < 8 || bytes[..8] != WASM_HEADER {
        return Err(CliError::new("invalid WebAssembly header"));
    }
    let mut out = Vec::with_capacity(bytes.len() + 4096);
    out.extend_from_slice(&WASM_HEADER);
    let mut emitted = [false; MANAGED_IDS.len()];
    let mut pos = 8usize;

    while pos < bytes.len() {
        let id = bytes[pos];
        let (sec_len, payload_start) = read_uleb128_u32(bytes, pos + 1)?;
        let payload_end = payload_start
            .checked_add(sec_len as usize)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| CliError::new("truncated WebAssembly section"))?;
        let payload = &bytes[payload_start..payload_end];
        pos = payload_end;

        if id == 0 {
            let (name_len, name_start) = read_uleb128_u32(payload, 0)?;
            let name_end = name_start
                .checked_add(name_len as usize)
                .filter(|&end| end <= payload.len())
                .ok_or_else(|| CliError::new("truncated WebAssembly custom section name"))?;
            let name = &payload[name_start..name_end];
            if edits.strip_linking
                && (name == b"linking"
                    || name.starts_with(b"reloc.")
                    || name == BUILD_ID_SECTION.as_bytes())
            {
                continue;
            }
            if name == b"name" {
                flush_missing_before(255, &mut emitted, &mut edits, &mut out)?;
            }
            write_section(0, payload, &mut out);
            continue;
        }

        let ord = section_order(id);
        flush_missing_before(ord, &mut emitted, &mut edits, &mut out)?;
        if let Some(slot) = managed_slot(id) {
            emit_managed(id, Some(payload), &mut edits, &mut out)?;
            emitted[slot] = true;
        } else if id == 12 && let Some((_, groups)) = &edits.coalesced_data {
            let mut count_buf = Vec::with_capacity(5);
            write_uleb128_u32(groups.len() as u32, &mut count_buf);
            write_section(12, &count_buf, &mut out);
        } else if id == 11 && let Some((parsed, groups)) = &edits.coalesced_data {
            write_raw_data_section(parsed, groups, &mut out)?;
        } else {
            write_section(id, payload, &mut out);
        }
    }
    flush_missing_before(255, &mut emitted, &mut edits, &mut out)?;
    Ok(out)
}

fn flush_missing_before(
    before_ord: u8,
    emitted: &mut [bool; MANAGED_IDS.len()],
    edits: &mut SectionEdits<'_>,
    out: &mut Vec<u8>,
) -> Result<(), CliError> {
    for (slot, &id) in MANAGED_IDS.iter().enumerate() {
        if !emitted[slot] && section_order(id) < before_ord {
            emit_managed(id, None, edits, out)?;
            emitted[slot] = true;
        }
    }
    Ok(())
}

fn emit_managed(
    id: u8,
    existing: Option<&[u8]>,
    edits: &mut SectionEdits<'_>,
    out: &mut Vec<u8>,
) -> Result<(), CliError> {
    match id {
        1 => write_extended_vec_section(1, existing, edits.added_types.0, &edits.added_types.1, out),
        3 => write_extended_vec_section(3, existing, edits.added_funcs.0, &edits.added_funcs.1, out),
        6 => write_extended_vec_section(6, existing, edits.added_globals.0, &edits.added_globals.1, out),
        7 => write_extended_vec_section(7, existing, edits.added_exports.0, &edits.added_exports.1, out),
        8 => {
            if let Some(start_fn) = edits.start_func {
                let mut buf = Vec::with_capacity(5);
                write_uleb128_u32(start_fn, &mut buf);
                write_section(8, &buf, out);
            } else if let Some(payload) = existing {
                write_section(8, payload, out);
            }
            Ok(())
        }
        9 => write_extended_vec_section(9, existing, edits.added_elements.0, &edits.added_elements.1, out),
        10 => match &mut edits.code_mode {
            CodeEdit::Append { count, bytes } => {
                write_extended_vec_section(10, existing, *count, bytes, out)
            }
            CodeEdit::Instrument {
                parsed,
                skip_descriptors,
                base_global,
                data_map,
                helper_count,
                helper_bodies,
                instrumented_count,
            } => write_instrumented_code_section(
                existing,
                parsed,
                skip_descriptors,
                *base_global,
                *data_map,
                *helper_count,
                helper_bodies,
                instrumented_count,
                out,
            ),
        },
        _ => Ok(()),
    }
}

fn write_extended_vec_section(
    id: u8,
    existing: Option<&[u8]>,
    added_count: u32,
    added_bytes: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), CliError> {
    if added_count == 0 {
        if let Some(payload) = existing {
            write_section(id, payload, out);
        }
        return Ok(());
    }
    let (orig_count, rest) = match existing {
        Some(payload) => {
            let (count, after) = read_uleb128_u32(payload, 0)?;
            (count, &payload[after..])
        }
        None => (0, &[][..]),
    };
    let total = orig_count.checked_add(added_count).ok_or_else(|| {
        error_fmt(format_args!("wasm section {id} entry count overflows u32"))
    })?;
    let mut buf = Vec::with_capacity(5 + rest.len() + added_bytes.len());
    write_uleb128_u32(total, &mut buf);
    buf.extend_from_slice(rest);
    buf.extend_from_slice(added_bytes);
    write_section(id, &buf, out);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_instrumented_code_section(
    existing: Option<&[u8]>,
    parsed: &ParsedModule,
    skip_descriptors: &crate::split::graph::WbindgenDescriptors,
    base_global: u32,
    data_map: Option<&DenseMap>,
    helper_count: u32,
    helper_bodies: &[u8],
    instrumented_count: &mut u32,
    out: &mut Vec<u8>,
) -> Result<(), CliError> {
    let (orig_count, payload, mut pos) = match existing {
        Some(p) => {
            let (c, after) = read_uleb128_u32(p, 0)?;
            (c, p, after)
        }
        None => (0, &[][..], 0),
    };
    if orig_count as usize != parsed.bodies.len() {
        return Err(error_fmt(format_args!(
            "code section body count {orig_count} does not match parsed count {}",
            parsed.bodies.len()
        )));
    }
    let total = orig_count
        .checked_add(helper_count)
        .ok_or_else(|| CliError::new("instrumented code section count overflows u32"))?;
    let mut sec = Vec::with_capacity(payload.len() + parsed.bodies.len() * 14 + helper_bodies.len() + 8);
    write_uleb128_u32(total, &mut sec);
    let mut prefix = Vec::with_capacity(16);
    let mut remapped_ops = Vec::new();

    for (d, body) in parsed.bodies.iter().enumerate() {
        let (body_len, body_start) = read_uleb128_u32(payload, pos)?;
        let body_end = body_start
            .checked_add(body_len as usize)
            .filter(|&end| end <= payload.len())
            .ok_or_else(|| CliError::new("truncated function body in code section"))?;
        pos = body_end;
        let raw_body = &payload[body_start..body_end];
        let func_idx = parsed.num_imported_funcs + d as u32;
        let locals_len = body.ops_start.saturating_sub(body.body_range.start);
        if locals_len > raw_body.len() {
            return Err(error_fmt(format_args!(
                "invalid locals header length {locals_len} for function {func_idx}"
            )));
        }
        let ops = if body.uses_bulk_data && let Some(map) = data_map {
            remapped_ops.clear();
            remap_bulk_data_ops(&raw_body[locals_len..], map, &mut remapped_ops)?;
            remapped_ops.as_slice()
        } else {
            &raw_body[locals_len..]
        };
        if skip_descriptors.is_compile_time_descriptor(func_idx) {
            let new_len = u32::try_from(locals_len + ops.len())
                .map_err(|_| CliError::new("instrumented function body exceeds u32"))?;
            write_uleb128_u32(new_len, &mut sec);
            sec.extend_from_slice(&raw_body[..locals_len]);
            sec.extend_from_slice(ops);
            continue;
        }
        let d_u32 = d as u32;
        let g = base_global + (d_u32 / 32);
        let mask = (1u32 << (d_u32 % 32)) as i32;
        prefix.clear();
        prefix.push(0x23); // global.get g
        write_uleb128_u32(g, &mut prefix);
        prefix.push(0x41); // i32.const mask
        write_sleb128_i64(i64::from(mask), &mut prefix);
        prefix.push(0x72); // i32.or
        prefix.push(0x24); // global.set g
        write_uleb128_u32(g, &mut prefix);

        let new_len = u32::try_from(locals_len + prefix.len() + ops.len())
            .map_err(|_| CliError::new("instrumented function body exceeds u32"))?;
        write_uleb128_u32(new_len, &mut sec);
        sec.extend_from_slice(&raw_body[..locals_len]);
        sec.extend_from_slice(&prefix);
        sec.extend_from_slice(ops);
        *instrumented_count += 1;
    }

    sec.extend_from_slice(helper_bodies);
    write_section(10, &sec, out);
    Ok(())
}
