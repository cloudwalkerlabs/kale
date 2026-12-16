use super::panel::{PanelLayout, create_panel};
use crate::widgets::{
    COLOR_SCHEME, Color, ColorScheme, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavBarAction,
    NavBarLayoutInput, NavBarLayoutResult, NavigationPlatform, NavigationStack, bind_routes,
    layout_nav_bar,
};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Button, Grid, Image as XamlImage, MenuFlyout, MenuFlyoutItem, MenuFlyoutItemBase,
    Panel, RowDefinition, TextBlock, ToolTipService,
};
use naui_winui3::Microsoft::UI::Xaml::Media::Stretch;
use naui_winui3::Microsoft::UI::Xaml::{
    FrameworkElement, GridLength, GridUnitType, HorizontalAlignment, RoutedEventHandler,
    TextTrimming, Thickness, VerticalAlignment, Visibility,
};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Foundation::{PropertyValue, Rect, Size as WinSize};
use windows_core::Interface;

const BAR_HEIGHT: f32 = 44.0;
const BAR_INSET_X: f32 = 8.0;
const BAR_ITEM_GAP: f32 = 4.0;
const BAR_GROUP_GAP: f32 = 8.0;
const MIN_TITLE_WIDTH: f32 = 48.0;

thread_local! {
    static NEXT_OVERFLOW_ACTION_ID: Cell<usize> = const { Cell::new(1) };
    static OVERFLOW_ACTIONS: RefCell<HashMap<usize, NavBarAction>> = RefCell::new(HashMap::new());
    static VISIBILITY_SYNC_CALLBACKS: RefCell<Vec<Option<Box<dyn Fn()>>>> =
        const { RefCell::new(Vec::new()) };
}

fn insert_sync_callback(cb: impl Fn() + 'static) -> usize {
    VISIBILITY_SYNC_CALLBACKS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some((idx, slot)) = slots.iter_mut().enumerate().find(|(_, s)| s.is_none()) {
            *slot = Some(Box::new(cb));
            idx
        } else {
            slots.push(Some(Box::new(cb)));
            slots.len() - 1
        }
    })
}

fn call_sync_callback(id: usize) {
    VISIBILITY_SYNC_CALLBACKS.with(|slots| {
        if let Some(Some(cb)) = slots.borrow().get(id) {
            cb();
        }
    });
}

