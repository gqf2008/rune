use std::cell::Cell;
use std::rc::Rc;

use super::Resources;
use crate::Tx;

#[derive(Debug, PartialEq, Eq)]
struct NonSendEngine {
    ticks: u32,
    local: Rc<Cell<u32>>,
}

#[derive(Debug, PartialEq, Eq)]
struct Config {
    label: &'static str,
}

#[test]
fn empty_resources_and_tx_stay_zero_alloc_and_compact() {
    assert_eq!(std::mem::size_of::<Resources>(), std::mem::size_of::<Option<Rc<()>>>());
    assert!(std::mem::size_of::<Tx>() <= 400);

    let r = Resources::default();
    assert!(r.is_empty());
    assert!(r.ptr_eq(&Resources::default()));
    assert!(r.try_get::<Config>().is_none());
    assert!(r.try_get_mut::<Config>().is_none());
    assert!(format!("{r:?}").contains("len: 0"));

    let tx = Tx::default();
    assert!(tx.try_resource::<Config>().is_none());
    assert!(tx.try_resource_mut::<Config>().is_none());
    assert!(tx.cold().is_none());
}

#[test]
fn tx_allows_simultaneous_distinct_borrows_and_non_send_values() {
    let mut store = Resources::default();
    store.insert(NonSendEngine { ticks: 1, local: Rc::new(Cell::new(10)) });
    store.insert(Config { label: "main" });

    let mut tx = Tx::default();
    tx.cold_mut().resources = store.clone();
    assert!(tx.is_clean_for_text_coalesce());

    {
        let mut engine = tx.resource_mut::<NonSendEngine>();
        let cfg = tx.resource::<Config>();
        assert_eq!(cfg.label, "main");
        engine.ticks += 4;
        engine.local.set(42);
    }

    let seen = store.try_get::<NonSendEngine>().expect("engine registered");
    assert_eq!(seen.ticks, 5);
    assert_eq!(seen.local.get(), 42);
}

#[test]
fn inherit_from_shares_parent_slots_and_preserves_child_overrides() {
    let mut parent = Resources::default();
    parent.insert(NonSendEngine { ticks: 7, local: Rc::new(Cell::new(0)) });
    parent.insert(Config { label: "parent" });

    let mut empty_child = Resources::default();
    empty_child.inherit_from(&parent);
    assert!(empty_child.ptr_eq(&parent));

    let mut child = Resources::default();
    child.insert(Config { label: "child" });
    child.inherit_from(&parent);
    assert!(!child.ptr_eq(&parent));

    child.try_get_mut::<NonSendEngine>().expect("inherited engine").ticks = 99;
    assert_eq!(parent.try_get::<NonSendEngine>().expect("parent engine").ticks, 99);
    assert_eq!(child.try_get::<Config>().expect("child config").label, "child");
    assert_eq!(parent.try_get::<Config>().expect("parent config").label, "parent");
}

#[test]
fn insert_replaces_without_mutating_existing_clone_map() {
    let mut a = Resources::default();
    a.insert(Config { label: "v1" });
    let b = a.clone();
    a.insert(Config { label: "v2" });
    assert_eq!(a.try_get::<Config>().expect("a").label, "v2");
    assert_eq!(b.try_get::<Config>().expect("b").label, "v1");
}

#[test]
#[should_panic(expected = "is not registered")]
fn tx_resource_panics_when_missing() {
    let tx = Tx::default();
    let _ = tx.resource::<Config>();
}

#[test]
#[should_panic(expected = "is not registered")]
fn tx_resource_mut_panics_when_missing() {
    let tx = Tx::default();
    let _ = tx.resource_mut::<Config>();
}

#[test]
#[should_panic(expected = "already borrowed")]
fn tx_resource_mut_panics_on_conflicting_borrow() {
    let mut store = Resources::default();
    store.insert(Config { label: "only" });
    let mut tx = Tx::default();
    tx.cold_mut().resources = store;
    let _r = tx.resource::<Config>();
    let _w = tx.resource_mut::<Config>();
}
