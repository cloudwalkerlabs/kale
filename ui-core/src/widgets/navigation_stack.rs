use super::{Modifier, NavStack, Platform, VectorAsset, WithModifier};
use reactive_core::{BoxedComponent, Component, IntoSignal, SetupContext, Signal};
use std::marker::PhantomData;
use std::rc::Rc;

pub type RouteContent<R> = dyn Fn(Rc<R>) -> BoxedComponent;

/// One screen-level command displayed in a [`NavigationStack`]'s native bar.
#[derive(Clone)]
pub struct NavBarAction {
    pub title: Rc<dyn Signal<Value = String>>,
    pub icon: Option<Rc<dyn Signal<Value = VectorAsset>>>,
    pub accessibility_label: Option<Rc<dyn Signal<Value = String>>>,
    pub enabled: Rc<dyn Signal<Value = bool>>,
    pub on_press: Rc<dyn Fn()>,
}

impl NavBarAction {
    pub fn new(
        title: impl Signal<Value = String> + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        Self {
            title: Rc::new(title),
            icon: None,
            accessibility_label: None,
            enabled: Rc::new(true),
            on_press: Rc::new(on_press),
        }
    }

    /// Displays a bundled vector icon in the native bar instead of (or
    /// alongside) the action's text title.
    pub fn icon(mut self, icon: impl Signal<Value = VectorAsset> + 'static) -> Self {
        self.icon = Some(Rc::new(icon));
        self
    }

    /// Sets an explicit accessible label for assistive technology. When omitted
    /// or empty, backends fall back to `title`.
    pub fn accessibility_label(mut self, label: impl Signal<Value = String> + 'static) -> Self {
        self.accessibility_label = Some(Rc::new(label));
        self
    }

    /// Controls whether the native bar action is enabled.
    pub fn enabled(mut self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.enabled = Rc::new(enabled);
        self
    }

    /// Invokes `on_press` only if `enabled` currently reads `true`, guarding
    /// against native clicks arriving before the next reactive tick.
    pub fn invoke(&self) {
        if self.enabled.read() {
            (self.on_press)();
        }
    }

    /// Resolves the accessible label, falling back to `title` when no explicit
    /// non-empty accessibility label was provided.
    pub fn resolved_accessibility_label(&self) -> String {
        self.accessibility_label
            .as_ref()
            .map(|label| label.read())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| self.title.read())
    }
}

/// Screen-level chrome options for a route in [`NavigationStack`].
#[derive(Clone)]
pub struct NavRouteOptions {
    pub title: Rc<dyn Signal<Value = String>>,
    pub leading: Vec<NavBarAction>,
    pub trailing: Vec<NavBarAction>,
}

impl Default for NavRouteOptions {
    fn default() -> Self {
        Self {
            title: Rc::new(String::new().into_signal()),
            leading: Vec::new(),
            trailing: Vec::new(),
        }
    }
}

impl NavRouteOptions {
    pub fn new(title: impl Signal<Value = String> + 'static) -> Self {
        Self {
            title: Rc::new(title),
            leading: Vec::new(),
            trailing: Vec::new(),
        }
    }

    /// Appends a command to the leading edge of the native navigation bar.
    pub fn leading(mut self, action: NavBarAction) -> Self {
        self.leading.push(action);
        self
    }

    /// Appends a command to the trailing edge of the native navigation bar.
    pub fn trailing(mut self, action: NavBarAction) -> Self {
        self.trailing.push(action);
        self
    }
}

/// A native screen container driven by an app-owned route stack.
pub struct NavigationStack<P, R: 'static> {
    pub state: NavStack<R>,
    pub content: Box<RouteContent<R>>,
    title: Rc<dyn Fn(&R) -> String>,
    options: Option<Rc<dyn Fn(&R) -> NavRouteOptions>>,
    modifier: Modifier,
    pub(crate) edge_to_edge: bool,
    platform: PhantomData<P>,
}

