//! Reachability-scoped `Table(0)` dispatch-slot and placeholder-stub placement for
//! `rune split --profile`.
//!
//! Only cold slots that `main` itself can reach (direct calls, `TableIndex*` relocations in `main`
//! code/data, `i32` global initializers, or orphan active table entries with no `TableIndex*`
//! relocation anywhere) get placeholder stubs in `main.wasm`. Cold slots referenced exclusively by
//! their own chunk need no stub, and slots referenced only by `shared` or another chunk are
//! deferred to the referencing module.

use std::sync::Arc;

use rune_core::fx::FxHashMap;
use wasmparser::{RefType, RelocationType, TableType, TypeRef, ValType};

use crate::CliError;
use crate::args::error_fmt;
use crate::split::abi::{MAIN_IMPORT_MODULE, MAIN_MODULE_NAME};
use crate::split::dense::{DenseBitSet, DenseMap, SlotMap, check_dense_index, checked_dense_value};
use crate::split::graph::{
    OwnerSlot, WbindgenDescriptors, func_slot, is_table_index_reloc, sort_funcs_canonical,
};
use crate::split::plan::ModulePlan;
use crate::split::profile::{PlaceholderStub, SlotMapEntry};
use crate::split::reloc::{LinkingSymbol, ParsedModule, eval_const_i32_signed};

/// Placeholder stubs partitioned by the module responsible for installing them.
#[derive(Debug, Clone, Default)]
pub(super) struct StubPlacement {
    pub(super) main: Vec<PlaceholderStub>,
    pub(super) shared: Vec<PlaceholderStub>,
    pub(super) chunks: Vec<Vec<PlaceholderStub>>,
}

impl StubPlacement {
    pub(super) fn is_empty(&self) -> bool {
        self.main.is_empty() && self.shared.is_empty() && self.chunks.iter().all(Vec::is_empty)
    }
}

/// Output of [`assign_profile_table_slots`].
pub(super) struct PlannedTableSlots {
    pub(super) dispatch_slots: DenseMap,
    pub(super) all_table_slots: Arc<DenseMap>,
    pub(super) table_type: TableType,
    pub(super) stubs: StubPlacement,
    pub(super) slot_map: Vec<SlotMapEntry>,
    pub(super) loader_slot: Option<u32>,
}

fn stub_symbol_name(module: &ParsedModule, func_idx: u32) -> String {
    module
        .func_names
        .get(func_idx)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("func#{func_idx}"))
}

