use super::{Modifier, NavStack, Platform, VectorAsset, WithModifier};
use kale_core::{BoxedComponent, Component, IntoSignal, SetupContext, Signal};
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
    title: Option<Rc<dyn Fn(&R) -> String>>,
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
            title: None,
            options: None,
            modifier: Modifier::default(),
            edge_to_edge: false,
            platform: PhantomData,
        }
    }

    /// Supplies static titles for the native navigation bar across all
    /// platforms (UIKit, Android, AppKit, GTK, WinUI) and `MockPlatform`.
    ///
    /// Calling `title` (even with an empty string) mounts the navigation bar
    /// and pushed-route Back button on Android, AppKit, GTK, and WinUI,
    /// reducing available content height by the bar's height. Omit both
    /// `title` and [`Self::route_options`] to keep stacks barless on those
    /// hosts (for example, when a screen draws its own header).
    ///
    /// For reactive titles or leading/trailing toolbar commands, use
    /// [`Self::route_options`]. When both are set, `route_options` takes
    /// precedence regardless of call order.
    pub fn title(mut self, title: impl Fn(&R) -> String + 'static) -> Self {
        self.title = Some(Rc::new(title));
        self
    }

    /// Configures native navigation bar chrome (reactive title and
    /// leading/trailing commands) for each route.
    ///
    /// When both [`Self::title`] and `route_options` are set, `route_options`
    /// takes precedence regardless of call order.
    pub fn route_options(mut self, options: impl Fn(&R) -> NavRouteOptions + 'static) -> Self {
        self.options = Some(Rc::new(options));
        self
    }

    pub fn title_signal(&self) -> Rc<dyn Fn(&R) -> String> {
        self.title
            .clone()
            .unwrap_or_else(|| Rc::new(|_| String::new()))
    }

    /// Returns `true` when the caller configured navigation bar chrome via
    /// [`Self::title`] or [`Self::route_options`].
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
    pub(crate) fn shows_navigation_bar(&self) -> bool {
        self.options.is_some() || self.title.is_some()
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
        } else if let Some(title) = &self.title {
            NavRouteOptions::new(title(route).into_signal())
        } else {
            NavRouteOptions::default()
        }
    }

    /// On Android and iOS, allows hosted pages to extend beneath system bars
    /// where the parent offers that space. Read [`super::CONTENT_INSETS`]
    /// inside a page for its remaining overlap with system UI.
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
            let routes_for_page = navigation.state.routes();
            let host = HostedView::new(scope, parent, P::native_view_registry_key(), |ctx| {
                super::shortcut::scope_shortcuts_active(ctx, move || {
                    routes_for_page.read().len() == depth + 1
                });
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

#[cfg(any(test, feature = "appkit", feature = "android", feature = "winui"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NavBarSpan {
    pub x: f32,
    pub width: f32,
}

#[cfg(any(test, feature = "appkit", feature = "android", feature = "winui"))]
pub(crate) struct NavBarLayoutInput<'a> {
    pub bar_width: f32,
    pub inset_x: f32,
    pub item_gap: f32,
    pub group_gap: f32,
    pub min_title_width: f32,
    pub back_width: Option<f32>,
    pub leading_widths: &'a [f32],
    pub trailing_widths: &'a [f32],
    pub overflow_width: f32,
    pub title_intrinsic_width: f32,
    pub center_title: bool,
    pub rtl: bool,
}

#[cfg(any(test, feature = "appkit", feature = "android", feature = "winui"))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NavBarLayoutResult {
    pub back: Option<NavBarSpan>,
    pub leading: Vec<Option<NavBarSpan>>,
    pub trailing: Vec<Option<NavBarSpan>>,
    pub overflow: Option<NavBarSpan>,
    pub title: NavBarSpan,
    pub overflow_back: bool,
    pub overflow_leading: Vec<usize>,
    pub overflow_trailing: Vec<usize>,
}

