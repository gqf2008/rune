//! Compact `Table(0)` placeholder-stub injection for `rune split --profile`.
//!
//! Within each module, stubs share one `(slot: i32) -> i32` loader helper per target chunk (which
//! returns `slot` so each stub pushes its slot constant once) and, for frequent
//! `(chunk, signature)` pairs, one shared forwarding helper that also factors out `call_indirect`.
//! Deferred stubs in `shared` or cold/feature chunks are installed from a `start` function via
//! `table.get` + `ref.is_null` + `table.set` so an already-loaded target chunk is never
//! overwritten.

use std::collections::{BTreeMap, BTreeSet};

use rune_core::fx::FxHashMap;
use wasmparser::{FuncType, Parser, Payload, RefType, TypeRef, ValType};

use crate::CliError;
use crate::args::error_fmt;
use crate::split::emit::validate_wasm;
use crate::split::patch::{write_sleb128_i64, write_str, write_uleb128_u32};
use crate::split::profile::wasm_edit::{
    CodeEdit, SectionEdits, TypeAppender, emit_const_i32_body, push_len_prefixed,
    rewrite_wasm_sections,
};
use crate::split::profile::{LOADER_SLOT_EXPORT, PlaceholderStub};
use crate::split::reloc::ParsedModule;

/// Minimum number of stubs sharing a `(chunk_idx, out_type)` pair before emitting a dedicated
/// `(params..., slot: i32) -> results...` helper to factor out `call_indirect` from each stub.
const DISPATCH_HELPER_MIN_STUBS: u32 = 12;

/// Maximum parameter count for a shared `(chunk_idx, out_type)` dispatch helper so the helper's
/// own body and type entry stay smaller than the bytes saved across callers.
const DISPATCH_HELPER_MAX_PARAMS: usize = 8;

/// Injects `Table(0)` placeholder stubs and the `__rune_split_loader_slot` export into an emitted
/// `main.wasm` binary (before hashing and stamping `rune_build_id`).
pub fn inject_placeholder_stubs(
    main_wasm: &[u8],
    module: &ParsedModule,
    stubs: &[PlaceholderStub],
    loader_slot: u32,
) -> Result<Vec<u8>, CliError> {
    if stubs.is_empty() {
        return Ok(main_wasm.to_vec());
    }
    inject_main_placeholder_stubs(main_wasm, module, stubs, loader_slot)
}

/// Like [`inject_placeholder_stubs`], but always exports `__rune_split_loader_slot` even when
/// `stubs` is empty (needed when only deferred chunks carry placeholder stubs).
pub(crate) fn inject_main_placeholder_stubs(
    main_wasm: &[u8],
    module: &ParsedModule,
    stubs: &[PlaceholderStub],
    loader_slot: u32,
) -> Result<Vec<u8>, CliError> {
    let meta = scan_module_meta(main_wasm, "main")?;
    if meta.has_loader_export {
        return Err(error_fmt(format_args!(
            "emitted `main` already exports `{LOADER_SLOT_EXPORT}`"
        )));
    }
    let orig_total_funcs = meta
        .num_imported_funcs
        .checked_add(meta.num_defined_funcs)
        .ok_or_else(|| CliError::new("function index overflow injecting placeholder stubs"))?;

    let mut type_pool = TypeAppender::new(&meta.types);
    let mut added_funcs = Vec::with_capacity(stubs.len() * 2 + 16);
    let mut added_code = Vec::with_capacity(stubs.len() * 16 + 64);
    let mut next_fn = orig_total_funcs;
    let mut slot_entries = Vec::new();

    if !stubs.is_empty() {
        slot_entries = emit_compact_stubs(
            module,
            stubs,
            loader_slot,
            &mut type_pool,
            &mut next_fn,
            &mut added_funcs,
            &mut added_code,
        )?;
    }

    let ty_void_to_i32 = type_pool.intern(&FuncType::new([], [ValType::I32]))?;
    let getter_fn_idx = alloc_fn(&mut next_fn, "loader slot getter")?;
    write_uleb128_u32(ty_void_to_i32, &mut added_funcs);
    let mut body_buf = Vec::new();
    emit_const_i32_body(loader_slot as i32, &mut body_buf);
    push_len_prefixed(&body_buf, &mut added_code);

    let mut added_exports = Vec::with_capacity(LOADER_SLOT_EXPORT.len() + 8);
    write_str(LOADER_SLOT_EXPORT, &mut added_exports);
    added_exports.push(0x00);
    write_uleb128_u32(getter_fn_idx, &mut added_exports);

    slot_entries.sort_unstable_by_key(|&(slot, _)| slot);
    let (elem_runs, added_elements) = encode_active_element_runs(&slot_entries);
    let added_fn_count = next_fn - orig_total_funcs;

    let edits = SectionEdits {
        added_types: (type_pool.added_count, type_pool.added_bytes),
        added_funcs: (added_fn_count, added_funcs),
        added_globals: (0, Vec::new()),
        added_exports: (1, added_exports),
        start_func: None,
        added_elements: (elem_runs, added_elements),
        coalesced_data: None,
        code_mode: CodeEdit::Append { count: added_fn_count, bytes: added_code },
        strip_linking: false,
    };

    let out = rewrite_wasm_sections(main_wasm, edits)?;
    validate_wasm(&out, "main")?;
    Ok(out)
}

