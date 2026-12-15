use crate::widgets::{
    COLOR_SCHEME, Color, ColorScheme, NativeView, NavBarAction, NavigationPlatform,
    NavigationStack, bind_routes,
};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Button, ColumnDefinition, Grid, Image as XamlImage, Orientation, RowDefinition,
    StackPanel, TextBlock, ToolTipService,
};
use naui_winui3::Microsoft::UI::Xaml::Media::Stretch;
use naui_winui3::Microsoft::UI::Xaml::{
    GridLength, GridUnitType, HorizontalAlignment, RoutedEventHandler, TextTrimming, Thickness,
    VerticalAlignment, Visibility,
};
use reactive_core::{SetupContext, Signal};
use windows::Foundation::PropertyValue;
use windows_core::Interface;

fn make_bar_button(route_ctx: &SetupContext, action: NavBarAction) -> Button {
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
        let handler = RoutedEventHandler::new(move |_, _| {
            action.invoke();
            Ok(())
        });
        super::ignore_error(button.Click(&handler));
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
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            if let Ok(value) = PropertyValue::CreateString(&super::hstring(title.read())) {
                super::ignore_error(button_for_title.SetContent(&value));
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

fn make_back_button(on_back: impl Fn() + 'static) -> Button {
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
    let handler = RoutedEventHandler::new(move |_, _| {
        on_back();
        Ok(())
    });
    super::ignore_error(button.Click(&handler));
    button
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
                                super::ignore_error(bar_border.SetPadding(Thickness {
                                    Left: 8.0,
                                    Top: 4.0,
                                    Right: 8.0,
                                    Bottom: 4.0,
                                }));

                                let bar_grid = Grid::new().expect("nav bar grid");
                                super::ignore_error(bar_grid.SetMinHeight(40.0));
                                if let Ok(cols) = bar_grid.ColumnDefinitions() {
                                    for (val, unit) in [
                                        (0.0, GridUnitType::Auto),
                                        (1.0, GridUnitType::Star),
                                        (0.0, GridUnitType::Auto),
                                    ] {
                                        let col = ColumnDefinition::new().expect("col def");
                                        super::ignore_error(col.SetWidth(GridLength {
                                            Value: val,
                                            GridUnitType: unit,
                                        }));
                                        super::ignore_error(cols.Append(&col));
                                    }
                                }

                                let leading_panel = StackPanel::new().expect("leading panel");
                                super::ignore_error(
                                    leading_panel.SetOrientation(Orientation::Horizontal),
                                );
                                super::ignore_error(leading_panel.SetSpacing(4.0));
                                super::ignore_error(
                                    leading_panel.SetVerticalAlignment(VerticalAlignment::Center),
                                );
                                if let Ok(leading_children) = leading_panel.Children() {
                                    if depth > 0 {
                                        let state = state.clone();
                                        let back = make_back_button(move || {
                                            state.pop();
                                        });
                                        super::ignore_error(
                                            leading_children.Append(&super::to_element(&back)),
                                        );
                                    }
                                    for action in options.leading {
                                        let btn = make_bar_button(route_ctx, action);
                                        super::ignore_error(
                                            leading_children.Append(&super::to_element(&btn)),
                                        );
                                    }
                                }
                                super::ignore_error(Grid::SetColumn(&leading_panel, 0));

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
                                super::ignore_error(title_block.SetMargin(Thickness {
                                    Left: 8.0,
                                    Top: 0.0,
                                    Right: 8.0,
                                    Bottom: 0.0,
                                }));
                                {
                                    let title_block = title_block.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        super::ignore_error(
                                            title_block.SetText(&super::hstring(title.read())),
                                        );
                                    });
                                }
                                super::ignore_error(Grid::SetColumn(&title_block, 1));

                                let trailing_panel = StackPanel::new().expect("trailing panel");
                                super::ignore_error(
                                    trailing_panel.SetOrientation(Orientation::Horizontal),
                                );
                                super::ignore_error(trailing_panel.SetSpacing(4.0));
                                super::ignore_error(
                                    trailing_panel.SetVerticalAlignment(VerticalAlignment::Center),
                                );
                                if let Ok(trailing_children) = trailing_panel.Children() {
                                    for action in options.trailing {
                                        let btn = make_bar_button(route_ctx, action);
                                        super::ignore_error(
                                            trailing_children.Append(&super::to_element(&btn)),
                                        );
                                    }
                                }
                                super::ignore_error(Grid::SetColumn(&trailing_panel, 2));

                                if let Ok(bar_children) = bar_grid.Children() {
                                    super::ignore_error(
                                        bar_children.Append(&super::to_element(&leading_panel)),
                                    );
                                    super::ignore_error(
                                        bar_children.Append(&super::to_element(&title_block)),
                                    );
                                    super::ignore_error(
                                        bar_children.Append(&super::to_element(&trailing_panel)),
                                    );
                                }
                                super::ignore_error(bar_border.SetChild(&bar_grid));
                                super::ignore_error(Grid::SetRow(&bar_border, 0));

                                if let Ok(fe) = view
                                    .cast::<naui_winui3::Microsoft::UI::Xaml::FrameworkElement>(
                                ) {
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
