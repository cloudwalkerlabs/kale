use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use kale::core::ContextKey;
use kale::prelude::*;

pub mod host;
pub mod portable;
pub mod state;
pub mod views;

use state::MailState;

static PORTABLE_OVERRIDE: AtomicBool = AtomicBool::new(false);
static MAIL_STATE: ContextKey<MailState> = ContextKey::new();

/// Forces the portable screen at runtime so reviewers can compare the
/// portable version against platform-adapted hosts without recompiling.
pub fn force_portable_mode() {
    PORTABLE_OVERRIDE.store(true, Ordering::Relaxed);
}

pub fn use_portable_host() -> bool {
    cfg!(feature = "portable")
        || PORTABLE_OVERRIDE.load(Ordering::Relaxed)
        || std::env::var_os("KALE_MAIL_PORTABLE").is_some()
}

fn setup_state(ctx: &mut SetupContext) {
    ctx.provide_context(&MAIL_STATE, MailState::new(ctx));
}

fn setup_view(ctx: &mut SetupContext) {
    let state = ctx
        .use_context(&MAIL_STATE)
        .expect("mail state initialized")
        .read();
    let (label, screen) = host::select(ctx);
    ctx.set_static_context(&host::HOST_LABEL, label);
    let title = format!("Kale Mail — {label}");
    ctx.child(Window::new(
        title,
        ThemeProvider::new(Theme::default().into_signal(), move |ctx| {
            screen(ctx, state);
        }),
        960.0,
        620.0,
    ));
}

kale::app!(state = setup_state, view = setup_view);

/// Helper used by platform adapters and tests to read the visible messages
/// without duplicating filtering logic.
pub fn visible_messages_for(state: &MailState) -> Rc<[state::Message]> {
    state.visible_messages()
}