fn remove_sync_callback(id: usize) {
    VISIBILITY_SYNC_CALLBACKS.with(|slots| {
        if let Some(slot) = slots.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

/// Pure cached intrinsic metrics and committed visibility state for
/// [`NavBarPanel`]. Separating this from WinUI handles lets `ArrangeOverride`
/// allocate strictly from cached metrics (never calling native `Measure` inside
/// arrange) and keeps native `Visibility` stable across repeated measure passes.
#[derive(Clone, Debug)]
struct NavBarCache {
    has_back: bool,
    back_sz: WinSize,
    back_dirty: bool,
    leading_sz: Vec<WinSize>,
    leading_dirty: Vec<bool>,
    trailing_sz: Vec<WinSize>,
    trailing_dirty: Vec<bool>,
    overflow_sz: WinSize,
    overflow_dirty: bool,
    title_sz: WinSize,
    title_dirty: bool,

    // Last committed native visibility (None until first commit).
    vis_back: Option<bool>,
    vis_leading: Vec<Option<bool>>,
    vis_trailing: Vec<Option<bool>>,
    vis_overflow: Option<bool>,
    vis_title: Option<bool>,

    // Tracks `(measure_available_width, arranged_final_width)` when `arrange`
    // received a different width than `measure`, so follow-up `measure` passes
    // under the same constraint converge on the arranged width instead of
    // oscillating visibility.
    last_measure_avail_w: Option<f32>,
    reconcile_override: Option<(f32, f32)>,
}

impl NavBarCache {
    fn new(has_back: bool, leading_len: usize, trailing_len: usize) -> Self {
        let default_btn = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        Self {
            has_back,
            back_sz: default_btn,
            back_dirty: has_back,
            leading_sz: vec![default_btn; leading_len],
            leading_dirty: vec![true; leading_len],
            trailing_sz: vec![default_btn; trailing_len],
            trailing_dirty: vec![true; trailing_len],
            overflow_sz: default_btn,
            overflow_dirty: true,
            title_sz: WinSize::default(),
            title_dirty: true,
            vis_back: None,
            vis_leading: vec![None; leading_len],
            vis_trailing: vec![None; trailing_len],
            vis_overflow: None,
            vis_title: None,
            last_measure_avail_w: None,
            reconcile_override: None,
        }
    }

    fn same_constraint(a: f32, b: f32) -> bool {
        (!a.is_finite() && !b.is_finite())
            || (a.is_finite() && b.is_finite() && (a - b).abs() <= 0.5)
    }

    /// Returns `(desired_width, plan_width)` for `MeasureOverride`.
    ///
    /// - `desired_width` is ALWAYS derived from the current measure constraint
    ///   and cached intrinsic metrics so a temporary narrow `ArrangeOverride`
    ///   never pins the toolbar's parent-facing `DesiredSize` narrow.
    /// - `plan_width` uses the remembered arranged width while the measure
    ///   constraint is unchanged so child visibility and child measurements
    ///   converge without oscillating across repeated mismatched passes.
    fn resolve_measure_widths(&mut self, available_width: f32) -> (f32, f32) {
        self.last_measure_avail_w = Some(available_width);
        let desired_w = if available_width.is_finite() {
            available_width.max(0.0)
        } else {
            self.preferred_width()
        };
        let plan_w = if let Some((orig_avail, arranged_w)) = self.reconcile_override {
            if Self::same_constraint(available_width, orig_avail) {
                arranged_w
            } else {
                self.reconcile_override = None;
                desired_w
            }
        } else {
            desired_w
        };
        (desired_w, plan_w)
    }

    /// Records the final arranged width and returns `true` when native
    /// visibility disagrees with `placed` and needs a post-arrange sync.
    fn record_arrange(&mut self, final_width: f32, placed: &NavBarLayoutResult) -> bool {
        let needs_sync = self.needs_visibility_reconcile(placed);
        if needs_sync {
            let orig_avail = self.last_measure_avail_w.unwrap_or(final_width);
            self.reconcile_override = Some((orig_avail, final_width));
        } else if let Some((_, arranged_w)) = self.reconcile_override
            && (arranged_w - final_width).abs() > 0.5
        {
            self.reconcile_override = None;
        }
        needs_sync
    }

    fn pending_reconcile_width(&self) -> Option<f32> {
        self.reconcile_override.map(|(_, arranged_w)| arranged_w)
    }

    fn preferred_width(&self) -> f32 {
        let back_w = if self.has_back {
            self.back_sz.Width
        } else {
            0.0
        };
        let lead_w: f32 = self.leading_sz.iter().map(|s| s.Width).sum();
        let trail_w: f32 = self.trailing_sz.iter().map(|s| s.Width).sum();
        let lead_gaps = (self.leading_sz.len() + usize::from(self.has_back)).saturating_sub(1)
            as f32
            * BAR_ITEM_GAP;
        let trail_gaps = self.trailing_sz.len().saturating_sub(1) as f32 * BAR_ITEM_GAP;
        BAR_INSET_X * 2.0
            + back_w
            + lead_w
            + lead_gaps
            + self.title_sz.Width
            + trail_w
            + trail_gaps
            + BAR_GROUP_GAP * 2.0
    }

    /// Pure width-budget & RTL layout strictly from cached intrinsic metrics.
    /// Never invokes native measurement.
    fn plan(&self, bar_width: f32, rtl: bool) -> NavBarLayoutResult {
        let leading_w: Vec<f32> = self.leading_sz.iter().map(|s| s.Width).collect();
        let trailing_w: Vec<f32> = self.trailing_sz.iter().map(|s| s.Width).collect();
        layout_nav_bar(NavBarLayoutInput {
            bar_width,
            inset_x: BAR_INSET_X,
            item_gap: BAR_ITEM_GAP,
            group_gap: BAR_GROUP_GAP,
            min_title_width: MIN_TITLE_WIDTH,
            back_width: self.has_back.then_some(self.back_sz.Width),
            leading_widths: &leading_w,
            trailing_widths: &trailing_w,
            overflow_width: self.overflow_sz.Width,
            title_intrinsic_width: self.title_sz.Width,
            center_title: false,
            rtl,
        })
    }

    /// Computes only the visibility transitions that actually changed compared
    /// to the last committed visibility, updating the committed cache in place.
    fn diff_visibility(slot: &mut Option<bool>, next: bool) -> Option<bool> {
        if *slot == Some(next) {
            None
        } else {
            *slot = Some(next);
            Some(next)
        }
    }

    /// Returns `true` if any control's desired visibility in `placed` disagrees
    /// with the last committed native `Visibility` (e.g. when `ArrangeOverride`
    /// received a different width than `MeasureOverride`).
    fn needs_visibility_reconcile(&self, placed: &NavBarLayoutResult) -> bool {
        if self.has_back && self.vis_back != Some(placed.back.is_some()) {
            return true;
        }
        if self
            .vis_leading
            .iter()
            .zip(&placed.leading)
            .any(|(vis, span)| *vis != Some(span.is_some()))
        {
            return true;
        }
        if self
            .vis_trailing
            .iter()
            .zip(&placed.trailing)
            .any(|(vis, span)| *vis != Some(span.is_some()))
        {
            return true;
        }
        if self.vis_overflow != Some(placed.overflow.is_some()) {
            return true;
        }
        if self.vis_title != Some(placed.title.width > 0.5) {
            return true;
        }
        false
    }
}

#[derive(Clone)]
struct NavBarInvalidator {
    panel: Rc<RefCell<Option<Panel>>>,
    cache: Rc<RefCell<NavBarCache>>,
}

impl NavBarInvalidator {
    fn invalidate_panel(&self) {
        if let Some(panel) = self.panel.borrow().as_ref() {
            super::ignore_error(panel.InvalidateMeasure());
        }
    }

    fn invalidate_back(&self) {
        self.cache.borrow_mut().back_dirty = true;
        self.invalidate_panel();
    }

    fn invalidate_leading(&self, idx: usize) {
        if let Some(flag) = self.cache.borrow_mut().leading_dirty.get_mut(idx) {
            *flag = true;
        }
        self.invalidate_panel();
    }

    fn invalidate_trailing(&self, idx: usize) {
        if let Some(flag) = self.cache.borrow_mut().trailing_dirty.get_mut(idx) {
            *flag = true;
        }
        self.invalidate_panel();
    }

    fn invalidate_title(&self) {
        self.cache.borrow_mut().title_dirty = true;
        self.invalidate_panel();
    }
}

fn make_bar_button(
    route_ctx: &SetupContext,
    action: NavBarAction,
    on_content_change: impl Fn() + Clone + 'static,
) -> Button {
    let button = Button::new().expect("failed to create WinUI nav bar button");
    super::button::apply_style(&button, "SubtleButtonStyle");
    super::ignore_error(button.SetMinWidth(36.0));
    super::ignore_error(button.SetMinHeight(36.0));
    super::ignore_error(button.SetPadding(Thickness {
        Left: 8.0,
        Top: 6.0,
        Right: 8.0,
        Bottom: 6.0,
    }));

    {
        let action = action.clone();
        super::button::attach_click(route_ctx, &button, move || action.invoke());
    }

    let scheme_signal = route_ctx.use_context(&COLOR_SCHEME);
    if let Some(icon) = action.icon.clone() {
        let img = XamlImage::new().expect("failed to create WinUI nav bar icon");
        super::ignore_error(img.SetWidth(18.0));
        super::ignore_error(img.SetHeight(18.0));
        super::ignore_error(img.SetStretch(Stretch::Uniform));
        super::ignore_error(button.SetContent(&img));

        route_ctx.create_effect(move |_, _| {
            let asset = icon.read();
            let scheme = scheme_signal
                .as_ref()
                .map(|s| s.read())
                .unwrap_or(ColorScheme::Light);
            super::image::apply_vector_icon(&img, asset, Some(Color::Label), scheme);
            on_content_change();
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            if let Ok(value) = PropertyValue::CreateString(&super::hstring(title.read())) {
                super::ignore_error(button_for_title.SetContent(&value));
            }
            on_content_change();
        });
    }

    {
        let button_for_enabled = button.clone();
        let enabled = action.enabled.clone();
        route_ctx.create_effect(move |_, _| {
            super::ignore_error(button_for_enabled.SetIsEnabled(enabled.read()));
        });
    }

    {
        let button_for_a11y = button.clone();
        let action_for_a11y = action.clone();
        route_ctx.create_effect(move |_, _| {
            let label = action_for_a11y.resolved_accessibility_label();
            let h = super::hstring(&label);
            super::ignore_error(AutomationProperties::SetName(&button_for_a11y, &h));
            if let Ok(tip) = PropertyValue::CreateString(&h) {
                super::ignore_error(ToolTipService::SetToolTip(&button_for_a11y, &tip));
            }
        });
    }

    button
}

fn make_overflow_button(
    route_ctx: &SetupContext,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
) -> Button {
    let button = Button::new().expect("failed to create WinUI nav overflow button");
    super::button::apply_style(&button, "SubtleButtonStyle");
    super::ignore_error(button.SetMinWidth(36.0));
    super::ignore_error(button.SetMinHeight(36.0));
    super::ignore_error(button.SetPadding(Thickness {
        Left: 8.0,
        Top: 6.0,
        Right: 8.0,
        Bottom: 6.0,
    }));
    if let Ok(value) = PropertyValue::CreateString(&super::hstring("⋯")) {
        super::ignore_error(button.SetContent(&value));
    }
    let label = super::hstring("More actions");
    super::ignore_error(AutomationProperties::SetName(&button, &label));
    if let Ok(tip) = PropertyValue::CreateString(&label) {
        super::ignore_error(ToolTipService::SetToolTip(&button, &tip));
    }

    let active_ids: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let active_ids = active_ids.clone();
        route_ctx.on_cleanup(move || {
            OVERFLOW_ACTIONS.with(|map| {
                let mut map = map.borrow_mut();
                for id in active_ids.borrow_mut().drain(..) {
                    map.remove(&id);
                }
            });
        });
    }

    let anchor = button.clone();
    super::button::attach_click(route_ctx, &button, move || {
        let actions = overflow_actions.borrow().clone();
        if actions.is_empty() {
            return;
        }
        OVERFLOW_ACTIONS.with(|map| {
            let mut map = map.borrow_mut();
            for id in active_ids.borrow_mut().drain(..) {
                map.remove(&id);
            }
        });
        let Ok(flyout) = MenuFlyout::new() else {
            return;
        };
        if let Ok(flyout_items) = flyout.Items() {
            for action in actions {
                let Ok(item) = MenuFlyoutItem::new() else {
                    continue;
                };
                let text = action.resolved_accessibility_label();
                super::ignore_error(item.SetText(&super::hstring(&text)));
                super::ignore_error(item.SetIsEnabled(action.enabled.read()));
                let id = NEXT_OVERFLOW_ACTION_ID.with(|next| next.replace(next.get() + 1));
                OVERFLOW_ACTIONS.with(|map| map.borrow_mut().insert(id, action));
                active_ids.borrow_mut().push(id);
                let _ = item.Click(&RoutedEventHandler::new(move |_, _| {
                    let act = OVERFLOW_ACTIONS.with(|map| map.borrow().get(&id).cloned());
                    if let Some(act) = act {
                        act.invoke();
                    }
                    Ok(())
                }));
                if let Ok(base) = item.cast::<MenuFlyoutItemBase>() {
                    super::ignore_error(flyout_items.Append(&base));
                }
            }
        }
        if let Ok(fe) = anchor.cast::<FrameworkElement>() {
            super::ignore_error(flyout.ShowAt(&fe));
        }
    });

    button
}

fn make_back_button(route_ctx: &SetupContext, on_back: impl Fn() + 'static) -> Button {
    let button = Button::new().expect("failed to create WinUI back button");
    super::button::apply_style(&button, "SubtleButtonStyle");
    super::ignore_error(button.SetMinWidth(36.0));
    super::ignore_error(button.SetMinHeight(36.0));
    super::ignore_error(button.SetPadding(Thickness {
        Left: 8.0,
        Top: 6.0,
        Right: 8.0,
        Bottom: 6.0,
    }));
    if let Ok(value) = PropertyValue::CreateString(&super::hstring("←")) {
        super::ignore_error(button.SetContent(&value));
    }
    let back_label = super::hstring("Back");
    super::ignore_error(AutomationProperties::SetName(&button, &back_label));
    if let Ok(tip) = PropertyValue::CreateString(&back_label) {
        super::ignore_error(ToolTipService::SetToolTip(&button, &tip));
    }
    super::button::attach_click(route_ctx, &button, on_back);
    button
}

struct NavBarPanel {
    back: Option<(Button, NavBarAction)>,
    leading: Vec<(Button, NavBarAction)>,
    trailing: Vec<(Button, NavBarAction)>,
    overflow_btn: Button,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
    title: TextBlock,
    rtl: Rc<Cell<bool>>,
    cache: Rc<RefCell<NavBarCache>>,
    panel: Rc<RefCell<Option<Panel>>>,
    sync_scheduled: Cell<bool>,
    sync_cb_id: Cell<Option<usize>>,
}

impl NavBarPanel {
    fn measure_element_unconstrained(el: &super::NativeViewHandle, bar_h: f32) -> WinSize {
        super::ignore_error(el.Measure(WinSize {
            Width: f32::INFINITY,
            Height: bar_h,
        }));
        el.DesiredSize().unwrap_or(WinSize {
            Width: 36.0,
            Height: 36.0,
        })
    }

    fn set_vis(el: &super::NativeViewHandle, visible: bool) {
        let vis = if visible {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        };
        super::ignore_error(el.SetVisibility(vis));
    }

    /// Refreshes intrinsic measurements ONLY for dirty controls (never toggling
    /// visibility of already-cached collapsed controls on repeat measure passes).
    fn refresh_dirty_metrics(&self, bar_h: f32) {
        let mut cache = self.cache.borrow_mut();

        if let Some((b, _)) = &self.back
            && cache.back_dirty
        {
            let el = super::to_element(b);
            let was_collapsed = cache.vis_back == Some(false);
            if was_collapsed {
                Self::set_vis(&el, true);
                cache.vis_back = Some(true);
            }
            cache.back_sz = Self::measure_element_unconstrained(&el, bar_h);
            cache.back_dirty = false;
        }

        for (i, (b, _)) in self.leading.iter().enumerate() {
            if cache.leading_dirty[i] {
                let el = super::to_element(b);
                if cache.vis_leading[i] == Some(false) {
                    Self::set_vis(&el, true);
                    cache.vis_leading[i] = Some(true);
                }
                cache.leading_sz[i] = Self::measure_element_unconstrained(&el, bar_h);
                cache.leading_dirty[i] = false;
            }
        }

        for (i, (b, _)) in self.trailing.iter().enumerate() {
            if cache.trailing_dirty[i] {
                let el = super::to_element(b);
                if cache.vis_trailing[i] == Some(false) {
                    Self::set_vis(&el, true);
                    cache.vis_trailing[i] = Some(true);
                }
                cache.trailing_sz[i] = Self::measure_element_unconstrained(&el, bar_h);
                cache.trailing_dirty[i] = false;
            }
        }

        if cache.overflow_dirty {
            let el = super::to_element(&self.overflow_btn);
            if cache.vis_overflow == Some(false) {
                Self::set_vis(&el, true);
                cache.vis_overflow = Some(true);
            }
            cache.overflow_sz = Self::measure_element_unconstrained(&el, bar_h);
            cache.overflow_dirty = false;
        }

        if cache.title_dirty {
            let el = super::to_element(&self.title);
            if cache.vis_title == Some(false) {
                Self::set_vis(&el, true);
                cache.vis_title = Some(true);
            }
            cache.title_sz = Self::measure_element_unconstrained(&el, bar_h);
            cache.title_dirty = false;
        }
    }

    fn update_overflow_actions(&self, placed: &NavBarLayoutResult) {
        let mut overflow_list = Vec::new();
        if placed.overflow_back
            && let Some((_, back_action)) = &self.back
        {
            overflow_list.push(back_action.clone());
        }
        for &idx in &placed.overflow_leading {
            overflow_list.push(self.leading[idx].1.clone());
        }
        for &idx in &placed.overflow_trailing {
            overflow_list.push(self.trailing[idx].1.clone());
        }
        *self.overflow_actions.borrow_mut() = overflow_list;
    }

    fn commit_visibility_and_measure_visible(&self, placed: &NavBarLayoutResult, bar_h: f32) {
        let mut cache = self.cache.borrow_mut();

        if let Some((b, _)) = &self.back {
            let el = super::to_element(b);
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_back, placed.back.is_some())
            {
                Self::set_vis(&el, vis);
            }
            if let Some(span) = placed.back {
                super::ignore_error(el.Measure(WinSize {
                    Width: span.width,
                    Height: bar_h,
                }));
            }
        }

        for (i, ((b, _), span)) in self.leading.iter().zip(&placed.leading).enumerate() {
            let el = super::to_element(b);
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_leading[i], span.is_some())
            {
                Self::set_vis(&el, vis);
            }
            if let Some(span) = span {
                super::ignore_error(el.Measure(WinSize {
                    Width: span.width,
                    Height: bar_h,
                }));
            }
        }

        for (i, ((b, _), span)) in self.trailing.iter().zip(&placed.trailing).enumerate() {
            let el = super::to_element(b);
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_trailing[i], span.is_some())
            {
                Self::set_vis(&el, vis);
            }
            if let Some(span) = span {
                super::ignore_error(el.Measure(WinSize {
                    Width: span.width,
                    Height: bar_h,
                }));
            }
        }

        {
            let el = super::to_element(&self.overflow_btn);
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_overflow, placed.overflow.is_some())
            {
                Self::set_vis(&el, vis);
            }
            if let Some(span) = placed.overflow {
                super::ignore_error(el.Measure(WinSize {
                    Width: span.width,
                    Height: bar_h,
                }));
            }
        }

        {
            let el = super::to_element(&self.title);
            let show_title = placed.title.width > 0.5;
            if let Some(vis) = NavBarCache::diff_visibility(&mut cache.vis_title, show_title) {
                Self::set_vis(&el, vis);
            }
            if show_title {
                super::ignore_error(el.Measure(WinSize {
                    Width: placed.title.width,
                    Height: bar_h,
                }));
            }
        }
    }

    fn schedule_visibility_sync(&self) {
        if self.sync_scheduled.replace(true) {
            return;
        }
        let Some(cb_id) = self.sync_cb_id.get() else {
            self.sync_scheduled.set(false);
            return;
        };
        let Ok(dispatcher) = DispatcherQueue::GetForCurrentThread() else {
            self.sync_scheduled.set(false);
            return;
        };
        let handler = DispatcherQueueHandler::new(move || {
            call_sync_callback(cb_id);
            Ok(())
        });
        if dispatcher.TryEnqueue(&handler).is_err() {
            self.sync_scheduled.set(false);
        }
    }

    /// Runs outside `ArrangeOverride` on the UI dispatcher when `arrange` saw a
    /// different width than `measure`. Commits the exact visibility transitions
    /// for the final width and triggers a follow-up measure/arrange so newly
    /// visible controls (such as the overflow button) render and accept clicks.
    fn sync_visibility_after_arrange(&self) {
        self.sync_scheduled.set(false);
        let Some(bar_w) = self.cache.borrow().pending_reconcile_width() else {
            return;
        };
        let placed = self.cache.borrow().plan(bar_w, self.rtl.get());
        if !self.cache.borrow().needs_visibility_reconcile(&placed) {
            return;
        }
        let mut cache = self.cache.borrow_mut();
        if let Some((b, _)) = &self.back
            && let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_back, placed.back.is_some())
        {
            Self::set_vis(&super::to_element(b), vis);
        }
        for (i, ((b, _), span)) in self.leading.iter().zip(&placed.leading).enumerate() {
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_leading[i], span.is_some())
            {
                Self::set_vis(&super::to_element(b), vis);
            }
        }
        for (i, ((b, _), span)) in self.trailing.iter().zip(&placed.trailing).enumerate() {
            if let Some(vis) =
                NavBarCache::diff_visibility(&mut cache.vis_trailing[i], span.is_some())
            {
                Self::set_vis(&super::to_element(b), vis);
            }
        }
        if let Some(vis) =
            NavBarCache::diff_visibility(&mut cache.vis_overflow, placed.overflow.is_some())
        {
            Self::set_vis(&super::to_element(&self.overflow_btn), vis);
        }
        if let Some(vis) =
            NavBarCache::diff_visibility(&mut cache.vis_title, placed.title.width > 0.5)
        {
            Self::set_vis(&super::to_element(&self.title), vis);
        }
        drop(cache);
        self.update_overflow_actions(&placed);
        if let Some(panel) = self.panel.borrow().as_ref() {
            super::ignore_error(panel.InvalidateMeasure());
        }
    }

    fn arrange_element(el: &super::NativeViewHandle, x: f32, width: f32, height: f32, bar_h: f32) {
        let h = height.min(bar_h).max(0.0);
        let y = ((bar_h - h) * 0.5).max(0.0);
        super::ignore_error(el.Arrange(Rect {
            X: x,
            Y: y,
            Width: width.max(0.0),
            Height: h,
        }));
    }

    fn arrange_hidden(el: &super::NativeViewHandle) {
        super::ignore_error(el.Arrange(Rect {
            X: 0.0,
            Y: 0.0,
            Width: 0.0,
            Height: 0.0,
        }));
    }
}

