//! Host and control adaptation boundary.
//!
//! Target-specific adaptations live behind this module so `state.rs`,
//! `views.rs`, and `portable.rs` remain completely portable.

use kale::prelude::*;

use crate::portable;
use crate::state::MailState;

#[cfg(all(target_os = "android", not(feature = "portable")))]
pub mod android;
#[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
pub mod appkit;

pub static HOST_LABEL: kale::core::ContextKey<&'static str> = kale::core::ContextKey::new();

pub type Screen = fn(&mut SetupContext, MailState);

/// Choose the host once per window so Android launch extras stay activity-local.
pub fn select(_ctx: &SetupContext) -> (&'static str, Screen) {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        return ("AppKit Split", appkit::root_screen);
    }
    #[cfg(all(target_os = "android", not(feature = "portable")))]
    if !crate::use_portable_host() && !android::intent_requests_portable(_ctx) {
        return ("Android Native", android::root_screen);
    }
    ("Portable", portable::portable_screen)
}

pub fn customize_archive_button(button: Button, state: &MailState) -> Button {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        return appkit::customize_archive_button(button, state);
    }
    let _ = state;
    button
}

pub fn reader_toolbar_extra(state: &MailState) -> Option<BoxedComponent> {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        return appkit::reader_toolbar_extra(state);
    }
    let _ = state;
    None
}
