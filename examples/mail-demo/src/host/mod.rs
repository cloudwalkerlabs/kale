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

pub fn host_label() -> &'static str {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        return "AppKit Split";
    }
    #[cfg(all(target_os = "android", not(feature = "portable")))]
    if !crate::use_portable_host() {
        return "Android Native";
    }
    "Portable"
}

pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        appkit::root_screen(ctx, state);
        return;
    }
    #[cfg(all(target_os = "android", not(feature = "portable")))]
    if !crate::use_portable_host() {
        android::root_screen(ctx, state);
        return;
    }
    portable::portable_screen(ctx, state);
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