impl PanelLayout for NavBarPanel {
    fn measure(&self, available: WinSize) -> WinSize {
        let bar_h = if available.Height.is_finite() {
            BAR_HEIGHT.min(available.Height.max(0.0))
        } else {
            BAR_HEIGHT
        };
        self.refresh_dirty_metrics(bar_h);

        let (desired_w, placed) = {
            let mut cache = self.cache.borrow_mut();
            let (desired_w, plan_w) = cache.resolve_measure_widths(available.Width);
            let placed = cache.plan(plan_w, self.rtl.get());
            (desired_w, placed)
        };

        self.commit_visibility_and_measure_visible(&placed, bar_h);
        self.update_overflow_actions(&placed);

        WinSize {
            Width: desired_w,
            Height: bar_h,
        }
    }

    /// Pure arrange pass: allocates strictly from cached metrics without
    /// calling native `Measure` or mutating `Visibility` inside `ArrangeOverride`.
    fn arrange(&self, final_size: WinSize) -> WinSize {
        let bar_h = final_size.Height.max(0.0);
        let bar_w = final_size.Width.max(0.0);

        let (placed, needs_sync, back_h, lead_h, trail_h, ov_h, title_h) = {
            let mut cache = self.cache.borrow_mut();
            let placed = cache.plan(bar_w, self.rtl.get());
            let needs_sync = cache.record_arrange(bar_w, &placed);
            (
                placed,
                needs_sync,
                cache.back_sz.Height,
                cache
                    .leading_sz
                    .iter()
                    .map(|s| s.Height)
                    .collect::<Vec<_>>(),
                cache
                    .trailing_sz
                    .iter()
                    .map(|s| s.Height)
                    .collect::<Vec<_>>(),
                cache.overflow_sz.Height,
                cache.title_sz.Height,
            )
        };
        self.update_overflow_actions(&placed);
        if needs_sync {
            self.schedule_visibility_sync();
        }

        if let Some((b, _)) = &self.back {
            let el = super::to_element(b);
            if let Some(span) = placed.back {
                Self::arrange_element(&el, span.x, span.width, back_h, bar_h);
            } else {
                Self::arrange_hidden(&el);
            }
        }
        for ((b, _), (span, &h)) in self.leading.iter().zip(placed.leading.iter().zip(&lead_h)) {
            let el = super::to_element(b);
            if let Some(span) = span {
                Self::arrange_element(&el, span.x, span.width, h, bar_h);
            } else {
                Self::arrange_hidden(&el);
            }
        }
        for ((b, _), (span, &h)) in self
            .trailing
            .iter()
            .zip(placed.trailing.iter().zip(&trail_h))
        {
            let el = super::to_element(b);
            if let Some(span) = span {
                Self::arrange_element(&el, span.x, span.width, h, bar_h);
            } else {
                Self::arrange_hidden(&el);
            }
        }
        {
            let el = super::to_element(&self.overflow_btn);
            if let Some(span) = placed.overflow {
                Self::arrange_element(&el, span.x, span.width, ov_h, bar_h);
            } else {
                Self::arrange_hidden(&el);
            }
        }
        {
            let el = super::to_element(&self.title);
            if placed.title.width > 0.5 {
                Self::arrange_element(&el, placed.title.x, placed.title.width, title_h, bar_h);
            } else {
                Self::arrange_hidden(&el);
            }
        }
        final_size
    }
}

