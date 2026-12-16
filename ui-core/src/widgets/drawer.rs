use super::{Modifier, Platform, WithModifier};
use reactive_core::{BoxedComponent, Component, SetupContext, StoredSignal};
use std::marker::PhantomData;

/// Default leading-edge drawer width in logical pixels.
pub const DEFAULT_DRAWER_WIDTH: f32 = 300.0;

/// A native leading-edge navigation drawer controlled by an app-owned boolean signal.
///
/// `NavigationDrawer` hosts a primary `content` subtree alongside a modal
/// leading-edge `drawer` pane (left in LTR, right in RTL). Both subtrees stay
/// mounted for the lifetime of the `NavigationDrawer` so edge-swipe gestures and
/// drawer scroll state work naturally.
///
/// While open, the drawer isolates background pointer and assistive-technology
/// interaction, intercepts dismissal (scrim tap, swipe, Escape, or Android
/// system Back ahead of nested [`NavigationStack`](super::NavigationStack) pops),
/// updates `open` to `false` once, and restores focus to the trigger.
pub struct NavigationDrawer<P> {
    pub(crate) open: StoredSignal<bool>,
    pub(crate) drawer: BoxedComponent,
    pub(crate) content: BoxedComponent,
    pub(crate) drawer_width: f32,
    modifier: Modifier,
    platform: PhantomData<P>,
}

impl<P> NavigationDrawer<P> {
    /// Creates a leading-edge navigation drawer driven by `open`.
    ///
    /// - `open`: app-owned boolean signal controlling whether the drawer is open.
    /// - `drawer`: leading-edge drawer content (e.g., mailbox folders or navigation rail).
    /// - `content`: primary screen content (e.g., a [`NavigationStack`](super::NavigationStack)).
    pub fn new<D: Component + 'static, B: Component + 'static>(
        open: StoredSignal<bool>,
        drawer: impl FnOnce(&mut SetupContext) -> D + 'static,
        content: impl FnOnce(&mut SetupContext) -> B + 'static,
    ) -> Self {
        Self {
            open,
            drawer: Box::new(move |ctx: &mut SetupContext| {
                let child = drawer(ctx);
                ctx.child(child);
            }),
            content: Box::new(move |ctx: &mut SetupContext| {
                let child = content(ctx);
                ctx.child(child);
            }),
            drawer_width: DEFAULT_DRAWER_WIDTH,
            modifier: Modifier::default(),
            platform: PhantomData,
        }
    }

    /// Sets the preferred width of the leading-edge drawer in logical pixels.
    ///
    /// Backends clamp this to leave a tappable scrim when the viewport is narrow.
    pub fn drawer_width(mut self, width: f32) -> Self {
        self.drawer_width = width.max(1.0);
        self
    }

    /// Returns the layout modifier attached to this drawer container.
    pub fn view_modifier(&self) -> Modifier {
        self.modifier.clone()
    }

    /// Returns the configured drawer width in logical pixels.
    pub fn configured_drawer_width(&self) -> f32 {
        self.drawer_width
    }
}

impl<P> WithModifier for NavigationDrawer<P> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

/// Native host implementation for [`NavigationDrawer`].
pub trait DrawerPlatform: Platform {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>)
    where
        Self: Sized;
}

impl<P: DrawerPlatform> Component for NavigationDrawer<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_drawer(ctx, *self);
    }
}

/// Mounts the primary `content` subtree first and the `drawer` subtree second,
/// wrapping each in a `page_content` Flex so the native drawer host receives
/// one stable root view per pane.
///
/// Mounting `content` before the drawer registers any nested `NavigationStack`
/// back handler first, allowing the drawer host to register its back handler
/// afterward so an open drawer always consumes Back before a nested stack pops.
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn mount_drawer_panes<P: Platform>(
    ctx: &SetupContext,
    content: BoxedComponent,
    drawer: BoxedComponent,
) -> (
    super::HostedView<P::NativeViewHandle>,
    super::HostedView<P::NativeViewHandle>,
) {
    use super::HostedView;
    use super::hosted_view::page_content;

    let content_host = HostedView::new(
        &ctx.scope(),
        ctx.component_id(),
        P::native_view_registry_key(),
        |ctx| {
            ctx.boxed_child(page_content::<P>(content));
        },
    );
    let drawer_host = HostedView::new(
        &ctx.scope(),
        ctx.component_id(),
        P::native_view_registry_key(),
        |ctx| {
            ctx.boxed_child(page_content::<P>(drawer));
        },
    );
    (content_host, drawer_host)
}