impl<P, R: 'static> NavigationStack<P, R> {
    pub fn new(state: NavStack<R>, screen: impl Fn(Rc<R>) -> BoxedComponent + 'static) -> Self {
        Self {
            state,
            content: Box::new(screen),
            title: Rc::new(|_| String::new()),
            options: None,
            modifier: Modifier::default(),
            edge_to_edge: false,
            platform: PhantomData,
        }
    }

    /// Supplies static route titles to platforms that display a native
    /// navigation bar. For reactive titles or leading/trailing bar actions, use
    /// [`Self::route_options`].
    pub fn title(mut self, title: impl Fn(&R) -> String + 'static) -> Self {
        self.title = Rc::new(title);
        self
    }

    /// Configures native navigation bar chrome (reactive title and
    /// leading/trailing commands) for each route.
    pub fn route_options(mut self, options: impl Fn(&R) -> NavRouteOptions + 'static) -> Self {
        self.options = Some(Rc::new(options));
        self
    }

    pub fn title_signal(&self) -> Rc<dyn Fn(&R) -> String> {
        self.title.clone()
    }

    /// Returns `true` when [`Self::route_options`] was configured on this stack.
    #[cfg_attr(
        not(any(
            test,
            feature = "android",
            feature = "appkit",
            feature = "gtk",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn has_route_options(&self) -> bool {
        self.options.is_some()
    }

    #[cfg_attr(
        not(any(
            test,
            feature = "android",
            feature = "appkit",
            feature = "gtk",
            feature = "uikit",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn resolved_options(&self, route: &R) -> NavRouteOptions {
        if let Some(options) = &self.options {
            options(route)
        } else {
            NavRouteOptions::new((self.title)(route).into_signal())
        }
    }

    /// Allows the hosted pages to extend beneath system bars where the parent
    /// offers that space. Read [`super::CONTENT_INSETS`] inside a page for
    /// its remaining overlap with system UI.
    pub fn edge_to_edge(mut self, enabled: bool) -> Self {
        self.edge_to_edge = enabled;
        self
    }

    pub fn view_modifier(&self) -> Modifier {
        self.modifier.clone()
    }
}

impl<P, R: 'static> WithModifier for NavigationStack<P, R> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

/// Native host implementation for [`NavigationStack`].
pub trait NavigationPlatform: Platform {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, view: NavigationStack<Self, R>)
    where
        Self: Sized;
}

impl<P: NavigationPlatform, R: 'static> Component for NavigationStack<P, R> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_navigation(ctx, *self);
    }
}

#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn bind_routes<P, R, Page>(
    ctx: &SetupContext,
    navigation: NavigationStack<P, R>,
    mut host_page: impl FnMut(&mut SetupContext, BoxedComponent) + 'static,
    mut insert: impl FnMut(&mut SetupContext, &R, usize, NavRouteOptions, P::NativeViewHandle) -> Page
    + 'static,
    mut display: impl FnMut(&[(Rc<R>, Page)], &[(Rc<R>, Page)]) + 'static,
) where
    P: Platform,
    R: 'static,
    Page: 'static,
{
    use super::HostedView;
    use super::hosted_view::page_content;

    let parent = ctx.component_id();
    let mut mounted = Vec::<HostedView<P::NativeViewHandle>>::new();
    let mut pages = Vec::<(Rc<R>, Page)>::new();
    let routes = navigation.state.routes();
    ctx.create_effect(move |scope, _| {
        let routes = routes.read();
        let retained = pages
            .iter()
            .zip(routes.iter())
            .take_while(|((current, _), new)| Rc::ptr_eq(current, new))
            .count();
        if retained == routes.len() && retained == pages.len() {
            return;
        }
        let removed = pages.split_off(retained);
        let disposed = mounted.split_off(retained);
        for route in &routes[retained..] {
            let depth = pages.len();
            let options = navigation.resolved_options(route);
            let host = HostedView::new(scope, parent, P::native_view_registry_key(), |ctx| {
                host_page(ctx, page_content::<P>((navigation.content)(route.clone())));
            });
            let view = host
                .view()
                .expect("navigation screen Flex must register a root view");
            let (_, page) = scope.setup_child(host.component_id(), |route_ctx| {
                insert(route_ctx, route, depth, options, view)
            });
            pages.push((route.clone(), page));
            mounted.push(host);
        }
        display(&pages, &removed);
        drop(disposed);
    });
}
