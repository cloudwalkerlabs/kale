use super::{Alignment, ContentBounds, Modifier, Stack, SurfaceStyle, WithModifier};
use reactive_core::{
    BoxedComponent, Component, ReadStoredSignal, SetupContext, Signal, StoredSignal,
};

/// A native stack that gives its content a read-only signal for its allocated
/// content width and height in logical pixels, inside any padding.
///
/// The content factory runs once. Its signal starts at `None` and publishes
/// the latest allocation after native layout returns. Use the signal in
/// reactive properties or in a `Show` or `Switch` condition.
///
/// For a breakpoint on an axis, give the box a size on that axis through its
/// parent or a modifier. A box sized by its children can cross the breakpoint
/// again when a different branch changes its natural size.
pub struct BoxWithBounds<S> {
    stack: S,
    content: BoundsContent,
}

type BoundsContent = Box<dyn FnOnce(ReadStoredSignal<Option<ContentBounds>>) -> BoxedComponent>;

impl<S: StackWithBounds> BoxWithBounds<S> {
    pub fn new<C: Component + 'static>(
        content: impl FnOnce(ReadStoredSignal<Option<ContentBounds>>) -> C + 'static,
    ) -> Self {
        Self {
            stack: S::new(),
            content: Box::new(move |bounds| Box::new(content(bounds))),
        }
    }

    pub fn alignment(mut self, alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self.stack = self.stack.alignment(alignment);
        self
    }

    pub fn surface_style(mut self, style: impl Signal<Value = SurfaceStyle> + 'static) -> Self {
        self.stack = self.stack.surface_style(style);
        self
    }
}

impl<S: StackWithBounds> WithModifier for BoxWithBounds<S> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.stack = self.stack.modifier(modifier);
        self
    }
}

impl<S: StackWithBounds> Component for BoxWithBounds<S> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { stack, content } = *self;
        let bounds = ctx.create_signal(None);
        let child = content(bounds.clone().read_only());
        let stack = stack
            .with_bounds_signal(bounds)
            .child(move |ctx: &mut SetupContext| child.setup(ctx));
        Box::new(stack).setup(ctx);
    }
}

/// Backend support for hosting a [`BoxWithBounds`] in a native Stack.
pub trait StackWithBounds: Stack + WithModifier {
    /// Connects a signal to the stack's allocated content size in logical pixels.
    /// Publish after native layout, with at most one pending update per stack.
    fn with_bounds_signal(self, signal: StoredSignal<Option<ContentBounds>>) -> Self;
}

#[cfg(any(
    test,
    feature = "test-utils",
    all(feature = "appkit", target_os = "macos"),
    all(feature = "uikit", target_os = "ios"),
    all(feature = "android", target_os = "android"),
    all(feature = "gtk", any(target_os = "linux", target_os = "macos")),
    all(feature = "winui", target_os = "windows")
))]
pub(crate) mod publication {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    struct State {
        signal: StoredSignal<Option<ContentBounds>>,
        pending: Cell<Option<ContentBounds>>,
        active: Cell<bool>,
        published: Cell<Option<ContentBounds>>,
    }

    /// A one-slot buffer between native placement and the reactive scheduler.
    #[derive(Clone)]
    pub(crate) struct PendingBounds(Rc<State>);

    impl PendingBounds {
        pub(crate) fn new(ctx: &SetupContext, signal: StoredSignal<Option<ContentBounds>>) -> Self {
            let state = Rc::new(State {
                signal,
                pending: Cell::new(None),
                active: Cell::new(true),
                published: Cell::new(None),
            });
            ctx.on_cleanup({
                let state = state.clone();
                move || {
                    state.active.set(false);
                    state.pending.set(None);
                }
            });
            Self(state)
        }

        /// Returns whether the backend needs to schedule a publication.
        pub(crate) fn record(&self, width: f32, height: f32) -> bool {
            let state = &self.0;
            if !state.active.get() {
                return false;
            }

            let bounds = Some(ContentBounds::sanitized(width, height));
            if state.pending.get().is_none() && state.published.get() == bounds {
                return false;
            }
            state.pending.replace(bounds).is_none()
        }

        pub(crate) fn publish(&self) {
            if let Some(bounds) = self.0.pending.take() {
                self.0.published.set(Some(bounds));
                self.0.signal.update_if_changes(Some(bounds));
            }
        }

        #[cfg(any(
            all(feature = "android", target_os = "android"),
            all(feature = "winui", target_os = "windows")
        ))]
        pub(crate) fn clear(&self) {
            self.0.pending.set(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::publication::PendingBounds;
    use super::*;
    use reactive_core::ReactiveScope;

    #[test]
    fn allocations_coalesce_and_disposal_cancels_pending_publication() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let signal = ctx.create_signal(None);
        let bounds = PendingBounds::new(&ctx, signal.clone());

        assert!(bounds.record(210.0, 50.0));
        assert!(!bounds.record(380.0, 100.0));
        assert_eq!(signal.read(), None);

        bounds.publish();
        let published = Some(ContentBounds::new(380.0, 100.0));
        assert_eq!(signal.read(), published);
        assert!(!bounds.record(380.0, 100.0));

        assert!(bounds.record(280.0, 100.0));
        scope.dispose_component(ctx.component_id());
        bounds.publish();
        assert_eq!(signal.read(), published);
        assert!(!bounds.record(420.0, 100.0));
    }
}