impl NavigationPlatform for super::WinUI {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let has_options = navigation.has_route_options();
        let state = navigation.state.clone();
        NativeView::from_parts(
            move |ctx| {
                let container = Grid::new().expect("failed to create WinUI navigation host");
                let children = container.Children().expect("navigation grid children");
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        super::window::mount_page(ctx, content);
                    },
                    {
                        let children = children.clone();
                        let state = state.clone();
                        move |route_ctx, _route, depth, options, view| {
                            let page_element = if has_options {
                                let page_grid =
                                    Grid::new().expect("failed to create nav page grid");
                                if let Ok(rows) = page_grid.RowDefinitions() {
                                    let bar_row = RowDefinition::new().expect("row def");
                                    super::ignore_error(bar_row.SetHeight(GridLength {
                                        Value: 0.0,
                                        GridUnitType: GridUnitType::Auto,
                                    }));
                                    let content_row = RowDefinition::new().expect("row def");
                                    super::ignore_error(content_row.SetHeight(GridLength {
                                        Value: 1.0,
                                        GridUnitType: GridUnitType::Star,
                                    }));
                                    super::ignore_error(rows.Append(&bar_row));
                                    super::ignore_error(rows.Append(&content_row));
                                }

                                let bar_border = Border::new().expect("nav bar border");
                                super::ignore_error(bar_border.SetBorderThickness(Thickness {
                                    Left: 0.0,
                                    Top: 0.0,
                                    Right: 0.0,
                                    Bottom: 1.0,
                                }));
                                if let Ok(brush) = super::label::color_brush(Color::Separator) {
                                    super::ignore_error(bar_border.SetBorderBrush(&brush));
                                }
                                if let Ok(bg) = super::label::color_brush(Color::Background) {
                                    super::ignore_error(bar_border.SetBackground(&bg));
                                }

                                let panel_slot: Rc<RefCell<Option<Panel>>> =
                                    Rc::new(RefCell::new(None));
                                let cache = Rc::new(RefCell::new(NavBarCache::new(
                                    depth > 0,
                                    options.leading.len(),
                                    options.trailing.len(),
                                )));
                                let invalidator = NavBarInvalidator {
                                    panel: panel_slot.clone(),
                                    cache: cache.clone(),
                                };

                                let back = if depth > 0 {
                                    let state = state.clone();
                                    let back_action = NavBarAction::new("Back", move || {
                                        state.pop();
                                    });
                                    let btn = make_back_button(route_ctx, {
                                        let back_action = back_action.clone();
                                        move || back_action.invoke()
                                    });
                                    Some((btn, back_action))
                                } else {
                                    None
                                };

                                let mut leading = Vec::new();
                                for (idx, action) in options.leading.into_iter().enumerate() {
                                    let inv = invalidator.clone();
                                    let btn =
                                        make_bar_button(route_ctx, action.clone(), move || {
                                            inv.invalidate_leading(idx);
                                        });
                                    leading.push((btn, action));
                                }

                                let mut trailing = Vec::new();
                                for (idx, action) in options.trailing.into_iter().enumerate() {
                                    let inv = invalidator.clone();
                                    let btn =
                                        make_bar_button(route_ctx, action.clone(), move || {
                                            inv.invalidate_trailing(idx);
                                        });
                                    trailing.push((btn, action));
                                }

                                let overflow_actions = Rc::new(RefCell::new(Vec::new()));
                                let overflow_btn =
                                    make_overflow_button(route_ctx, overflow_actions.clone());

                                let title_block = TextBlock::new().expect("nav title");
                                super::ignore_error(title_block.SetFontSize(16.0));
                                super::ignore_error(
                                    title_block.SetTextTrimming(TextTrimming::CharacterEllipsis),
                                );
                                super::ignore_error(
                                    title_block.SetVerticalAlignment(VerticalAlignment::Center),
                                );
                                super::ignore_error(
                                    title_block.SetHorizontalAlignment(HorizontalAlignment::Left),
                                );
                                {
                                    let title_block = title_block.clone();
                                    let inv = invalidator.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        super::ignore_error(
                                            title_block.SetText(&super::hstring(title.read())),
                                        );
                                        inv.invalidate_title();
                                    });
                                }

                                let rtl = Rc::new(Cell::new(false));
                                if let Some(direction) = route_ctx.use_context(&LAYOUT_DIRECTION) {
                                    let rtl_flag = rtl.clone();
                                    let back_for_dir = back.as_ref().map(|(b, _)| b.clone());
                                    let inv = invalidator.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        let is_rtl = direction.read() == LayoutDirection::Rtl;
                                        rtl_flag.set(is_rtl);
                                        if let Some(back_btn) = &back_for_dir
                                            && let Ok(val) = PropertyValue::CreateString(
                                                &super::hstring(if is_rtl { "→" } else { "←" }),
                                            )
                                        {
                                            super::ignore_error(back_btn.SetContent(&val));
                                            inv.invalidate_back();
                                        } else {
                                            inv.invalidate_panel();
                                        }
                                    });
                                }