#[cfg(any(test, feature = "appkit", feature = "android", feature = "winui"))]
pub(crate) fn layout_nav_bar(input: NavBarLayoutInput<'_>) -> NavBarLayoutResult {
    let bar_width = input.bar_width.max(0.0);
    let inset_x = input.inset_x.max(0.0);
    let item_gap = input.item_gap.max(0.0);
    let group_gap = input.group_gap.max(0.0);
    let avail = (bar_width - 2.0 * inset_x).max(0.0);

    let group_width = |items: &[f32]| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().copied().sum::<f32>() + item_gap * (items.len() - 1) as f32
        }
    };

    let back_w = input.back_width.unwrap_or(0.0).max(0.0);
    let has_back = input.back_width.is_some();

    let leading_total = |count: usize| -> f32 {
        let items_w = group_width(&input.leading_widths[..count]);
        match (has_back, count > 0) {
            (true, true) => back_w + item_gap + items_w,
            (true, false) => back_w,
            (false, true) => items_w,
            (false, false) => 0.0,
        }
    };

    let trailing_total = |count: usize, with_overflow: bool| -> f32 {
        let items_w = group_width(&input.trailing_widths[..count]);
        let ov_w = if with_overflow {
            input.overflow_width.max(0.0)
        } else {
            0.0
        };
        match (count > 0, with_overflow) {
            (true, true) => items_w + item_gap + ov_w,
            (true, false) => items_w,
            (false, true) => ov_w,
            (false, false) => 0.0,
        }
    };

    let title_reserve = if input.title_intrinsic_width > 0.0 {
        input
            .title_intrinsic_width
            .min(input.min_title_width.max(0.0))
    } else {
        0.0
    };

    let needed_with = |lead_n: usize, trail_n: usize, with_overflow: bool| -> f32 {
        let lw = leading_total(lead_n);
        let tw = trailing_total(trail_n, with_overflow);
        let mut total = lw + tw;
        if title_reserve > 0.0 {
            total += title_reserve;
            if lw > 0.0 {
                total += group_gap;
            }
            if tw > 0.0 {
                total += group_gap;
            }
        } else if lw > 0.0 && tw > 0.0 {
            total += group_gap;
        }
        total
    };

    let all_fit = needed_with(
        input.leading_widths.len(),
        input.trailing_widths.len(),
        false,
    ) <= avail + 0.01;

    let (vis_lead, vis_trail, has_overflow) = if all_fit {
        (
            input.leading_widths.len(),
            input.trailing_widths.len(),
            false,
        )
    } else {
        let mut lead_n = 0usize;
        let mut trail_n = 0usize;
        // Allocate within the shared width budget while reserving the overflow trigger.
        while lead_n < input.leading_widths.len()
            && needed_with(lead_n + 1, trail_n, true) <= avail + 0.01
        {
            lead_n += 1;
        }
        while trail_n < input.trailing_widths.len()
            && needed_with(lead_n, trail_n + 1, true) <= avail + 0.01
        {
            trail_n += 1;
        }
        (lead_n, trail_n, true)
    };

    // If both Back and the overflow trigger are needed but cannot fit side-by-side
    // within `avail`, collapse Back into the single reachable overflow trigger so
    // overflow never shrinks to zero width while holding actions.
    let overflow_w = input.overflow_width.max(0.0);
    let overflow_back = has_overflow && has_back && (back_w + item_gap + overflow_w > avail + 0.01);

    let mirror = |span: NavBarSpan| -> NavBarSpan {
        if input.rtl {
            NavBarSpan {
                x: (bar_width - (span.x + span.width)).max(0.0),
                width: span.width,
            }
        } else {
            span
        }
    };

    let mut start_x = inset_x;
    let back = if has_back && !overflow_back {
        let w = back_w.min(avail);
        let span = mirror(NavBarSpan {
            x: start_x,
            width: w,
        });
        start_x += w;
        Some(span)
    } else {
        None
    };

    let vis_lead = if overflow_back { 0 } else { vis_lead };
    let vis_trail = if overflow_back { 0 } else { vis_trail };
    let mut leading = vec![None; input.leading_widths.len()];
    for (i, &w) in input.leading_widths.iter().take(vis_lead).enumerate() {
        if back.is_some() || i > 0 {
            start_x += item_gap;
        }
        leading[i] = Some(mirror(NavBarSpan {
            x: start_x,
            width: w,
        }));
        start_x += w;
    }

    let mut end_x = (bar_width - inset_x).max(start_x);
    let overflow = if has_overflow {
        let w = overflow_w.min((end_x - start_x).max(0.0));
        end_x -= w;
        Some(mirror(NavBarSpan { x: end_x, width: w }))
    } else {
        None
    };

    let mut trailing = vec![None; input.trailing_widths.len()];
    // Place visible trailing items right-to-left so index 0 is leftmost in LTR.
    for i in (0..vis_trail).rev() {
        if has_overflow || i + 1 < vis_trail {
            end_x = (end_x - item_gap).max(start_x);
        }
        let w = input.trailing_widths[i].min((end_x - start_x).max(0.0));
        end_x -= w;
        trailing[i] = Some(mirror(NavBarSpan { x: end_x, width: w }));
    }

    let title_left = if start_x > inset_x {
        (start_x + group_gap).min(end_x)
    } else {
        start_x
    };
    let title_right = if end_x < bar_width - inset_x {
        (end_x - group_gap).max(title_left)
    } else {
        end_x
    };
    let title_avail = (title_right - title_left).max(0.0);
    let title_w = input.title_intrinsic_width.max(0.0).min(title_avail);
    let title_x = if input.center_title {
        ((bar_width - title_w) * 0.5).clamp(title_left, (title_right - title_w).max(title_left))
    } else {
        title_left
    };
    let title = mirror(NavBarSpan {
        x: title_x,
        width: title_w,
    });

    let overflow_leading = (vis_lead..input.leading_widths.len()).collect();
    let overflow_trailing = (vis_trail..input.trailing_widths.len()).collect();

    NavBarLayoutResult {
        back,
        leading,
        trailing,
        overflow,
        title,
        overflow_back,
        overflow_leading,
        overflow_trailing,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        NavBarAction, NavBarLayoutInput, NavBarSpan, NavRouteOptions, NavStack, NavigationStack,
        layout_nav_bar,
    };
    use crate::mock::MockPlatform;
    use kale_core::{ReactiveScope, SetupContext, Signal};

    fn new_stack(scope: &ReactiveScope) -> NavStack<&'static str> {
        let ctx = SetupContext::new_root(scope);
        NavStack::new(&ctx, "Inbox")
    }

    #[test]
    fn default_navigation_stack_hides_bar_and_resolves_empty_title() {
        let scope = ReactiveScope::new();
        let nav = new_stack(&scope);
        let stack = NavigationStack::<MockPlatform, &'static str>::new(nav, |_| Box::new(()));

        assert!(!stack.shows_navigation_bar());
        assert_eq!((stack.title_signal())(&"Inbox"), "");
        let options = stack.resolved_options(&"Inbox");
        assert_eq!(options.title.read(), "");
        assert!(options.leading.is_empty());
        assert!(options.trailing.is_empty());
    }

    #[test]
    fn static_title_enables_bar_and_resolves_route_title() {
        let scope = ReactiveScope::new();
        let nav = new_stack(&scope);
        let stack = NavigationStack::<MockPlatform, &'static str>::new(nav, |_| Box::new(()))
            .title(|route| route.to_string());

        assert!(stack.shows_navigation_bar());
        assert_eq!((stack.title_signal())(&"Inbox"), "Inbox");
        assert_eq!(stack.resolved_options(&"Inbox").title.read(), "Inbox");
        assert_eq!(stack.resolved_options(&"Message").title.read(), "Message");
    }

    #[test]
    fn explicit_empty_title_enables_bar_separately_from_default() {
        let scope = ReactiveScope::new();
        let nav = new_stack(&scope);
        let stack = NavigationStack::<MockPlatform, &'static str>::new(nav, |_| Box::new(()))
            .title(|_| String::new());

        assert!(stack.shows_navigation_bar());
        assert_eq!((stack.title_signal())(&"Inbox"), "");
        assert_eq!(stack.resolved_options(&"Inbox").title.read(), "");
    }

    #[test]
    fn route_options_takes_precedence_over_title_in_both_orders() {
        let scope = ReactiveScope::new();

        let title_first =
            NavigationStack::<MockPlatform, &'static str>::new(new_stack(&scope), |_| Box::new(()))
                .title(|route| format!("Title: {route}"))
                .route_options(|route| {
                    NavRouteOptions::new(format!("Options: {route}"))
                        .trailing(NavBarAction::new("Save", || {}))
                });

        assert!(title_first.shows_navigation_bar());
        let opts = title_first.resolved_options(&"Inbox");
        assert_eq!(opts.title.read(), "Options: Inbox");
        assert_eq!(opts.trailing.len(), 1);

        let options_first =
            NavigationStack::<MockPlatform, &'static str>::new(new_stack(&scope), |_| Box::new(()))
                .route_options(|_| {
                    NavRouteOptions::new("").leading(NavBarAction::new("Menu", || {}))
                })
                .title(|route| format!("Title: {route}"));

        assert!(options_first.shows_navigation_bar());
        let opts = options_first.resolved_options(&"Inbox");
        assert_eq!(opts.title.read(), "");
        assert_eq!(opts.leading.len(), 1);
    }

    fn assert_no_overlap(spans: &[NavBarSpan]) {
        let mut sorted = spans.to_vec();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        for pair in sorted.windows(2) {
            assert!(
                pair[0].x + pair[0].width <= pair[1].x + 0.01,
                "overlapping spans: {:?} and {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn narrow_bar_uses_shared_width_budget_and_overflows_without_overlap() {
        // Two 180pt groups on a 320pt bar cannot both fit without overlapping.
        let result = layout_nav_bar(NavBarLayoutInput {
            bar_width: 320.0,
            inset_x: 12.0,
            item_gap: 6.0,
            group_gap: 8.0,
            min_title_width: 48.0,
            back_width: None,
            leading_widths: &[90.0, 84.0],
            trailing_widths: &[90.0, 84.0],
            overflow_width: 32.0,
            title_intrinsic_width: 80.0,
            center_title: true,
            rtl: false,
        });

        assert!(result.overflow.is_some());
        assert!(
            !result.overflow_leading.is_empty() || !result.overflow_trailing.is_empty(),
            "excess actions must move into overflow"
        );

        let mut spans = Vec::new();
        if let Some(s) = result.back {
            spans.push(s);
        }
        spans.extend(result.leading.iter().flatten().copied());
        spans.extend(result.trailing.iter().flatten().copied());
        if let Some(s) = result.overflow {
            spans.push(s);
        }
        if result.title.width > 0.0 {
            spans.push(result.title);
        }
        assert_no_overlap(&spans);
        for span in &spans {
            assert!(span.x >= 0.0 && span.x + span.width <= 320.01);
        }
    }

    #[test]
    fn label_growth_after_mount_moves_excess_to_overflow() {
        let short = layout_nav_bar(NavBarLayoutInput {
            bar_width: 320.0,
            inset_x: 12.0,
            item_gap: 6.0,
            group_gap: 8.0,
            min_title_width: 48.0,
            back_width: None,
            leading_widths: &[48.0],
            trailing_widths: &[48.0],
            overflow_width: 32.0,
            title_intrinsic_width: 60.0,
            center_title: true,
            rtl: false,
        });
        assert!(short.overflow.is_none());
        assert!(short.overflow_trailing.is_empty());

        let grown = layout_nav_bar(NavBarLayoutInput {
            bar_width: 320.0,
            inset_x: 12.0,
            item_gap: 6.0,
            group_gap: 8.0,
            min_title_width: 48.0,
            back_width: None,
            leading_widths: &[180.0],
            trailing_widths: &[140.0],
            overflow_width: 32.0,
            title_intrinsic_width: 60.0,
            center_title: true,
            rtl: false,
        });
        assert!(grown.overflow.is_some());
        assert_eq!(grown.overflow_trailing, vec![0]);
    }

    #[test]
    fn rtl_mirrors_leading_to_physical_right_and_trailing_to_physical_left() {
        let rtl = layout_nav_bar(NavBarLayoutInput {
            bar_width: 400.0,
            inset_x: 12.0,
            item_gap: 6.0,
            group_gap: 8.0,
            min_title_width: 48.0,
            back_width: Some(50.0),
            leading_widths: &[40.0],
            trailing_widths: &[44.0],
            overflow_width: 32.0,
            title_intrinsic_width: 80.0,
            center_title: true,
            rtl: true,
        });

        let back = rtl.back.expect("back button");
        let lead = rtl.leading[0].expect("leading button");
        let trail = rtl.trailing[0].expect("trailing button");
        // In RTL, Back is furthest right, then leading, then title, then trailing on the left.
        assert!(back.x > lead.x);
        assert!(lead.x > rtl.title.x);
        assert!(rtl.title.x > trail.x);
        assert_no_overlap(&[trail, rtl.title, lead, back]);
    }

    #[test]
    fn ultra_narrow_host_combines_back_into_overflow_so_overflow_stays_reachable() {
        // 56dp host, 4dp insets -> 48dp available; 48dp Back + 48dp overflow cannot both fit.
        let result = layout_nav_bar(NavBarLayoutInput {
            bar_width: 56.0,
            inset_x: 4.0,
            item_gap: 4.0,
            group_gap: 8.0,
            min_title_width: 48.0,
            back_width: Some(48.0),
            leading_widths: &[],
            trailing_widths: &[48.0],
            overflow_width: 48.0,
            title_intrinsic_width: 60.0,
            center_title: false,
            rtl: false,
        });

        assert!(result.back.is_none());
        assert!(result.overflow_back);
        assert_eq!(result.overflow_trailing, vec![0]);
        let ov = result.overflow.expect("overflow trigger must be visible");
        assert!((ov.width - 48.0).abs() < 0.01);
        assert!(ov.x >= 4.0 - 0.01 && ov.x + ov.width <= 52.01);
    }
}