/// Assigns cross-module `Table(0)` dispatch slots and places placeholder stubs only in the modules
/// that can reach each unloaded cold slot.
#[allow(clippy::too_many_arguments)]
pub(super) fn assign_profile_table_slots(
    module: &ParsedModule,
    split_func_set: &DenseBitSet,
    wbg: &WbindgenDescriptors,
    existing_slots: &SlotMap,
    func_slots: &[OwnerSlot],
    data_slots: &[OwnerSlot],
    chunk_names: &[String],
    cold_start_idx: u32,
) -> Result<PlannedTableSlots, CliError> {
    let num_chunks = chunk_names.len();
    let total_funcs = module.total_funcs() as usize;
    let imported = module.num_imported_funcs;
    let mut all_table_slots = DenseMap::with_capacity(total_funcs);
    let mut extra_existing_slots: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
    let mut max_existing = existing_slots.max_end.max(1);

    for (slot, func_idx) in existing_slots.iter() {
        check_dense_index(func_idx, total_funcs, "active element function")?;
        let slot = checked_dense_value(slot as usize, "table slot")?;
        if !all_table_slots.contains_key(func_idx) {
            all_table_slots.insert(func_idx, slot);
        } else {
            extra_existing_slots.entry(func_idx).or_default().push(slot);
        }
        max_existing = max_existing.max(slot + 1);
    }

    // Track cross-owner references and whether each function has any `TableIndex*` relocation.
    let mut needs_dispatch = split_func_set.clone();
    let mut has_any_table_reloc = DenseBitSet::with_capacity_bits(total_funcs);
    let mut main_refs = DenseBitSet::with_capacity_bits(total_funcs);
    let mut shared_refs = DenseBitSet::new();
    let mut chunk_refs: Vec<Vec<u32>> = vec![Vec::new(); num_chunks];

    let mut record_ref = |caller_owner: OwnerSlot, callee: u32, is_table_reloc: bool| {
        if callee < imported || (callee as usize) >= total_funcs || wbg.is_compile_time_descriptor(callee) {
            return;
        }
        if is_table_reloc {
            has_any_table_reloc.insert(callee);
        }
        let target_owner = func_slot(imported, func_slots, callee);
        if let OwnerSlot::Chunk(c) = target_owner
            && target_owner != caller_owner
        {
            needs_dispatch.insert(callee);
            if c >= cold_start_idx {
                match caller_owner {
                    OwnerSlot::Main => {
                        main_refs.insert(callee);
                    }
                    OwnerSlot::Shared => {
                        shared_refs.insert(callee);
                    }
                    OwnerSlot::Chunk(a) => {
                        chunk_refs[a as usize].push(callee);
                    }
                    OwnerSlot::Unassigned => {}
                }
            }
        }
    };

    for (off, &owner) in func_slots.iter().enumerate() {
        if owner == OwnerSlot::Unassigned {
            continue;
        }
        let body = &module.bodies[off];
        for &callee in module.edges.direct_funcs(&body.direct_funcs) {
            record_ref(owner, callee, false);
        }
        for reloc in &body.relocs {
            let is_tbl = is_table_index_reloc(reloc.entry.ty);
            if (is_tbl
                || matches!(
                    reloc.entry.ty,
                    RelocationType::FunctionIndexLeb
                        | RelocationType::FunctionIndexI32
                        | RelocationType::FunctionOffsetI32
                        | RelocationType::FunctionOffsetI64
                ))
                && let Some(LinkingSymbol::Func { index, .. }) =
                    module.linking.symbols.get(reloc.entry.index as usize)
            {
                record_ref(owner, *index, is_tbl);
            }
        }
    }
    for (d, &owner) in data_slots.iter().enumerate() {
        if owner == OwnerSlot::Unassigned {
            continue;
        }
        for reloc in &module.data_segments[d].relocs {
            let is_tbl = is_table_index_reloc(reloc.entry.ty);
            if (is_tbl
                || matches!(
                    reloc.entry.ty,
                    RelocationType::FunctionIndexI32
                        | RelocationType::FunctionOffsetI32
                        | RelocationType::FunctionOffsetI64
                ))
                && let Some(LinkingSymbol::Func { index, .. }) =
                    module.linking.symbols.get(reloc.entry.index as usize)
            {
                record_ref(owner, *index, is_tbl);
            }
        }
    }

    let existing_table = module.primary_table_type();
    // Conditional chunk-side `ref.is_null` installation requires unpopulated `Table(0)` slots to
    // start as `ref.null func`. Imported tables or tables with an explicit init expression keep
    // all stubs in `main`.
    let can_defer = !matches!(existing_table, Some((true, _, _)))
        && !module.defined_tables.first().is_some_and(|t| t.init_expr.is_some());
    let (all_existing_main, global_const_slots) = if can_defer {
        collect_global_table_refs(module, max_existing)?
    } else {
        (true, DenseBitSet::new())
    };

    let mut placement = StubPlacement {
        main: Vec::new(),
        shared: Vec::new(),
        chunks: vec![Vec::new(); num_chunks],
    };
    let mut main_stub_slots = DenseBitSet::new();
    let mut slot_map_seen = DenseBitSet::new();
    let mut slot_map = Vec::new();
    let mut record_slot_map = |slot: u32, chunk_idx: u32, func_idx: u32| {
        if slot_map_seen.insert(slot) {
            slot_map.push(SlotMapEntry {
                slot,
                chunk: chunk_names[chunk_idx as usize].clone(),
                symbol: stub_symbol_name(module, func_idx),
            });
        }
    };

    for (slot, func_idx) in existing_slots.iter() {
        if wbg.is_compile_time_descriptor(func_idx) {
            continue;
        }
        let OwnerSlot::Chunk(c) = func_slot(imported, func_slots, func_idx) else {
            continue;
        };
        if c < cold_start_idx {
            continue;
        }
        let in_main = !can_defer
            || all_existing_main
            || global_const_slots.contains(slot)
            || !has_any_table_reloc.contains(func_idx)
            || main_refs.contains(func_idx);
        if in_main && main_stub_slots.insert(slot) {
            placement.main.push(PlaceholderStub {
                slot,
                chunk_idx: c,
                input_type_idx: module.func_type_index(func_idx)?,
            });
            record_slot_map(slot, c, func_idx);
        }
    }

    let table_initial = match existing_table {
        Some((_, _, t)) => u32::try_from(t.initial).map_err(|_| {
            error_fmt(format_args!("primary table initial size {} exceeds u32", t.initial))
        })?,
        None => 0,
    };
    let mut next_slot = table_initial.max(max_existing).max(1);
    let mut alloc_slot = |what: &str| -> Result<u32, CliError> {
        let s = next_slot;
        next_slot = next_slot
            .checked_add(1)
            .filter(|&n| n != u32::MAX)
            .ok_or_else(|| error_fmt(format_args!("table slot overflow assigning {what}")))?;
        Ok(s)
    };

    let mut dispatch_order: Vec<u32> = needs_dispatch.iter().collect();
    sort_funcs_canonical(module, &mut dispatch_order);
    let mut dispatch_slots = DenseMap::with_capacity(total_funcs);
    for func_idx in dispatch_order {
        check_dense_index(func_idx, total_funcs, "dispatch function")?;
        let slot = match all_table_slots.get(func_idx) {
            Some(s) => s,
            None => alloc_slot("dispatch slot")?,
        };
        dispatch_slots.insert(func_idx, slot);
        all_table_slots.insert(func_idx, slot);
        if let OwnerSlot::Chunk(c) = func_slot(imported, func_slots, func_idx)
            && c >= cold_start_idx
            && (!can_defer || main_refs.contains(func_idx))
            && main_stub_slots.insert(slot)
        {
            placement.main.push(PlaceholderStub {
                slot,
                chunk_idx: c,
                input_type_idx: module.func_type_index(func_idx)?,
            });
            record_slot_map(slot, c, func_idx);
        }
    }

    if can_defer {
        let mut push_deferred =
            |func_idx: u32, out: &mut Vec<PlaceholderStub>| -> Result<(), CliError> {
                let OwnerSlot::Chunk(c) = func_slot(imported, func_slots, func_idx) else {
                    return Ok(());
                };
                if c < cold_start_idx {
                    return Ok(());
                }
                let input_type_idx = module.func_type_index(func_idx)?;
                if let Some(slot) = all_table_slots.get(func_idx)
                    && !main_stub_slots.contains(slot)
                {
                    out.push(PlaceholderStub { slot, chunk_idx: c, input_type_idx });
                    record_slot_map(slot, c, func_idx);
                }
                if let Some(extras) = extra_existing_slots.get(&func_idx) {
                    for &slot in extras {
                        if !main_stub_slots.contains(slot) {
                            out.push(PlaceholderStub { slot, chunk_idx: c, input_type_idx });
                            record_slot_map(slot, c, func_idx);
                        }
                    }
                }
                Ok(())
            };

        for func_idx in shared_refs.iter() {
            push_deferred(func_idx, &mut placement.shared)?;
        }
        placement.shared.sort_unstable_by_key(|s| s.slot);
        placement.shared.dedup_by_key(|s| s.slot);

        for (c_idx, mut refs) in chunk_refs.into_iter().enumerate() {
            if refs.is_empty() {
                continue;
            }
            refs.sort_unstable();
            refs.dedup();
            let out = &mut placement.chunks[c_idx];
            for func_idx in refs {
                push_deferred(func_idx, out)?;
            }
            out.sort_unstable_by_key(|s| s.slot);
            out.dedup_by_key(|s| s.slot);
        }
    }

    placement.main.sort_unstable_by_key(|s| s.slot);
    slot_map.sort_unstable_by_key(|e| e.slot);
    let loader_slot = if placement.is_empty() {
        None
    } else {
        Some(alloc_slot("profile loader slot")?)
    };

    let table_type = match existing_table {
        Some((_, _, mut tt)) => {
            tt.initial = tt.initial.max(next_slot as u64);
            if let Some(max) = tt.maximum {
                tt.maximum = Some(max.max(tt.initial));
            }
            tt
        }
        None => TableType {
            element_type: RefType::FUNCREF,
            table64: false,
            initial: next_slot as u64,
            maximum: None,
            shared: false,
        },
    };

    Ok(PlannedTableSlots {
        dispatch_slots,
        all_table_slots: Arc::new(all_table_slots),
        table_type,
        stubs: placement,
        slot_map,
        loader_slot,
    })
}