                                let bar_layout = Rc::new(NavBarPanel {
                                    back: back.clone(),
                                    leading: leading.clone(),
                                    trailing: trailing.clone(),
                                    overflow_btn: overflow_btn.clone(),
                                    overflow_actions,
                                    title: title_block.clone(),
                                    rtl,
                                    cache,
                                    panel: panel_slot.clone(),
                                    sync_scheduled: Cell::new(false),
                                    sync_cb_id: Cell::new(None),
                                });
                                let sync_id = insert_sync_callback({
                                    let bar_layout = Rc::clone(&bar_layout);
                                    move || bar_layout.sync_visibility_after_arrange()
                                });
                                bar_layout.sync_cb_id.set(Some(sync_id));
                                route_ctx.on_cleanup(move || remove_sync_callback(sync_id));
                                let bar_panel = create_panel(route_ctx, bar_layout);
                                *panel_slot.borrow_mut() = Some(bar_panel.clone());

                                if let Ok(bar_children) = bar_panel.Children() {
                                    if let Some((b, _)) = &back {
                                        super::ignore_error(
                                            bar_children.Append(&super::to_element(b)),
                                        );
                                    }
                                    for (b, _) in &leading {
                                        super::ignore_error(
                                            bar_children.Append(&super::to_element(b)),
                                        );
                                    }
                                    super::ignore_error(
                                        bar_children.Append(&super::to_element(&title_block)),
                                    );
                                    for (b, _) in &trailing {
                                        super::ignore_error(
                                            bar_children.Append(&super::to_element(b)),
                                        );
                                    }
                                    super::ignore_error(
                                        bar_children.Append(&super::to_element(&overflow_btn)),
                                    );
                                }

