//! App-scoped, UI-thread typed resources shared across [`Cx`] (read-only), [`Tx`](crate::Tx)
//! (read/write), and `Runtime` (read/write).
//!
//! Unlike [`Provided`](super::Provided), resources are registered on `App` or `Runtime` for the
//! lifetime of the app, support interior mutability on `Tx` and `Runtime` via per-type [`RefCell`]
//! borrows, and are intentionally non-reactive for [`memo`](crate::memo).

use std::any::{Any, TypeId};
use std::cell::{Ref, RefCell, RefMut};
use std::fmt;
use std::rc::Rc;

use rune_core::fx::FxHashMap;

use super::Cx;

/// UI-thread store of app-scoped typed resources keyed by [`TypeId`].
///
/// Empty stores hold `None` (one pointer, zero heap allocation). Each registered `T` lives in its
/// own `Rc<RefCell<T>>` so distinct resource types can be borrowed simultaneously and child
/// windows can inherit parent resources while overriding individual types without affecting the
/// parent.
#[derive(Clone, Default)]
#[doc(hidden)]
pub struct Resources(Option<Rc<FxHashMap<TypeId, Rc<dyn Any>>>>);

impl Resources {
    /// Returns `true` when no resources are registered (zero allocations).
    #[inline]
    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.0.as_ref().is_none_or(|m| m.is_empty())
    }

    /// Returns `true` when both handles point to the same underlying map (or are both empty).
    #[inline]
    #[doc(hidden)]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Inserts or replaces the resource of type `T`.
    #[inline]
    #[doc(hidden)]
    pub fn insert<T: 'static>(&mut self, value: T) {
        self.insert_erased(TypeId::of::<T>(), Rc::new(RefCell::new(value)));
    }

    #[inline(never)]
    fn insert_erased(&mut self, id: TypeId, slot: Rc<dyn Any>) {
        let map = self.0.get_or_insert_with(|| Rc::new(FxHashMap::default()));
        Rc::make_mut(map).insert(id, slot);
    }

    /// Inherits any resource types from `parent` that are not already present in `self`, sharing
    /// the same underlying `RefCell<T>` slots for inherited entries.
    #[inline(never)]
    #[doc(hidden)]
    pub fn inherit_from(&mut self, parent: &Self) {
        let Some(parent_map) = parent.0.as_ref() else { return };
        if parent_map.is_empty() {
            return;
        }
        let Some(own_rc) = self.0.as_mut() else {
            self.0 = Some(Rc::clone(parent_map));
            return;
        };
        if Rc::ptr_eq(own_rc, parent_map) {
            return;
        }
        let own = Rc::make_mut(own_rc);
        for (&id, slot) in parent_map.iter() {
            own.entry(id).or_insert_with(|| Rc::clone(slot));
        }
    }

    #[inline(never)]
    fn get_erased(&self, id: TypeId) -> Option<&dyn Any> {
        let map = self.0.as_ref()?;
        map.get(&id).map(Rc::as_ref)
    }

    /// Borrows the registered resource of type `T` immutably, or returns `None` if absent.
    #[inline]
    #[track_caller]
    #[doc(hidden)]
    pub fn try_get<T: 'static>(&self) -> Option<Ref<'_, T>> {
        let cell = self.get_erased(TypeId::of::<T>())?.downcast_ref::<RefCell<T>>()?;
        Some(cell.borrow())
    }

    /// Borrows the registered resource of type `T` mutably, or returns `None` if absent.
    #[inline]
    #[track_caller]
    #[doc(hidden)]
    pub fn try_get_mut<T: 'static>(&self) -> Option<RefMut<'_, T>> {
        let cell = self.get_erased(TypeId::of::<T>())?.downcast_ref::<RefCell<T>>()?;
        Some(cell.borrow_mut())
    }
}

impl fmt::Debug for Resources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let len = self.0.as_deref().map_or(0, FxHashMap::len);
        f.debug_struct("Resources").field("len", &len).finish()
    }
}

#[cold]
#[inline(never)]
#[track_caller]
#[doc(hidden)]
pub fn missing_resource(type_name: &'static str) -> ! {
    panic!(
        "rune: resource `{type_name}` is not registered; register it with `App::with_resource` or `Runtime::with_resource`"
    );
}

impl<S> Cx<S> {
    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`, or returns `None` if none was registered.
    ///
    /// Views receive read-only access (matching `&S`); mutate resources from handlers and `poll`
    /// via [`Tx::resource_mut`](crate::Tx::resource_mut). Resource reads are preserved across
    /// [`Self::retype`] and are not tracked for [`memo`](crate::memo) invalidation — include a
    /// key or version in your memo input when a memoized subtree should rebuild after a resource
    /// changes. For immutable, memo-tracked subtree values, use [`Self::provide`] and
    /// [`Self::provided`].
    ///
    /// # Panics
    ///
    /// Panics if `T` is currently mutably borrowed.
    #[inline]
    #[track_caller]
    pub fn try_resource<T: 'static>(&self) -> Option<Ref<'_, T>> {
        self.core.resources.try_get::<T>()
    }

    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`.
    ///
    /// See [`Self::try_resource`] for optional lookup, scoping, and `memo` semantics.
    ///
    /// # Panics
    ///
    /// Panics if no resource of type `T` is registered, or if `T` is currently mutably borrowed.
    #[inline]
    #[track_caller]
    pub fn resource<T: 'static>(&self) -> Ref<'_, T> {
        match self.try_resource::<T>() {
            Some(value) => value,
            None => missing_resource(std::any::type_name::<T>()),
        }
    }
}

#[cfg(test)]
#[path = "resources_tests.rs"]
mod tests;
