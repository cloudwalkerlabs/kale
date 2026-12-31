use kale::prelude::*;

use crate::state::MailState;
use crate::views::{fill, list_pane, reader_pane};

const WIDE_BREAKPOINT: f32 = 760.0;
const LIST_PANE_WIDTH: usize = 330;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Messages,
    Reader,
}

/// Portable mail host built exclusively with `kale::prelude::*`.
///
/// Runs on all five targets (AppKit, UIKit, Android, GTK 4, WinUI 3):
/// - Wide viewports (`>= 760dp`) show the list and reader side-by-side.
/// - Compact viewports push the reader onto a `NavigationStack` while keeping
///   selection in `MailState` above the stack.
pub fn portable_screen(ctx: &mut SetupContext, state: MailState) {
    let bounds = ctx.use_context(&CONTENT_BOUNDS);
    let state_for_wide = state.clone();
    let state_for_compact = state;

    ctx.child(Show::new(
        move || {
            bounds
                .as_ref()
                .is_some_and(|b| b.read().width >= WIDE_BREAKPOINT)
        },
        move || Box::new(wide_portable(state_for_wide.clone())),
        move || {
            let state = state_for_compact.clone();
            Box::new(move |ctx: &mut SetupContext| compact_portable(ctx, state))
        },
    ));
}

fn wide_portable(state: MailState) -> Flex {
    let state_for_list = state.clone();
    let state_for_reader = state;
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(move |_| {
        list_pane(state_for_list, false, None).modifier(Modifier::new().width(LIST_PANE_WIDTH))
    })
    .with_child(|_| {
        Divider::new(DividerOrientation::Vertical).modifier(Modifier::new().width(1_usize))
    })
    .with_child(move |layout| reader_pane(state_for_reader).modifier(fill(&layout)))
}

fn compact_portable(ctx: &mut SetupContext, state: MailState) {
    let nav = compact_stack(ctx, &state);
    let state_for_routes = state.clone();
    let state_for_bar = state;
    ctx.child(
        NavigationStack::new(nav, move |route| match *route {
            Route::Messages => Box::new(list_pane(state_for_routes.clone(), true, None)),
            Route::Reader => Box::new(reader_pane(state_for_routes.clone())),
        })
        .route_options(move |route| match route {
            Route::Messages => {
                let state = state_for_bar.clone();
                NavRouteOptions::new(move || state.folder.read().label().to_string())
            }
            Route::Reader => {
                let state = state_for_bar.clone();
                NavRouteOptions::new(move || {
                    state
                        .selected_message()
                        .map(|m| m.subject.to_string())
                        .unwrap_or_else(|| "Message".to_string())
                })
            }
        }),
    );
}

fn compact_stack(ctx: &SetupContext, state: &MailState) -> NavStack<Route> {
    let nav = NavStack::new(ctx, Route::Messages);
    let stack = nav.clone();
    let reader_open = state.reader_open.clone();
    ctx.create_effect(move |_, was_open: Option<bool>| {
        let want_open = reader_open.read();
        let stack_open = stack.can_pop().read();
        if want_open && !stack_open {
            if was_open == Some(true) {
                // Native Back popped the reader. Keep the selected message.
                reader_open.update(false);
                return false;
            }
            stack.push(Route::Reader);
        } else if !want_open && stack_open {
            stack.pop();
        }
        want_open
    });
    nav
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::core::ReactiveScope;
    use std::task::{Context, Waker};

    #[test]
    fn native_back_keeps_selection_and_allows_reopening_the_same_message() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let state = MailState::new(&ctx);
        let nav = compact_stack(&ctx, &state);
        let tick = || scope.tick(&mut Context::from_waker(Waker::noop()));

        state.open(2);
        tick();
        assert!(nav.can_pop().read());
        nav.pop();
        tick();
        tick();
        assert!(!nav.can_pop().read());
        assert!(!state.reader_open.read());
        assert_eq!(state.selected_id.read(), Some(2));

        state.open(2);
        tick();
        assert!(nav.can_pop().read());
        state.close_reader();
        tick();
        assert!(!nav.can_pop().read());
    }
}
