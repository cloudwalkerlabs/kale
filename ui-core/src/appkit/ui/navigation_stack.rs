use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    COLOR_SCHEME, ColorScheme, NativeView, NavBarAction, NavigationPlatform, NavigationStack,
    bind_routes,
};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor,
    NSFont, NSFontWeightSemibold, NSLineBreakMode, NSStackView, NSTextAlignment, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use reactive_core::{SetupContext, Signal};

const BAR_HEIGHT: f64 = 44.0;
const BAR_INSET_X: f64 = 12.0;

struct NavPageIvars {
    bar: Retained<NSView>,
    leading: Retained<NSStackView>,
    title: Retained<NSTextField>,
    trailing: Retained<NSStackView>,
    separator: Retained<NSBox>,
    content: Retained<NSView>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveAppKitNavPageView"]
    #[ivars = NavPageIvars]
    struct NavPageView;

    impl NavPageView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe {
                let _: () = msg_send![super(self), layout];
            }
            let bounds = self.bounds();
            let width = bounds.size.width;
            let height = bounds.size.height;
            let bar_h = BAR_HEIGHT.min(height);
            let ivars = self.ivars();

            ivars
                .bar
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, bar_h)));
            let leading_size = ivars.leading.fittingSize();
            let trailing_size = ivars.trailing.fittingSize();
            let leading_x = BAR_INSET_X;
            let leading_y = ((bar_h - leading_size.height) * 0.5).max(0.0);
            ivars.leading.setFrame(NSRect::new(
                NSPoint::new(leading_x, leading_y),
                leading_size,
            ));

            let trailing_x = (width - BAR_INSET_X - trailing_size.width).max(0.0);
            let trailing_y = ((bar_h - trailing_size.height) * 0.5).max(0.0);
            ivars.trailing.setFrame(NSRect::new(
                NSPoint::new(trailing_x, trailing_y),
                trailing_size,
            ));

            let title_size = ivars.title.fittingSize();
            let left_bound = leading_x + leading_size.width + 8.0;
            let right_bound = (trailing_x - 8.0).max(left_bound);
            let avail_w = (right_bound - left_bound).max(0.0);
            let title_w = title_size.width.min(avail_w);
            let centered_x = ((width - title_w) * 0.5).clamp(left_bound, right_bound - title_w);
            let title_y = ((bar_h - title_size.height) * 0.5).max(0.0);
            ivars.title.setFrame(NSRect::new(
                NSPoint::new(centered_x, title_y),
                NSSize::new(title_w, title_size.height),
            ));

            ivars.separator.setFrame(NSRect::new(
                NSPoint::new(0.0, (bar_h - 1.0).max(0.0)),
                NSSize::new(width, 1.0),
            ));
            ivars.content.setFrame(NSRect::new(
                NSPoint::new(0.0, bar_h),
                NSSize::new(width, (height - bar_h).max(0.0)),
            ));
        }
    }
);

fn make_bar_button(
    route_ctx: &SetupContext,
    action: NavBarAction,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
    button.setBordered(false);

    let target = ActionTarget::new(
        {
            let action = action.clone();
            move |_| action.invoke()
        },
        mtm,
    );
    unsafe {
        button.setTarget(Some(target.as_object()));
        button.setAction(Some(sel!(performAction:)));
    }
    ActionTarget::attach_to(target, &button);

    let scheme_signal = route_ctx.use_context(&COLOR_SCHEME);
    if let Some(icon) = action.icon.clone() {
        let button_for_icon = button.clone();
        let title_fallback = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            let asset = icon.read();
            let scheme = scheme_signal
                .as_ref()
                .map(|s| s.read())
                .unwrap_or(ColorScheme::Light);
            if let Some(image) = super::image_view::load_vector_image(asset, scheme) {
                image.setSize(NSSize::new(18.0, 18.0));
                image.setTemplate(true);
                button_for_icon.setImage(Some(&image));
                button_for_icon.setTitle(&NSString::new());
            } else {
                button_for_icon.setImage(None);
                button_for_icon.setTitle(&NSString::from_str(&title_fallback.read()));
            }
            button_for_icon.sizeToFit();
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            button_for_title.setTitle(&NSString::from_str(&title.read()));
            button_for_title.sizeToFit();
        });
    }

    {
        let button_for_enabled = button.clone();
        let enabled = action.enabled.clone();
        route_ctx.create_effect(move |_, _| {
            button_for_enabled.setEnabled(enabled.read());
        });
    }

    {
        let button_for_a11y = button.clone();
        let action_for_a11y = action.clone();
        route_ctx.create_effect(move |_, _| {
            let label = action_for_a11y.resolved_accessibility_label();
            let ns = NSString::from_str(&label);
            button_for_a11y.setAccessibilityLabel(Some(&ns));
            button_for_a11y.setToolTip(Some(&ns));
        });
    }

    button
}