                                super::ignore_error(bar_border.SetChild(&bar_panel));
                                super::ignore_error(Grid::SetRow(&bar_border, 0));

                                if let Ok(fe) = view.cast::<FrameworkElement>() {
                                    super::ignore_error(Grid::SetRow(&fe, 1));
                                }

                                if let Ok(page_children) = page_grid.Children() {
                                    super::ignore_error(
                                        page_children.Append(&super::to_element(&bar_border)),
                                    );
                                    super::ignore_error(page_children.Append(&view));
                                }
                                super::to_element(&page_grid)
                            } else {
                                view
                            };

                            super::ignore_error(page_element.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(children.Append(&page_element));
                            page_element
                        }
                    },
                    move |pages, removed| {
                        for (_, view) in removed {
                            let mut index = 0;
                            if children.IndexOf(view, &mut index).unwrap_or(false) {
                                super::ignore_error(children.RemoveAt(index));
                            }
                        }
                        for (index, (_, view)) in pages.iter().enumerate() {
                            let visibility = if index + 1 == pages.len() {
                                Visibility::Visible
                            } else {
                                Visibility::Collapsed
                            };
                            super::ignore_error(view.SetVisibility(visibility));
                        }
                    },
                );
                container
            },
            |view| super::to_element(&view),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::NavBarCache;
    use windows::Foundation::Size as WinSize;

    #[test]
    fn repeated_measure_at_stable_width_emits_zero_visibility_toggles() {
        let mut cache = NavBarCache::new(false, 1, 1);
        cache.leading_sz[0] = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        cache.trailing_sz[0] = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        cache.overflow_sz = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        cache.title_sz = WinSize {
            Width: 80.0,
            Height: 24.0,
        };
        cache.leading_dirty[0] = false;
        cache.trailing_dirty[0] = false;
        cache.overflow_dirty = false;
        cache.title_dirty = false;

        // First commit at 400 DIP (no overflow): sets initial committed visibility.
        let plan1 = cache.plan(400.0, false);
        assert!(plan1.overflow.is_none());
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_overflow, plan1.overflow.is_some()),
            Some(false)
        );
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_leading[0], plan1.leading[0].is_some()),
            Some(true)
        );
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_trailing[0], plan1.trailing[0].is_some()),
            Some(true)
        );

        // Second pass at the same 400 DIP width: overflow stays hidden with zero toggles.
        let plan2 = cache.plan(400.0, false);
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_overflow, plan2.overflow.is_some()),
            None
        );
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_leading[0], plan2.leading[0].is_some()),
            None
        );
        assert_eq!(
            NavBarCache::diff_visibility(&mut cache.vis_trailing[0], plan2.trailing[0].is_some()),
            None
        );
    }

    #[test]
    fn arrange_at_narrower_width_than_measure_allocates_from_cached_metrics_without_remeasure() {
        let mut cache = NavBarCache::new(true, 2, 4);
        cache.back_sz = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        for s in &mut cache.leading_sz {
            *s = WinSize {
                Width: 48.0,
                Height: 36.0,
            };
        }
        for s in &mut cache.trailing_sz {
            *s = WinSize {
                Width: 48.0,
                Height: 36.0,
            };
        }
        cache.overflow_sz = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        cache.title_sz = WinSize {
            Width: 100.0,
            Height: 24.0,
        };

        let commit_all = |cache: &mut NavBarCache, plan: &crate::widgets::NavBarLayoutResult| {
            let mut toggles = 0usize;
            if NavBarCache::diff_visibility(&mut cache.vis_back, plan.back.is_some()).is_some() {
                toggles += 1;
            }
            for (slot, span) in cache.vis_leading.iter_mut().zip(&plan.leading) {
                if NavBarCache::diff_visibility(slot, span.is_some()).is_some() {
                    toggles += 1;
                }
            }
            for (slot, span) in cache.vis_trailing.iter_mut().zip(&plan.trailing) {
                if NavBarCache::diff_visibility(slot, span.is_some()).is_some() {
                    toggles += 1;
                }
            }
            if NavBarCache::diff_visibility(&mut cache.vis_overflow, plan.overflow.is_some())
                .is_some()
            {
                toggles += 1;
            }
            if NavBarCache::diff_visibility(&mut cache.vis_title, plan.title.width > 0.5).is_some()
            {
                toggles += 1;
            }
            toggles
        };

        // Pass 1: Measure at finite 600 DIP, then arrange at finite 240 DIP.
        let (desired_w1, plan_w1) = cache.resolve_measure_widths(600.0);
        assert_eq!(desired_w1, 600.0);
        assert_eq!(plan_w1, 600.0);
        let wide_plan = cache.plan(plan_w1, false);
        assert!(wide_plan.overflow.is_none());
        assert!(wide_plan.overflow_trailing.is_empty());
        assert!(commit_all(&mut cache, &wide_plan) > 0);
        assert_eq!(cache.vis_overflow, Some(false));

        let narrow_plan = cache.plan(240.0, false);
        assert!(narrow_plan.overflow.is_some());
        assert!(!narrow_plan.overflow_trailing.is_empty());
        let ov = narrow_plan.overflow.unwrap();
        assert!(ov.width >= 35.9 && ov.x + ov.width <= 240.01);
        assert!(cache.record_arrange(240.0, &narrow_plan));
        assert_eq!(cache.pending_reconcile_width(), Some(240.0));

        // Post-arrange dispatcher callback commits 240 DIP visibility and requests
        // a follow-up measure.
        let sync_w = cache.pending_reconcile_width().unwrap();
        let sync_plan = cache.plan(sync_w, false);
        assert!(commit_all(&mut cache, &sync_plan) > 0);
        assert_eq!(cache.vis_overflow, Some(true));

        // Repeated passes with BOTH finite widths held constant (measure=600, arrange=240)
        // must converge immediately with zero visibility toggles and zero further syncs,
        // while keeping the parent-facing desired width at 600 DIP.
        for _ in 0..4 {
            let (dw, pw) = cache.resolve_measure_widths(600.0);
            assert_eq!(dw, 600.0);
            assert_eq!(pw, 240.0);
            let mp = cache.plan(pw, false);
            assert_eq!(commit_all(&mut cache, &mp), 0);
            assert_eq!(cache.vis_overflow, Some(true));

            let ap = cache.plan(240.0, false);
            assert!(!cache.record_arrange(240.0, &ap));
        }

        // Reverse mismatch with both finite widths held constant (measure=240, arrange=600):
        // converges after one post-arrange sync with zero oscillation on subsequent passes.
        let (dw_narrow, pw_narrow) = cache.resolve_measure_widths(240.0);
        assert_eq!(dw_narrow, 240.0);
        assert_eq!(pw_narrow, 240.0);
        let mp_narrow = cache.plan(pw_narrow, false);
        assert_eq!(commit_all(&mut cache, &mp_narrow), 0);

        let restored_plan = cache.plan(600.0, false);
        assert!(cache.record_arrange(600.0, &restored_plan));
        let sync_w2 = cache.pending_reconcile_width().unwrap();
        let sync_plan2 = cache.plan(sync_w2, false);
        assert!(commit_all(&mut cache, &sync_plan2) > 0);
        assert_eq!(cache.vis_overflow, Some(false));
        assert!(cache.vis_trailing.iter().all(|v| *v == Some(true)));

        for _ in 0..4 {
            let (dw, pw) = cache.resolve_measure_widths(240.0);
            assert_eq!(dw, 240.0);
            assert_eq!(pw, 600.0);
            let mp = cache.plan(pw, false);
            assert_eq!(commit_all(&mut cache, &mp), 0);
            assert_eq!(cache.vis_overflow, Some(false));

            let ap = cache.plan(600.0, false);
            assert!(!cache.record_arrange(600.0, &ap));
        }
    }

    #[test]
    fn unconstrained_measure_keeps_intrinsic_desired_width_after_temporary_narrow_arrange() {
        let mut cache = NavBarCache::new(false, 1, 2);
        cache.leading_sz[0] = WinSize {
            Width: 48.0,
            Height: 36.0,
        };
        cache.trailing_sz[0] = WinSize {
            Width: 48.0,
            Height: 36.0,
        };
        cache.trailing_sz[1] = WinSize {
            Width: 48.0,
            Height: 36.0,
        };
        cache.overflow_sz = WinSize {
            Width: 36.0,
            Height: 36.0,
        };
        cache.title_sz = WinSize {
            Width: 96.0,
            Height: 24.0,
        };

        let commit_all = |cache: &mut NavBarCache, plan: &crate::widgets::NavBarLayoutResult| {
            let mut toggles = 0usize;
            for (slot, span) in cache.vis_leading.iter_mut().zip(&plan.leading) {
                if NavBarCache::diff_visibility(slot, span.is_some()).is_some() {
                    toggles += 1;
                }
            }
            for (slot, span) in cache.vis_trailing.iter_mut().zip(&plan.trailing) {
                if NavBarCache::diff_visibility(slot, span.is_some()).is_some() {
                    toggles += 1;
                }
            }
            if NavBarCache::diff_visibility(&mut cache.vis_overflow, plan.overflow.is_some())
                .is_some()
            {
                toggles += 1;
            }
            if NavBarCache::diff_visibility(&mut cache.vis_title, plan.title.width > 0.5).is_some()
            {
                toggles += 1;
            }
            toggles
        };

        // 1. Initial unconstrained measure reports full intrinsic preferred width.
        let initial_pref = cache.preferred_width();
        let (dw1, pw1) = cache.resolve_measure_widths(f32::INFINITY);
        assert_eq!(dw1, initial_pref);
        assert_eq!(pw1, initial_pref);
        let plan1 = cache.plan(pw1, false);
        commit_all(&mut cache, &plan1);
        assert_eq!(cache.vis_overflow, Some(false));

        // 2. Temporary narrow arrange at 140 DIP triggers overflow and schedules sync.
        let narrow_plan = cache.plan(140.0, false);
        assert!(narrow_plan.overflow.is_some());
        assert!(cache.record_arrange(140.0, &narrow_plan));
        let sync1 = cache.plan(cache.pending_reconcile_width().unwrap(), false);
        commit_all(&mut cache, &sync1);
        assert_eq!(cache.vis_overflow, Some(true));

        // 3. An action label grows (+80 DIP) while the measure constraint stays unconstrained.
        //    Parent-facing desired width MUST rise to the new intrinsic preferred width
        //    (not stay pinned to 140 DIP), while child planning still matches 140 DIP until
        //    the parent actually allocates the larger width.
        cache.trailing_sz[0].Width += 80.0;
        let grown_pref = cache.preferred_width();
        assert!((grown_pref - (initial_pref + 80.0)).abs() < 0.01);

        let (dw2, pw2) = cache.resolve_measure_widths(f32::INFINITY);
        assert_eq!(dw2, grown_pref);
        assert_eq!(pw2, 140.0);
        let plan2 = cache.plan(pw2, false);
        commit_all(&mut cache, &plan2);

        // 4. Parent releases the temporary width limit and arranges at the reported desired width.
        let released_plan = cache.plan(dw2, false);
        assert!(released_plan.overflow.is_none());
        assert!(cache.record_arrange(dw2, &released_plan));
        let sync2 = cache.plan(cache.pending_reconcile_width().unwrap(), false);
        commit_all(&mut cache, &sync2);
        assert_eq!(cache.vis_overflow, Some(false));
        assert!(cache.vis_trailing.iter().all(|v| *v == Some(true)));

        // 5. Subsequent unconstrained passes stay converged at the full grown width.
        for _ in 0..3 {
            let (dw, pw) = cache.resolve_measure_widths(f32::INFINITY);
            assert_eq!(dw, grown_pref);
            assert_eq!(pw, grown_pref);
            let mp = cache.plan(pw, false);
            assert_eq!(commit_all(&mut cache, &mp), 0);
            let ap = cache.plan(grown_pref, false);
            assert!(!cache.record_arrange(grown_pref, &ap));
        }
    }
}