/// Injects deferred placeholder stubs into an emitted `shared` or feature/cold chunk binary.
///
/// Each stub is declared via a declarative element segment and installed from a `start` function
/// only when `Table(0)[slot]` is still `ref.null`, so an already-loaded target chunk is never
/// overwritten regardless of chunk load order.
pub(crate) fn inject_chunk_placeholder_stubs(
    chunk_wasm: &[u8],
    label: &str,
    module: &ParsedModule,
    stubs: &[PlaceholderStub],
    loader_slot: u32,
) -> Result<Vec<u8>, CliError> {
    if stubs.is_empty() {
        return Ok(chunk_wasm.to_vec());
    }
    let meta = scan_module_meta(chunk_wasm, label)?;
    let orig_total_funcs = meta
        .num_imported_funcs
        .checked_add(meta.num_defined_funcs)
        .ok_or_else(|| CliError::new("function index overflow injecting chunk stubs"))?;

    let mut type_pool = TypeAppender::new(&meta.types);
    let mut added_funcs = Vec::with_capacity(stubs.len() * 2 + 16);
    let mut added_code = Vec::with_capacity(stubs.len() * 24 + 64);
    let mut next_fn = orig_total_funcs;

    let mut slot_entries = emit_compact_stubs(
        module,
        stubs,
        loader_slot,
        &mut type_pool,
        &mut next_fn,
        &mut added_funcs,
        &mut added_code,
    )?;
    slot_entries.sort_unstable_by_key(|&(slot, _)| slot);

    // Helper: (slot: i32, stub: funcref) -> () { if (ref.is_null(table.get 0 slot)) table.set 0 slot stub }
    let ty_install =
        type_pool.intern(&FuncType::new([ValType::I32, ValType::Ref(RefType::FUNCREF)], []))?;
    let install_fn_idx = alloc_fn(&mut next_fn, "chunk stub installer helper")?;
    write_uleb128_u32(ty_install, &mut added_funcs);
    const INSTALL_BODY: [u8; 16] = [
        0x00, // 0 locals
        0x20, 0x00, // local.get 0
        0x25, 0x00, // table.get 0
        0xD1, // ref.is_null
        0x04, 0x40, // if
        0x20, 0x00, //   local.get 0
        0x20, 0x01, //   local.get 1
        0x26, 0x00, //   table.set 0
        0x0B, // end
        0x0B, // end
    ];
    push_len_prefixed(&INSTALL_BODY, &mut added_code);

    // Start function: install each stub conditionally, then chain any prior start function.
    let ty_void = type_pool.intern(&FuncType::new([], []))?;
    let start_fn_idx = alloc_fn(&mut next_fn, "chunk stub start")?;
    write_uleb128_u32(ty_void, &mut added_funcs);
    let mut start_body = Vec::with_capacity(slot_entries.len() * 10 + 8);
    start_body.push(0x00); // 0 locals
    for &(slot, stub_fn_idx) in &slot_entries {
        start_body.push(0x41); // i32.const slot
        write_sleb128_i64(i64::from(slot as i32), &mut start_body);
        start_body.push(0xD2); // ref.func stub_fn_idx
        write_uleb128_u32(stub_fn_idx, &mut start_body);
        start_body.push(0x10); // call $install_if_null
        write_uleb128_u32(install_fn_idx, &mut start_body);
    }
    if let Some(prev_start) = meta.start_func {
        start_body.push(0x10);
        write_uleb128_u32(prev_start, &mut start_body);
    }
    start_body.push(0x0B); // end
    push_len_prefixed(&start_body, &mut added_code);

    // Declarative element segment (kind 3, elemkind 0x00 = funcref) so `ref.func` validates.
    let mut decl_elem = Vec::with_capacity(slot_entries.len() * 3 + 8);
    decl_elem.extend_from_slice(&[0x03, 0x00]);
    write_uleb128_u32(slot_entries.len() as u32, &mut decl_elem);
    for &(_, stub_fn_idx) in &slot_entries {
        write_uleb128_u32(stub_fn_idx, &mut decl_elem);
    }

    let added_fn_count = next_fn - orig_total_funcs;
    let edits = SectionEdits {
        added_types: (type_pool.added_count, type_pool.added_bytes),
        added_funcs: (added_fn_count, added_funcs),
        added_globals: (0, Vec::new()),
        added_exports: (0, Vec::new()),
        start_func: Some(start_fn_idx),
        added_elements: (1, decl_elem),
        coalesced_data: None,
        code_mode: CodeEdit::Append { count: added_fn_count, bytes: added_code },
        strip_linking: false,
    };

    let out = rewrite_wasm_sections(chunk_wasm, edits)?;
    validate_wasm(&out, label)?;
    Ok(out)
}