fn make_back_button(on_back: impl Fn() + 'static, mtm: MainThreadMarker) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
    button.setBordered(false);
    button.setTitle(&NSString::from_str("‹ Back"));
    let ns_label = NSString::from_str("Back");
    button.setAccessibilityLabel(Some(&ns_label));
    button.setToolTip(Some(&ns_label));
    button.sizeToFit();

    let target = ActionTarget::new(move |_| on_back(), mtm);
    unsafe {
        button.setTarget(Some(target.as_object()));
        button.setAction(Some(sel!(performAction:)));
    }
    ActionTarget::attach_to(target, &button);
    button
}

impl NavigationPlatform for super::platform::AppKit {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let has_options = navigation.has_route_options();
        let state = navigation.state.clone();
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let container = NSView::new(mtm);
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        super::window::mount_page(ctx, content);
                    },
                    {
                        let container = container.clone();
                        let state = state.clone();
                        move |route_ctx, _route, depth, options, view| {
                            let page_view: Retained<NSView> = if has_options {
                                let bar_box = NSBox::new(mtm);
                                bar_box.setBoxType(NSBoxType::Custom);
                                bar_box.setBorderWidth(0.0);
                                bar_box.setFillColor(&NSColor::windowBackgroundColor());
                                let bar: Retained<NSView> = bar_box.into_super();

                                let leading = NSStackView::new(mtm);
                                leading
                                    .setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
                                leading.setSpacing(6.0);
                                if depth > 0 {
                                    let state = state.clone();
                                    let back = make_back_button(
                                        move || {
                                            state.pop();
                                        },
                                        mtm,
                                    );
                                    leading.addArrangedSubview(&back);
                                }
                                for action in options.leading {
                                    let button = make_bar_button(route_ctx, action, mtm);
                                    leading.addArrangedSubview(&button);
                                }

                                let trailing = NSStackView::new(mtm);
                                trailing
                                    .setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
                                trailing.setSpacing(6.0);
                                for action in options.trailing {
                                    let button = make_bar_button(route_ctx, action, mtm);
                                    trailing.addArrangedSubview(&button);
                                }

                                let title_label =
                                    NSTextField::labelWithString(&NSString::new(), mtm);
                                title_label.setFont(Some(&NSFont::systemFontOfSize_weight(
                                    14.0,
                                    unsafe { NSFontWeightSemibold },
                                )));
                                title_label.setAlignment(NSTextAlignment::Center);
                                title_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                                title_label.setMaximumNumberOfLines(1);

                                let separator = NSBox::new(mtm);
                                separator.setBoxType(NSBoxType::Separator);

                                bar.addSubview(&leading);
                                bar.addSubview(&title_label);
                                bar.addSubview(&trailing);
                                bar.addSubview(&separator);

                                view.setTranslatesAutoresizingMaskIntoConstraints(true);
                                let page = NavPageView::alloc(mtm).set_ivars(NavPageIvars {
                                    bar: bar.clone(),
                                    leading,
                                    title: title_label.clone(),
                                    trailing,
                                    separator,
                                    content: view.clone(),
                                });
                                let page: Retained<NavPageView> =
                                    unsafe { msg_send![super(page), init] };
                                page.addSubview(&bar);
                                page.addSubview(&view);

                                {
                                    let title_label = title_label.clone();
                                    let page_for_layout = page.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        title_label
                                            .setStringValue(&NSString::from_str(&title.read()));
                                        page_for_layout.setNeedsLayout(true);
                                    });
                                }

                                page.into_super()
                            } else {
                                view
                            };

                            page_view.setTranslatesAutoresizingMaskIntoConstraints(true);
                            page_view.setFrame(container.bounds());
                            page_view.setAutoresizingMask(
                                NSAutoresizingMaskOptions::ViewWidthSizable
                                    | NSAutoresizingMaskOptions::ViewHeightSizable,
                            );
                            page_view.setHidden(true);
                            container.addSubview(&page_view);
                            page_view
                        }
                    },
                    |pages, removed| {
                        for (_, view) in removed {
                            view.removeFromSuperview();
                        }
                        let visible = pages.len() - 1;
                        for (index, (_, view)) in pages.iter().enumerate() {
                            view.setHidden(index != visible);
                        }
                    },
                );
                container
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
