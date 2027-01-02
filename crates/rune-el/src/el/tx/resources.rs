//! App-scoped resource lookups on [`Tx`]. Stored in [`TxCold`](super::TxCold) so
//! `size_of::<Tx>()` stays unchanged and apps without resources allocate nothing.

use std::cell::{Ref, RefMut};

use super::Tx;
use crate::runtime::cx::resources::missing_resource;

impl Tx {
    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`, or returns `None` if none was registered.
    ///
    /// Distinct resource types are stored in separate `RefCell`s, so a handler can borrow
    /// multiple distinct resources at the same time (including mutably via
    /// [`Self::resource_mut`]). Returns `None` on a standalone `Tx::default()`.
    ///
    /// # Panics
    ///
    /// Panics if `T` is currently mutably borrowed.
    #[inline]
    #[track_caller]
    pub fn try_resource<T: 'static>(&self) -> Option<Ref<'_, T>> {
        self.cold()?.resources.try_get::<T>()
    }

    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`.
    ///
    /// See [`Self::try_resource`] for optional lookup.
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

    /// Mutably borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`, or returns `None` if none was registered.
    ///
    /// Takes `&self` so a handler can simultaneously borrow distinct resource types (for example
    /// `tx.resource_mut::<Engine>()` alongside `tx.resource::<Config>()`). Resource mutations are
    /// non-reactive for [`memo`](crate::memo); update state or a memo key when a memoized subtree
    /// should rebuild. Returns `None` on a standalone `Tx::default()`.
    ///
    /// # Panics
    ///
    /// Panics if `T` is already borrowed (immutably or mutably).
    #[inline]
    #[track_caller]
    pub fn try_resource_mut<T: 'static>(&self) -> Option<RefMut<'_, T>> {
        self.cold()?.resources.try_get_mut::<T>()
    }

    /// Mutably borrows the app-scoped resource of type `T` registered via `App::with_resource` or
    /// `Runtime::with_resource`.
    ///
    /// See [`Self::try_resource_mut`] for optional lookup and borrowing semantics.
    ///
    /// # Panics
    ///
    /// Panics if no resource of type `T` is registered, or if `T` is already borrowed.
    #[inline]
    #[track_caller]
    pub fn resource_mut<T: 'static>(&self) -> RefMut<'_, T> {
        match self.try_resource_mut::<T>() {
            Some(value) => value,
            None => missing_resource(std::any::type_name::<T>()),
        }
    }
}