/// Ensures a `shared` or feature/cold chunk carrying deferred placeholder stubs imports `Table(0)`
/// with a minimum size covering its stub slots and `loader_slot`.
pub(super) fn ensure_table_import_for_stubs(
    plan: &mut ModulePlan,
    stubs: &[PlaceholderStub],
    loader_slot: u32,
    base_table: TableType,
    stable_names: bool,
) {
    if stubs.is_empty() {
        return;
    }
    let min_needed = stubs
        .iter()
        .map(|s| u64::from(s.slot) + 1)
        .max()
        .unwrap_or(0)
        .max(u64::from(loader_slot) + 1)
        .min(base_table.initial);
    match &mut plan.import_table {
        Some((_, _, tt)) => {
            if stable_names {
                tt.initial = tt.initial.max(min_needed);
            }
        }
        None => {
            let tt = if stable_names {
                TableType { initial: min_needed, maximum: None, ..base_table }
            } else {
                base_table
            };
            plan.import_table =
                Some((MAIN_IMPORT_MODULE.into(), "__indirect_function_table".into(), tt));
            if !plan.manifest_imports.iter().any(|m| m == MAIN_MODULE_NAME) {
                plan.manifest_imports.insert(0, MAIN_MODULE_NAME.into());
            }
        }
    }
}

/// Scans `i32` globals (which carry no `reloc.*` section under `--emit-relocs`) for potential
/// `Table(0)` slot indices. Returns `(true, _)` if any imported or unresolvable `i32` global
/// exists, forcing all existing cold slots to stay stubbed in `main`.
fn collect_global_table_refs(
    module: &ParsedModule,
    max_existing: u32,
) -> Result<(bool, DenseBitSet), CliError> {
    for imp in &module.imports {
        if let TypeRef::Global(gt) = imp.ty
            && gt.content_type == ValType::I32
        {
            return Ok((true, DenseBitSet::new()));
        }
    }
    let mut const_slots = DenseBitSet::new();
    for g in &module.defined_globals {
        if g.ty.content_type != ValType::I32 {
            continue;
        }
        match eval_const_i32_signed(
            &module.raw,
            g.init_expr_range.clone(),
            module.num_imported_globals,
            &module.defined_globals,
        )? {
            Some(v) => {
                if let Ok(slot) = u32::try_from(v)
                    && slot < max_existing
                {
                    const_slots.insert(slot);
                }
            }
            None => return Ok((true, DenseBitSet::new())),
        }
    }
    Ok((false, const_slots))
}
