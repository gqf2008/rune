//! App-scoped resource registration and lookups on [`Runtime<S>`] and [`RuntimeCore`].

use std::cell::{Ref, RefMut};

use rune_el::runtime::cx::resources::{Resources, missing_resource};

use super::*;

impl RuntimeCore {
    /// Replaces this runtime's shared app-scoped resource store.
    #[inline]
    #[doc(hidden)]
    pub fn set_resources(&mut self, resources: Resources) {
        self.host.resources = resources;
    }

    /// Returns this runtime's shared app-scoped resource store.
    #[inline]
    #[doc(hidden)]
    pub fn resources(&self) -> &Resources {
        &self.host.resources
    }

    /// Inserts or replaces an app-scoped resource of type `T` on this runtime.
    #[inline]
    #[doc(hidden)]
    pub fn insert_resource<T: 'static>(&mut self, value: T) {
        self.host.resources.insert(value);
    }
}

impl<S: 'static> Runtime<S> {
    /// Registers an app-scoped resource of type `T` for [`Cx::resource`], [`Cx::try_resource`],
    /// [`Tx::resource`], [`Tx::try_resource`], [`Tx::resource_mut`], [`Tx::try_resource_mut`], and
    /// `Runtime`'s own [`Self::resource`], [`Self::try_resource`], [`Self::resource_mut`], and
    /// [`Self::try_resource_mut`], replacing any previously registered value of the same type.
    ///
    /// Builder variant of [`Self::insert_resource`], matching `App::with_resource` for headless
    /// setup and tests.
    #[inline]
    pub fn with_resource<T: 'static>(mut self, value: T) -> Self {
        self.insert_resource(value);
        self
    }

    /// Inserts or replaces an app-scoped resource of type `T` on this runtime.
    ///
    /// Resources live on the UI thread (only `T: 'static` is required; `!Send` and `!Sync` values
    /// are supported) and are non-reactive for [`memo`](crate::memo).
    #[inline]
    pub fn insert_resource<T: 'static>(&mut self, value: T) {
        self.core_mut().insert_resource(value);
    }

    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource`,
    /// [`Self::with_resource`], or [`Self::insert_resource`], or returns `None` if none was
    /// registered.
    ///
    /// Distinct resource types are stored in separate `RefCell`s, so callers such as custom
    /// compositors can borrow multiple distinct resources at the same time (including mutably via
    /// [`Self::resource_mut`]).
    ///
    /// # Panics
    ///
    /// Panics if `T` is currently mutably borrowed.
    #[inline]
    #[track_caller]
    pub fn try_resource<T: 'static>(&self) -> Option<Ref<'_, T>> {
        self.core().resources().try_get::<T>()
    }

    /// Borrows the app-scoped resource of type `T` registered via `App::with_resource`,
    /// [`Self::with_resource`], or [`Self::insert_resource`].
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

    /// Mutably borrows the app-scoped resource of type `T` registered via `App::with_resource`,
    /// [`Self::with_resource`], or [`Self::insert_resource`], or returns `None` if none was
    /// registered.
    ///
    /// Takes `&self` so callers such as custom compositors (`Frame::rt` / `CpuFrame::rt`) can
    /// simultaneously borrow distinct resource types (for example
    /// `rt.try_resource_mut::<Engine>()` alongside `rt.try_resource_mut::<Renderer>()`). Resource
    /// mutations are non-reactive for [`memo`](crate::memo); update state or a memo key when a
    /// memoized subtree should rebuild.
    ///
    /// # Panics
    ///
    /// Panics if `T` is already borrowed (immutably or mutably).
    #[inline]
    #[track_caller]
    pub fn try_resource_mut<T: 'static>(&self) -> Option<RefMut<'_, T>> {
        self.core().resources().try_get_mut::<T>()
    }

    /// Mutably borrows the app-scoped resource of type `T` registered via `App::with_resource`,
    /// [`Self::with_resource`], or [`Self::insert_resource`].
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
