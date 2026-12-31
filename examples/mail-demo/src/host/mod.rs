//! Host and control adaptation boundary.
//!
//! In the portable baseline every target uses the shared `portable` host and
//! returns the shared `Archive` button unchanged. Platform adaptations replace
//! only this boundary without touching `state.rs` or `views.rs`.

use kale::prelude::*;

use crate::portable;
use crate::state::MailState;

pub fn host_label() -> &'static str {
    "Portable"
}

pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    portable::portable_screen(ctx, state);
}

pub fn customize_archive_button(button: Button, _state: &MailState) -> Button {
    button
}

pub fn reader_toolbar_extra(_state: &MailState) -> Option<BoxedComponent> {
    None
}