/// Emits shared per-chunk loader helpers, optional per-`(chunk, type)` dispatch helpers, and
/// compact stub bodies, returning `(table_slot, stub_func_idx)` for each stub.
#[allow(clippy::too_many_arguments)]
fn emit_compact_stubs(
    module: &ParsedModule,
    stubs: &[PlaceholderStub],
    loader_slot: u32,
    type_pool: &mut TypeAppender,
    next_fn: &mut u32,
    added_funcs: &mut Vec<u8>,
    added_code: &mut Vec<u8>,
) -> Result<Vec<(u32, u32)>, CliError> {
    let ty_loader = type_pool.intern(&FuncType::new([ValType::I32, ValType::I32], []))?;
    let ty_i32_to_i32 = type_pool.intern(&FuncType::new([ValType::I32], [ValType::I32]))?;

    let mut distinct_chunks = BTreeSet::new();
    let mut pair_counts: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    let mut stub_types: Vec<(u32, u32)> = Vec::with_capacity(stubs.len());
    for stub in stubs {
        let func_ty = module.types.get(stub.input_type_idx as usize).ok_or_else(|| {
            error_fmt(format_args!(
                "placeholder stub type index {} out of range",
                stub.input_type_idx
            ))
        })?;
        let out_ty = type_pool.intern(func_ty)?;
        let param_count = func_ty.params().len() as u32;
        stub_types.push((out_ty, param_count));
        distinct_chunks.insert(stub.chunk_idx);
        let entry = pair_counts.entry((stub.chunk_idx, out_ty)).or_insert((0, stub.input_type_idx));
        entry.0 += 1;
    }

    // Place shared helpers BEFORE the stubs so their function indices get the shortest ULEB128.
    let mut body_buf = Vec::new();
    let mut chunk_helpers: FxHashMap<u32, u32> = FxHashMap::default();
    for chunk_idx in distinct_chunks {
        let fn_idx = alloc_fn(next_fn, "chunk loader helper")?;
        write_uleb128_u32(ty_i32_to_i32, added_funcs);
        emit_chunk_loader_helper_body(chunk_idx, loader_slot, ty_loader, &mut body_buf);
        push_len_prefixed(&body_buf, added_code);
        chunk_helpers.insert(chunk_idx, fn_idx);
    }

    let mut dispatch_helpers: FxHashMap<(u32, u32), u32> = FxHashMap::default();
    for ((chunk_idx, out_ty), (count, input_type_idx)) in pair_counts {
        if count < DISPATCH_HELPER_MIN_STUBS {
            continue;
        }
        let func_ty = &module.types[input_type_idx as usize];
        if func_ty.params().len() > DISPATCH_HELPER_MAX_PARAMS {
            continue;
        }
        let mut params = Vec::with_capacity(func_ty.params().len() + 1);
        params.extend_from_slice(func_ty.params());
        params.push(ValType::I32);
        let helper_ty =
            type_pool.intern(&FuncType::new(params, func_ty.results().iter().copied()))?;
        let fn_idx = alloc_fn(next_fn, "stub dispatch helper")?;
        write_uleb128_u32(helper_ty, added_funcs);
        let load_fn = chunk_helpers[&chunk_idx];
        emit_dispatch_helper_body(func_ty.params().len() as u32, load_fn, out_ty, &mut body_buf);
        push_len_prefixed(&body_buf, added_code);
        dispatch_helpers.insert((chunk_idx, out_ty), fn_idx);
    }

    let mut slot_entries = Vec::with_capacity(stubs.len());
    for (stub, &(out_ty, param_count)) in stubs.iter().zip(&stub_types) {
        let stub_fn_idx = alloc_fn(next_fn, "placeholder stub")?;
        write_uleb128_u32(out_ty, added_funcs);
        if let Some(&dispatch_fn) = dispatch_helpers.get(&(stub.chunk_idx, out_ty)) {
            emit_forwarding_stub_body(param_count, stub.slot, dispatch_fn, &mut body_buf);
        } else {
            let load_fn = chunk_helpers[&stub.chunk_idx];
            emit_compact_stub_body(param_count, stub.slot, load_fn, out_ty, &mut body_buf);
        }
        push_len_prefixed(&body_buf, added_code);
        slot_entries.push((stub.slot, stub_fn_idx));
    }
    Ok(slot_entries)
}

