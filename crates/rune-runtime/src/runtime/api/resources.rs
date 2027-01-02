//! App-scoped resource registration on [`Runtime<S>`] and [`RuntimeCore`].

use rune_el::runtime::cx::resources::Resources;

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
    /// [`Tx::resource`], [`Tx::try_resource`], [`Tx::resource_mut`], and
    /// [`Tx::try_resource_mut`], replacing any previously registered value of the same type.
    ///
    /// Builder variant of [`Self::insert_resource`], matching `App::resource` for headless setup
    /// and tests.
    #[inline]
    pub fn resource<T: 'static>(mut self, value: T) -> Self {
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
}
