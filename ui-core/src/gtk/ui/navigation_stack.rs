use super::image_view::{VectorPaintable, resolve_rgba};
use crate::widgets::{
    COLOR_SCHEME, Color, ColorScheme, NativeView, NavBarAction, NavigationPlatform,
    NavigationStack, bind_routes,
};
use gtk4::accessible::AccessibleExtManual;
use gtk4::prelude::*;
use kale_core::{SetupContext, Signal};

fn make_bar_button(route_ctx: &SetupContext, action: NavBarAction) -> gtk4::Button {
    let button = gtk4::Button::new();
    button.add_css_class("flat");
    {
        let action = action.clone();
        let handler = button.connect_clicked(move |_| action.invoke());
        let cleanup_button = button.clone();
        route_ctx.on_cleanup(move || cleanup_button.disconnect(handler));
    }

    let scheme_signal = route_ctx.use_context(&COLOR_SCHEME);
    if let Some(icon) = action.icon.clone() {
        let paintable = VectorPaintable::new();
        let picture = gtk4::Picture::new();
        picture.set_paintable(Some(&paintable));
        picture.set_size_request(18, 18);
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk4::ContentFit::Contain);
        button.set_child(Some(&picture));

        route_ctx.create_effect(move |_, _| {
            let asset = icon.read();
            let scheme = scheme_signal
                .as_ref()
                .map(|s| s.read())
                .unwrap_or(ColorScheme::Light);
            paintable.set_asset(asset, scheme);
            paintable.set_tint(Some(resolve_rgba(&picture, Color::Label, scheme)));
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            button_for_title.set_label(&title.read());
        });
    }

    {
        let button_for_enabled = button.clone();
        let enabled = action.enabled.clone();
        route_ctx.create_effect(move |_, _| {
            button_for_enabled.set_sensitive(enabled.read());
        });
    }

    {
        let button_for_a11y = button.clone();
        let action_for_a11y = action.clone();
        route_ctx.create_effect(move |_, _| {
            let label = action_for_a11y.resolved_accessibility_label();
            button_for_a11y.set_tooltip_text(Some(&label));
            button_for_a11y.update_property(&[gtk4::accessible::Property::Label(&label)]);
        });
    }

    button
}

impl NavigationPlatform for super::platform::Gtk {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let shows_bar = navigation.shows_navigation_bar();
        let state = navigation.state.clone();
        NativeView::from_parts(
            move |ctx| {
                let stack = gtk4::Stack::new();
                stack.set_transition_type(gtk4::StackTransitionType::SlideLeftRight);
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        super::window::mount_page(ctx, content);
                    },
                    {
                        let stack = stack.clone();
                        let state = state.clone();
                        move |route_ctx, _route, depth, options, view| {
                            let page_widget: gtk4::Widget = if shows_bar {
                                let page_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                                let header = gtk4::HeaderBar::new();
                                header.set_show_title_buttons(false);

                                let title_label = gtk4::Label::new(None);
                                title_label.add_css_class("title");
                                title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                                header.set_title_widget(Some(&title_label));
                                {
                                    let title_label = title_label.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        title_label.set_text(&title.read());
                                    });
                                }

                                if depth > 0 {
                                    let back = gtk4::Button::from_icon_name("go-previous-symbolic");
                                    back.add_css_class("flat");
                                    back.set_tooltip_text(Some("Back"));
                                    back.update_property(&[gtk4::accessible::Property::Label(
                                        "Back",
                                    )]);
                                    let state = state.clone();
                                    let handler = back.connect_clicked(move |_| {
                                        state.pop();
                                    });
                                    header.pack_start(&back);
                                    route_ctx.on_cleanup(move || back.disconnect(handler));
                                }

                                for action in options.leading {
                                    let button = make_bar_button(route_ctx, action);
                                    header.pack_start(&button);
                                }

                                // GTK HeaderBar packs end widgets from right to left, so reverse
                                // to preserve declared left-to-right order.
                                for action in options.trailing.into_iter().rev() {
                                    let button = make_bar_button(route_ctx, action);
                                    header.pack_end(&button);
                                }

                                view.set_vexpand(true);
                                view.set_hexpand(true);
                                page_box.append(&header);
                                page_box.append(&view);
                                page_box.upcast()
                            } else {
                                view
                            };
                            stack.add_child(&page_widget);
                            page_widget
                        }
                    },
                    {
                        let stack = stack.clone();
                        move |pages, removed| {
                            if let Some((_, top)) = pages.last() {
                                stack.set_visible_child(top);
                            }
                            for (_, view) in removed {
                                stack.remove(view);
                            }
                        }
                    },
                );
                stack
            },
            |view| view.upcast(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