fn alloc_fn(next_fn: &mut u32, what: &str) -> Result<u32, CliError> {
    let idx = *next_fn;
    *next_fn = next_fn
        .checked_add(1)
        .ok_or_else(|| error_fmt(format_args!("{what} function index overflow")))?;
    Ok(idx)
}

/// `(slot: i32) -> i32`: invokes `Table(0)[loader_slot](chunk_idx, slot)` and returns `slot`.
fn emit_chunk_loader_helper_body(
    chunk_idx: u32,
    loader_slot: u32,
    loader_ty: u32,
    buf: &mut Vec<u8>,
) {
    buf.clear();
    buf.push(0x00); // 0 locals
    buf.push(0x41); // i32.const chunk_idx
    write_sleb128_i64(i64::from(chunk_idx as i32), buf);
    buf.extend_from_slice(&[0x20, 0x00]); // local.get 0 (slot)
    buf.push(0x41); // i32.const loader_slot
    write_sleb128_i64(i64::from(loader_slot as i32), buf);
    buf.push(0x11); // call_indirect
    write_uleb128_u32(loader_ty, buf);
    buf.push(0x00); // table 0
    buf.extend_from_slice(&[0x20, 0x00, 0x0B]); // local.get 0; end
}

/// `(p0..p_{n-1}, slot: i32) -> R`: loads the chunk via `load_fn(slot)` and calls `Table(0)[slot]`.
fn emit_dispatch_helper_body(param_count: u32, load_fn: u32, target_ty: u32, buf: &mut Vec<u8>) {
    buf.clear();
    buf.push(0x00); // 0 locals
    for p in 0..=param_count {
        buf.push(0x20); // local.get p (params followed by slot)
        write_uleb128_u32(p, buf);
    }
    buf.push(0x10); // call $load_chunk_C -> returns slot
    write_uleb128_u32(load_fn, buf);
    buf.push(0x11); // call_indirect
    write_uleb128_u32(target_ty, buf);
    buf.push(0x00); // table 0
    buf.push(0x0B); // end
}

