use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    COLOR_SCHEME, ColorScheme, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavBarAction,
    NavBarLayoutInput, NavigationPlatform, NavigationStack, bind_routes, layout_nav_bar,
};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor,
    NSFont, NSFontWeightSemibold, NSLineBreakMode, NSMenu, NSMenuItem, NSTextAlignment,
    NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const BAR_HEIGHT: f64 = 44.0;
const BAR_INSET_X: f32 = 12.0;
const BAR_ITEM_GAP: f32 = 6.0;
const BAR_GROUP_GAP: f32 = 8.0;
const MIN_TITLE_WIDTH: f32 = 48.0;

struct NavPageIvars {
    bar: Retained<NSView>,
    back: Option<(Retained<NSButton>, NavBarAction)>,
    leading: Vec<(Retained<NSButton>, NavBarAction)>,
    trailing: Vec<(Retained<NSButton>, NavBarAction)>,
    overflow_btn: Retained<NSButton>,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
    title: Retained<NSTextField>,
    separator: Retained<NSBox>,
    content: Retained<NSView>,
    rtl: Cell<bool>,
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

            let back_size = ivars.back.as_ref().map(|(b, _)| b.fittingSize());
            let leading_sizes: Vec<NSSize> =
                ivars.leading.iter().map(|(b, _)| b.fittingSize()).collect();
            let trailing_sizes: Vec<NSSize> = ivars
                .trailing
                .iter()
                .map(|(b, _)| b.fittingSize())
                .collect();
            let leading_widths: Vec<f32> = leading_sizes.iter().map(|s| s.width as f32).collect();
            let trailing_widths: Vec<f32> = trailing_sizes.iter().map(|s| s.width as f32).collect();
            let overflow_size = ivars.overflow_btn.fittingSize();
            let title_size = ivars.title.fittingSize();

            let placed = layout_nav_bar(NavBarLayoutInput {
                bar_width: width as f32,
                inset_x: BAR_INSET_X,
                item_gap: BAR_ITEM_GAP,
                group_gap: BAR_GROUP_GAP,
                min_title_width: MIN_TITLE_WIDTH,
                back_width: back_size.map(|s| s.width as f32),
                leading_widths: &leading_widths,
                trailing_widths: &trailing_widths,
                overflow_width: overflow_size.width as f32,
                title_intrinsic_width: title_size.width as f32,
                center_title: true,
                rtl: ivars.rtl.get(),
            });

            if let Some((back_btn, _)) = &ivars.back {
                if let (Some(span), Some(sz)) = (placed.back, back_size) {
                    let y = ((bar_h - sz.height) * 0.5).max(0.0);
                    back_btn.setHidden(false);
                    back_btn.setFrame(NSRect::new(
                        NSPoint::new(span.x as f64, y),
                        NSSize::new(span.width as f64, sz.height),
                    ));
                } else {
                    back_btn.setHidden(true);
                }
            }

            for ((btn, _), (span, sz)) in ivars
                .leading
                .iter()
                .zip(placed.leading.iter().zip(leading_sizes.iter()))
            {
                if let Some(span) = span {
                    let y = ((bar_h - sz.height) * 0.5).max(0.0);
                    btn.setHidden(false);
                    btn.setFrame(NSRect::new(
                        NSPoint::new(span.x as f64, y),
                        NSSize::new(span.width as f64, sz.height),
                    ));
                } else {
                    btn.setHidden(true);
                }
            }

            for ((btn, _), (span, sz)) in ivars
                .trailing
                .iter()
                .zip(placed.trailing.iter().zip(trailing_sizes.iter()))
            {
                if let Some(span) = span {
                    let y = ((bar_h - sz.height) * 0.5).max(0.0);
                    btn.setHidden(false);
                    btn.setFrame(NSRect::new(
                        NSPoint::new(span.x as f64, y),
                        NSSize::new(span.width as f64, sz.height),
                    ));
                } else {
                    btn.setHidden(true);
                }
            }

            let mut overflow_list = Vec::new();
            if placed.overflow_back
                && let Some((_, back_action)) = &ivars.back
            {
                overflow_list.push(back_action.clone());
            }
            for &idx in &placed.overflow_leading {
                overflow_list.push(ivars.leading[idx].1.clone());
            }
            for &idx in &placed.overflow_trailing {
                overflow_list.push(ivars.trailing[idx].1.clone());
            }
            *ivars.overflow_actions.borrow_mut() = overflow_list;

            if let Some(span) = placed.overflow {
                let y = ((bar_h - overflow_size.height) * 0.5).max(0.0);
                ivars.overflow_btn.setHidden(false);
                ivars.overflow_btn.setFrame(NSRect::new(
                    NSPoint::new(span.x as f64, y),
                    NSSize::new(span.width as f64, overflow_size.height),
                ));
            } else {
                ivars.overflow_btn.setHidden(true);
            }

