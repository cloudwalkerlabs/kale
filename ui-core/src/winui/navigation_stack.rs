use super::panel::{PanelLayout, create_panel};
use crate::widgets::{
    COLOR_SCHEME, Color, ColorScheme, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavBarAction,
    NavBarLayoutInput, NavBarLayoutResult, NavigationPlatform, NavigationStack, bind_routes,
    layout_nav_bar,
};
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
}

fn make_bar_button(
    route_ctx: &SetupContext,
    action: NavBarAction,
    panel_slot: Rc<RefCell<Option<Panel>>>,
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
            if let Some(panel) = panel_slot.borrow().as_ref() {
                super::ignore_error(panel.InvalidateMeasure());
            }
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            if let Ok(value) = PropertyValue::CreateString(&super::hstring(title.read())) {
                super::ignore_error(button_for_title.SetContent(&value));
            }
            if let Some(panel) = panel_slot.borrow().as_ref() {
                super::ignore_error(panel.InvalidateMeasure());
            }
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
    super::ignore_error(button.SetVisibility(Visibility::Collapsed));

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

struct CachedWinNavPlan {
    width: f32,
    back_sz: Option<WinSize>,
    leading_sz: Vec<WinSize>,
    trailing_sz: Vec<WinSize>,
    overflow_sz: WinSize,
    title_sz: WinSize,
    placed: NavBarLayoutResult,
}

struct NavBarPanel {
    back: Option<(Button, NavBarAction)>,
    leading: Vec<(Button, NavBarAction)>,
    trailing: Vec<(Button, NavBarAction)>,
    overflow_btn: Button,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
    title: TextBlock,
    rtl: Rc<Cell<bool>>,
    cached: RefCell<Option<CachedWinNavPlan>>,
}

impl NavBarPanel {
    fn measure_btn(btn: &Button) -> WinSize {
        let el = super::to_element(btn);
        super::ignore_error(el.SetVisibility(Visibility::Visible));
        super::ignore_error(el.Measure(WinSize {
            Width: f32::INFINITY,
            Height: BAR_HEIGHT,
        }));
        el.DesiredSize().unwrap_or(WinSize {
            Width: 36.0,
            Height: 36.0,
        })
    }

    fn compute_plan(&self, bar_width: f32) -> CachedWinNavPlan {
        let back_sz = self.back.as_ref().map(|(b, _)| Self::measure_btn(b));
        let leading_sz: Vec<WinSize> = self
            .leading
            .iter()
            .map(|(b, _)| Self::measure_btn(b))
            .collect();
        let trailing_sz: Vec<WinSize> = self
            .trailing
            .iter()
            .map(|(b, _)| Self::measure_btn(b))
            .collect();
        let overflow_sz = Self::measure_btn(&self.overflow_btn);

        let title_el = super::to_element(&self.title);
        super::ignore_error(title_el.SetVisibility(Visibility::Visible));
        super::ignore_error(title_el.Measure(WinSize {
            Width: f32::INFINITY,
            Height: BAR_HEIGHT,
        }));
        let title_sz = title_el.DesiredSize().unwrap_or_default();

        let leading_w: Vec<f32> = leading_sz.iter().map(|s| s.Width).collect();
        let trailing_w: Vec<f32> = trailing_sz.iter().map(|s| s.Width).collect();

        let placed = layout_nav_bar(NavBarLayoutInput {
            bar_width,
            inset_x: BAR_INSET_X,
            item_gap: BAR_ITEM_GAP,
            group_gap: BAR_GROUP_GAP,
            min_title_width: MIN_TITLE_WIDTH,
            back_width: back_sz.map(|s| s.Width),
            leading_widths: &leading_w,
            trailing_widths: &trailing_w,
            overflow_width: overflow_sz.Width,
            title_intrinsic_width: title_sz.Width,
            center_title: false,
            rtl: self.rtl.get(),
        });

        CachedWinNavPlan {
            width: bar_width,
            back_sz,
            leading_sz,
            trailing_sz,
            overflow_sz,
            title_sz,
            placed,
        }
    }

    fn sync_visibility_and_overflow(&self, plan: &CachedWinNavPlan) {
        if let Some((b, _)) = &self.back {
            let vis = if plan.placed.back.is_some() {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            };
            super::ignore_error(b.SetVisibility(vis));
        }
        for ((b, _), span) in self.leading.iter().zip(&plan.placed.leading) {
            let vis = if span.is_some() {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            };
            super::ignore_error(b.SetVisibility(vis));
        }
        for ((b, _), span) in self.trailing.iter().zip(&plan.placed.trailing) {
            let vis = if span.is_some() {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            };
            super::ignore_error(b.SetVisibility(vis));
        }
        super::ignore_error(
            self.overflow_btn
                .SetVisibility(if plan.placed.overflow.is_some() {
                    Visibility::Visible
                } else {
                    Visibility::Collapsed
                }),
        );
        let title_vis = if plan.placed.title.width > 0.5 {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        };
        super::ignore_error(self.title.SetVisibility(title_vis));
        if plan.placed.title.width > 0.5 {
            super::ignore_error(super::to_element(&self.title).Measure(WinSize {
                Width: plan.placed.title.width,
                Height: BAR_HEIGHT,
            }));
        }

        let mut overflow_list = Vec::new();
        if plan.placed.overflow_back
            && let Some((_, back_action)) = &self.back
        {
            overflow_list.push(back_action.clone());
        }
        for &idx in &plan.placed.overflow_leading {
            overflow_list.push(self.leading[idx].1.clone());
        }
        for &idx in &plan.placed.overflow_trailing {
            overflow_list.push(self.trailing[idx].1.clone());
        }
        *self.overflow_actions.borrow_mut() = overflow_list;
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
}

impl PanelLayout for NavBarPanel {
    fn measure(&self, available: WinSize) -> WinSize {
        let bar_h = if available.Height.is_finite() {
            BAR_HEIGHT.min(available.Height.max(0.0))
        } else {
            BAR_HEIGHT
        };
        let bar_w = if available.Width.is_finite() {
            available.Width.max(0.0)
        } else {
            // Unconstrained measure: sum preferred widths.
            let back_w = self
                .back
                .as_ref()
                .map(|(b, _)| Self::measure_btn(b).Width)
                .unwrap_or(0.0);
            let lead_w: f32 = self
                .leading
                .iter()
                .map(|(b, _)| Self::measure_btn(b).Width)
                .sum();
            let trail_w: f32 = self
                .trailing
                .iter()
                .map(|(b, _)| Self::measure_btn(b).Width)
                .sum();
            let title_el = super::to_element(&self.title);
            super::ignore_error(title_el.Measure(WinSize {
                Width: f32::INFINITY,
                Height: bar_h,
            }));
            let title_w = title_el.DesiredSize().map(|s| s.Width).unwrap_or(0.0);
            BAR_INSET_X * 2.0 + back_w + lead_w + title_w + trail_w + BAR_GROUP_GAP * 2.0
        };

        let plan = self.compute_plan(bar_w);
        self.sync_visibility_and_overflow(&plan);
        *self.cached.borrow_mut() = Some(plan);
        WinSize {
            Width: bar_w,
            Height: bar_h,
        }
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        let bar_h = final_size.Height.max(0.0);
        let bar_w = final_size.Width.max(0.0);
        let needs_recompute = self
            .cached
            .borrow()
            .as_ref()
            .is_none_or(|c| (c.width - bar_w).abs() > 0.5);
        if needs_recompute {
            let plan = self.compute_plan(bar_w);
            self.sync_visibility_and_overflow(&plan);
            *self.cached.borrow_mut() = Some(plan);
        }
        let cached = self.cached.borrow();
        let Some(plan) = cached.as_ref() else {
            return final_size;
        };

        if let Some((b, _)) = &self.back
            && let (Some(span), Some(sz)) = (plan.placed.back, plan.back_sz)
        {
            Self::arrange_element(&super::to_element(b), span.x, span.width, sz.Height, bar_h);
        }
        for ((b, _), (span, sz)) in self
            .leading
            .iter()
            .zip(plan.placed.leading.iter().zip(plan.leading_sz.iter()))
        {
            if let Some(span) = span {
                Self::arrange_element(&super::to_element(b), span.x, span.width, sz.Height, bar_h);
            }
        }
        for ((b, _), (span, sz)) in self
            .trailing
            .iter()
            .zip(plan.placed.trailing.iter().zip(plan.trailing_sz.iter()))
        {
            if let Some(span) = span {
                Self::arrange_element(&super::to_element(b), span.x, span.width, sz.Height, bar_h);
            }
        }
        if let Some(span) = plan.placed.overflow {
            Self::arrange_element(
                &super::to_element(&self.overflow_btn),
                span.x,
                span.width,
                plan.overflow_sz.Height,
                bar_h,
            );
        }
        if plan.placed.title.width > 0.5 {
            Self::arrange_element(
                &super::to_element(&self.title),
                plan.placed.title.x,
                plan.placed.title.width,
                plan.title_sz.Height,
                bar_h,
            );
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
                                for action in options.leading {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        action.clone(),
                                        panel_slot.clone(),
                                    );
                                    leading.push((btn, action));
                                }

                                let mut trailing = Vec::new();
                                for action in options.trailing {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        action.clone(),
                                        panel_slot.clone(),
                                    );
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
                                    let panel_slot = panel_slot.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        super::ignore_error(
                                            title_block.SetText(&super::hstring(title.read())),
                                        );
                                        if let Some(panel) = panel_slot.borrow().as_ref() {
                                            super::ignore_error(panel.InvalidateMeasure());
                                        }
                                    });
                                }

                                let rtl = Rc::new(Cell::new(false));
                                if let Some(direction) = route_ctx.use_context(&LAYOUT_DIRECTION) {
                                    let rtl_flag = rtl.clone();
                                    let back_for_dir = back.as_ref().map(|(b, _)| b.clone());
                                    let panel_slot = panel_slot.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        let is_rtl = direction.read() == LayoutDirection::Rtl;
                                        rtl_flag.set(is_rtl);
                                        if let Some(back_btn) = &back_for_dir
                                            && let Ok(val) = PropertyValue::CreateString(
                                                &super::hstring(if is_rtl { "→" } else { "←" }),
                                            )
                                        {
                                            super::ignore_error(back_btn.SetContent(&val));
                                        }
                                        if let Some(panel) = panel_slot.borrow().as_ref() {
                                            super::ignore_error(panel.InvalidateMeasure());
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
                                    cached: RefCell::new(None),
                                });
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