/// `(p0..p_{n-1}) -> R`: forwards params + `target_slot` to a shared `(chunk, type)` helper.
fn emit_forwarding_stub_body(
    param_count: u32,
    target_slot: u32,
    dispatch_fn: u32,
    buf: &mut Vec<u8>,
) {
    buf.clear();
    buf.push(0x00); // 0 locals
    for p in 0..param_count {
        buf.push(0x20); // local.get p
        write_uleb128_u32(p, buf);
    }
    buf.push(0x41); // i32.const target_slot
    write_sleb128_i64(i64::from(target_slot as i32), buf);
    buf.push(0x10); // call $dispatch_C_T
    write_uleb128_u32(dispatch_fn, buf);
    buf.push(0x0B); // end
}

/// `(p0..p_{n-1}) -> R`: pushes params, calls `load_fn(target_slot)` (returning `target_slot`),
/// and re-dispatches through `Table(0)[target_slot]`.
fn emit_compact_stub_body(
    param_count: u32,
    target_slot: u32,
    load_fn: u32,
    target_ty: u32,
    buf: &mut Vec<u8>,
) {
    buf.clear();
    buf.push(0x00); // 0 locals
    for p in 0..param_count {
        buf.push(0x20); // local.get p
        write_uleb128_u32(p, buf);
    }
    buf.push(0x41); // i32.const target_slot
    write_sleb128_i64(i64::from(target_slot as i32), buf);
    buf.push(0x10); // call $load_chunk_C -> returns target_slot
    write_uleb128_u32(load_fn, buf);
    buf.push(0x11); // call_indirect
    write_uleb128_u32(target_ty, buf);
    buf.push(0x00); // table 0
    buf.push(0x0B); // end
}

fn encode_active_element_runs(entries: &[(u32, u32)]) -> (u32, Vec<u8>) {
    let mut out = Vec::new();
    let mut runs = 0u32;
    let mut i = 0usize;
    while i < entries.len() {
        let start_slot = entries[i].0;
        let mut end = i + 1;
        while end < entries.len() && entries[end].0 == entries[end - 1].0.saturating_add(1) {
            end += 1;
        }
        out.extend_from_slice(&[0x00, 0x41]);
        write_sleb128_i64(i64::from(start_slot as i32), &mut out);
        out.push(0x0B);
        write_uleb128_u32((end - i) as u32, &mut out);
        for &(_, fn_idx) in &entries[i..end] {
            write_uleb128_u32(fn_idx, &mut out);
        }
        runs += 1;
        i = end;
    }
    (runs, out)
}

struct ModuleMeta {
    types: Vec<FuncType>,
    num_imported_funcs: u32,
    num_defined_funcs: u32,
    has_loader_export: bool,
    start_func: Option<u32>,
}

fn scan_module_meta(bytes: &[u8], label: &str) -> Result<ModuleMeta, CliError> {
    let mut types = Vec::new();
    let mut num_imported_funcs = 0u32;
    let mut num_defined_funcs = 0u32;
    let mut has_loader_export = false;
    let mut start_func = None;
    for payload in Parser::new(0).parse_all(bytes) {
        match payload
            .map_err(|e| error_fmt(format_args!("failed to scan emitted {label} wasm: {e}")))?
        {
            Payload::TypeSection(reader) => {
                for ty in reader.into_iter_err_on_gc_types() {
                    types.push(ty.map_err(|e| {
                        error_fmt(format_args!("invalid type in {label} wasm: {e}"))
                    })?);
                }
            }
            Payload::ImportSection(reader) => {
                for imp in reader {
                    let imp = imp.map_err(|e| {
                        error_fmt(format_args!("invalid import in {label} wasm: {e}"))
                    })?;
                    if matches!(imp.ty, TypeRef::Func(_)) {
                        num_imported_funcs += 1;
                    }
                }
            }
            Payload::FunctionSection(reader) => {
                num_defined_funcs = reader.count();
            }
            Payload::ExportSection(reader) => {
                for exp in reader {
                    let exp = exp.map_err(|e| {
                        error_fmt(format_args!("invalid export in {label} wasm: {e}"))
                    })?;
                    if exp.name == LOADER_SLOT_EXPORT {
                        has_loader_export = true;
                    }
                }
            }
            Payload::StartSection { func, .. } => {
                start_func = Some(func);
            }
            _ => {}
        }
    }
    Ok(ModuleMeta { types, num_imported_funcs, num_defined_funcs, has_loader_export, start_func })
}