            let title_y = ((bar_h - title_size.height) * 0.5).max(0.0);
            ivars.title.setHidden(placed.title.width <= 0.5);
            ivars.title.setFrame(NSRect::new(
                NSPoint::new(placed.title.x as f64, title_y),
                NSSize::new(placed.title.width as f64, title_size.height),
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
    page_slot: Rc<RefCell<Option<Weak<NavPageView>>>>,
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
        let page_slot = page_slot.clone();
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
            if let Some(page) = page_slot.borrow().as_ref().and_then(Weak::load) {
                page.setNeedsLayout(true);
            }
        });
    } else {
        let button_for_title = button.clone();
        let title = action.title.clone();
        let page_slot = page_slot.clone();
        route_ctx.create_effect(move |_, _| {
            button_for_title.setTitle(&NSString::from_str(&title.read()));
            button_for_title.sizeToFit();
            if let Some(page) = page_slot.borrow().as_ref().and_then(Weak::load) {
                page.setNeedsLayout(true);
            }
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

fn make_overflow_button(
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
    button.setBordered(false);
    button.setTitle(&NSString::from_str("⋯"));
    let ns_label = NSString::from_str("More actions");
    button.setAccessibilityLabel(Some(&ns_label));
    button.setToolTip(Some(&ns_label));
    button.sizeToFit();
    button.setHidden(true);

    let weak_btn = Weak::new(&*button);
    let target = ActionTarget::new(
        move |_| {
            let Some(btn) = weak_btn.load() else {
                return;
            };
            let actions = overflow_actions.borrow().clone();
            if actions.is_empty() {
                return;
            }
            let menu = NSMenu::new(mtm);
            menu.setAutoenablesItems(false);
            for action in actions {
                let title = action.resolved_accessibility_label();
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(&title),
                        Some(sel!(performAction:)),
                        &NSString::new(),
                    )
                };
                item.setEnabled(action.enabled.read());
                let item_target = ActionTarget::new(move |_| action.invoke(), mtm);
                unsafe {
                    item.setTarget(Some(item_target.as_object()));
                }
                ActionTarget::attach_to(item_target, &item);
                menu.addItem(&item);
            }
            let bounds = btn.bounds();
            let loc = NSPoint::new(0.0, bounds.size.height);
            menu.popUpMenuPositioningItem_atLocation_inView(None, loc, Some(&btn));
        },
        mtm,
    );
    unsafe {
        button.setTarget(Some(target.as_object()));
        button.setAction(Some(sel!(performAction:)));
    }
    ActionTarget::attach_to(target, &button);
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

                                let back = if depth > 0 {
                                    let state = state.clone();
                                    let back_action = NavBarAction::new("Back", move || {
                                        state.pop();
                                    });
                                    let btn = make_back_button(
                                        {
                                            let back_action = back_action.clone();
                                            move || back_action.invoke()
                                        },
                                        mtm,
                                    );
                                    bar.addSubview(&btn);
                                    Some((btn, back_action))
                                } else {
                                    None
                                };

                                let overflow_actions = Rc::new(RefCell::new(Vec::new()));
                                let overflow_btn =
                                    make_overflow_button(overflow_actions.clone(), mtm);
                                bar.addSubview(&overflow_btn);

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

                                bar.addSubview(&title_label);
                                bar.addSubview(&separator);

                                view.setTranslatesAutoresizingMaskIntoConstraints(true);

                                let page_slot: Rc<RefCell<Option<Weak<NavPageView>>>> =
                                    Rc::new(RefCell::new(None));
                                let mut leading_buttons = Vec::new();
                                for action in options.leading {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        action.clone(),
                                        page_slot.clone(),
                                        mtm,
                                    );
                                    bar.addSubview(&btn);
                                    leading_buttons.push((btn, action));
                                }
                                let mut trailing_buttons = Vec::new();
                                for action in options.trailing {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        action.clone(),
                                        page_slot.clone(),
                                        mtm,
                                    );
                                    bar.addSubview(&btn);
                                    trailing_buttons.push((btn, action));
                                }

                                let page = NavPageView::alloc(mtm).set_ivars(NavPageIvars {
                                    bar: bar.clone(),
                                    back: back.clone(),
                                    leading: leading_buttons,
                                    trailing: trailing_buttons,
                                    overflow_btn,
                                    overflow_actions,
                                    title: title_label.clone(),
                                    separator,
                                    content: view.clone(),
                                    rtl: Cell::new(false),
                                });
                                let page: Retained<NavPageView> =
                                    unsafe { msg_send![super(page), init] };
                                *page_slot.borrow_mut() = Some(Weak::new(&page));
                                page.addSubview(&bar);
                                page.addSubview(&view);

                                {
                                    let title_label = title_label.clone();
                                    let page_for_title = page.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        title_label
                                            .setStringValue(&NSString::from_str(&title.read()));
                                        page_for_title.setNeedsLayout(true);
                                    });
                                }

                                if let Some(direction) = route_ctx.use_context(&LAYOUT_DIRECTION) {
                                    let page_for_dir = page.clone();
                                    let back_for_dir = back.as_ref().map(|(b, _)| b.clone());
                                    route_ctx.create_effect(move |_, _| {
                                        let is_rtl = direction.read() == LayoutDirection::Rtl;
                                        page_for_dir.ivars().rtl.set(is_rtl);
                                        if let Some(back_btn) = &back_for_dir {
                                            back_btn.setTitle(&NSString::from_str(if is_rtl {
                                                "Back ›"
                                            } else {
                                                "‹ Back"
                                            }));
                                            back_btn.sizeToFit();
                                        }
                                        page_for_dir.setNeedsLayout(true);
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
