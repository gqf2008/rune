//! Process-wide single-key thread-local storage facade for Android and OpenHarmony.
//!
//! Android and OpenHarmony targets compile `std::thread_local!` with emulated TLS, allocating
//! one `pthread_key_t` per static against a hard process-wide limit of 128 keys. On both,
//! [`thread_local!`] multiplexes every migrated static onto a single `pthread_key_t` owned by
//! [`bank`]. On every other target, it expands straight to `::std::thread_local!` with zero
//! overhead and re-exports `std::thread::{AccessError, LocalKey}` unchanged.

#[cfg(any(target_os = "android", target_env = "ohos", all(test, unix)))]
pub(crate) mod bank;

#[cfg(not(any(target_os = "android", target_env = "ohos")))]
pub use std::thread::{AccessError, LocalKey};

#[cfg(any(target_os = "android", target_env = "ohos"))]
pub use bank::{AccessError, LocalKey};

#[cfg(not(any(target_os = "android", target_env = "ohos")))]
#[doc(hidden)]
#[macro_export]
macro_rules! __rune_thread_local {
    ($($tt:tt)*) => {
        ::std::thread_local! { $($tt)* }
    };
}

#[cfg(any(target_os = "android", target_env = "ohos"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __rune_thread_local {
    () => {};

    (
        $(#[$attr:meta])*
        $vis:vis static $name:ident: $t:ty = const $init:block;
        $($rest:tt)*
    ) => {
        $(#[$attr])*
        $vis static $name: $crate::tls::LocalKey<$t> = {
            fn __init() -> $t $init
            $crate::tls::LocalKey::__new(__init)
        };
        $crate::__rune_thread_local! { $($rest)* }
    };

    (
        $(#[$attr:meta])*
        $vis:vis static $name:ident: $t:ty = const $init:block
    ) => {
        $(#[$attr])*
        $vis static $name: $crate::tls::LocalKey<$t> = {
            fn __init() -> $t $init
            $crate::tls::LocalKey::__new(__init)
        };
    };

    (
        $(#[$attr:meta])*
        $vis:vis static $name:ident: $t:ty = $init:expr;
        $($rest:tt)*
    ) => {
        $(#[$attr])*
        $vis static $name: $crate::tls::LocalKey<$t> = {
            #[allow(unused_braces)]
            fn __init() -> $t {
                $init
            }
            $crate::tls::LocalKey::__new(__init)
        };
        $crate::__rune_thread_local! { $($rest)* }
    };

    (
        $(#[$attr:meta])*
        $vis:vis static $name:ident: $t:ty = $init:expr
    ) => {
        $(#[$attr])*
        $vis static $name: $crate::tls::LocalKey<$t> = {
            #[allow(unused_braces)]
            fn __init() -> $t {
                $init
            }
            $crate::tls::LocalKey::__new(__init)
        };
    };
}

#[doc(hidden)]
pub use crate::__rune_thread_local as thread_local;

#[cfg(all(test, unix))]
mod tests;
