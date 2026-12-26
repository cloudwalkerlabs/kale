use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, ToastHost, ToastPlatform, bind_sheet, row_content,
};
use block2::RcBlock;
use kale_core::{SetupContext, Signal};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearanceCustomization, NSApplication,
    NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor, NSFont, NSLayoutConstraint, NSMenu,
    NSMenuItem, NSModalResponse, NSTextField, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn host_window(ctx: &SetupContext, mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    if let Some(window) = ctx.use_context(&super::window::HOST_WINDOW) {
        return Some(window.read());
    }
    let app = NSApplication::sharedApplication(mtm);
    app.keyWindow()
        .or_else(|| app.mainWindow())
        .or_else(|| app.windows().firstObject())
}

fn current_host_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    app.keyWindow()
        .or_else(|| app.mainWindow())
        .or_else(|| app.windows().firstObject())
}

fn apply_override_appearance(
    window: &NSWindow,
    override_scheme: Option<crate::widgets::ColorScheme>,
    parent: Option<&NSWindow>,
) {
    let appearance = override_scheme
        .and_then(crate::appkit::appearance::appearance_for_scheme)
        .or_else(|| parent.and_then(|p| p.appearance()));
    window.setAppearance(appearance.as_deref());
}

impl AlertPlatform for super::platform::AppKit {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let enclosing_window = host_window(ctx, mtm);
        let appearance_override = ctx.use_context(&crate::appkit::appearance::APPEARANCE_OVERRIDE);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<(Retained<NSWindow>, Retained<NSWindow>)>>> =
            Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some((parent, sheet)) = active.borrow_mut().take() {
                    parent.endSheet(&sheet);
                }
            }
        });

        if let Some(override_signal) = appearance_override.clone() {
            let active = active.clone();
            ctx.create_effect(move |_, _| {
                let overridden = override_signal.read();
                if let Some((_, sheet)) = active.borrow().as_ref() {
                    let appearance =
                        overridden.and_then(crate::appkit::appearance::appearance_for_scheme);
                    sheet.setAppearance(appearance.as_deref());
                }
            });
        }

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let ns_alert = NSAlert::new(mtm);
                ns_alert.setMessageText(&NSString::from_str(&title.read()));
                ns_alert.setInformativeText(&NSString::from_str(&message.read()));
                for action in actions.iter() {
                    let button = ns_alert.addButtonWithTitle(&NSString::from_str(&action.title));
                    if action.role == AlertActionRole::Destructive {
                        button.setHasDestructiveAction(true);
                    }
                }
                let open_cb = open.clone();
                let actions_cb = actions.clone();
                let active_cb = active.clone();
                let parent = enclosing_window
                    .clone()
                    .or_else(|| current_host_window(mtm));
                let overridden = appearance_override.as_ref().and_then(Signal::read);
                apply_override_appearance(&ns_alert.window(), overridden, parent.as_deref());
                if let Some(parent) = parent {
                    let sheet_window = ns_alert.window();
                    *active.borrow_mut() = Some((parent.clone(), sheet_window));
                    let block = RcBlock::new(move |response: NSModalResponse| {
                        let was_active = active_cb.borrow_mut().take().is_some();
                        if !was_active {
                            return;
                        }
                        open_cb.update_if_changes(false);
                        let index = response - NSAlertFirstButtonReturn;
                        if let Ok(index) = usize::try_from(index)
                            && let Some(action) = actions_cb.get(index)
                        {
                            (action.on_press)();
                        }
                    });
                    ns_alert.beginSheetModalForWindow_completionHandler(&parent, Some(&block));
                } else {
                    let response = ns_alert.runModal();
                    open_cb.update_if_changes(false);
                    let index = response - NSAlertFirstButtonReturn;
                    if let Ok(index) = usize::try_from(index)
                        && let Some(action) = actions_cb.get(index)
                    {
                        (action.on_press)();
                    }
                }
            } else if !should_open && is_open {
                if let Some((parent, sheet)) = active.borrow_mut().take() {
                    parent.endSheet(&sheet);
                }
            }
        });
    }
}

struct SheetDelegateState {
    on_dismiss: Rc<dyn Fn()>,
    dismissed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSheetWindowDelegate"]
    #[ivars = SheetDelegateState]
    struct SheetWindowDelegate;

    unsafe impl NSObjectProtocol for SheetWindowDelegate {}

    unsafe impl NSWindowDelegate for SheetWindowDelegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &AnyObject) {
            if !self.ivars().dismissed.replace(true) {
                (self.ivars().on_dismiss)();
            }
        }
    }
);

struct AppKitSheetHandle {
    parent: Option<Retained<NSWindow>>,
    window: Retained<NSWindow>,
    delegate: Retained<SheetWindowDelegate>,
}

impl SheetPlatform for super::platform::AppKit {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let enclosing_window = host_window(ctx, mtm);
        let appearance_override = ctx.use_context(&crate::appkit::appearance::APPEARANCE_OVERRIDE);
        let active_window: Rc<RefCell<Option<Retained<NSWindow>>>> = Rc::new(RefCell::new(None));
        if let Some(override_signal) = appearance_override.clone() {
            let active_window = active_window.clone();
            ctx.create_effect(move |_, _| {
                let overridden = override_signal.read();
                if let Some(window) = active_window.borrow().as_ref() {
                    let appearance =
                        overridden.and_then(crate::appkit::appearance::appearance_for_scheme);
                    window.setAppearance(appearance.as_deref());
                }
            });
        }
        let active_for_open = active_window.clone();
        let active_for_close = active_window;
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 280.0));
                let style = NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable;
                let window = unsafe {
                    NSWindow::initWithContentRect_styleMask_backing_defer(
                        mtm.alloc(),
                        rect,
                        style,
                        NSBackingStoreType::Buffered,
                        false,
                    )
                };
                view.setTranslatesAutoresizingMaskIntoConstraints(true);
                window.setContentView(Some(&view));
                let delegate = SheetWindowDelegate::alloc(mtm).set_ivars(SheetDelegateState {
                    on_dismiss: on_native_dismiss.clone(),
                    dismissed: Cell::new(false),
                });
                let delegate: Retained<SheetWindowDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                let parent = enclosing_window
                    .clone()
                    .or_else(|| current_host_window(mtm));
                let overridden = appearance_override.as_ref().and_then(Signal::read);
                apply_override_appearance(&window, overridden, parent.as_deref());
                *active_for_open.borrow_mut() = Some(window.clone());
                if let Some(parent) = &parent {
                    let delegate_cb = delegate.clone();
                    let active_cb = active_for_open.clone();
                    let block = RcBlock::new(move |_response: NSModalResponse| {
                        let _ = active_cb.borrow_mut().take();
                        if !delegate_cb.ivars().dismissed.replace(true) {
                            (delegate_cb.ivars().on_dismiss)();
                        }
                    });
                    parent.beginSheet_completionHandler(&window, Some(&block));
                } else {
                    window.center();
                    window.makeKeyAndOrderFront(None);
                }
                AppKitSheetHandle {
                    parent,
                    window,
                    delegate,
                }
            },
            move |handle| {
                let _ = active_for_close.borrow_mut().take();
                handle.delegate.ivars().dismissed.set(true);
                handle.window.setDelegate(None);
                if let Some(parent) = handle.parent {
                    parent.endSheet(&handle.window);
                }
                handle.window.orderOut(None);
                drop(handle.delegate);
            },
        );
    }
}

impl ContextMenuPlatform for super::platform::AppKit {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let ns_menu = NSMenu::new(mtm);
                let mut targets = Vec::with_capacity(items.len());
                for item in items {
                    let on_press = item.on_press;
                    let target = ActionTarget::new(move |_| on_press(), mtm);
                    let ns_item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &NSString::from_str(&item.title),
                            Some(sel!(action:)),
                            &NSString::from_str(""),
                        )
                    };
                    unsafe { ns_item.setTarget(Some(&target)) };
                    ns_menu.addItem(&ns_item);
                    targets.push(target);
                }
                unsafe { view.setMenu(Some(&ns_menu)) };
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        unsafe { view.setMenu(None) };
                        drop(ns_menu);
                        drop(targets);
                        drop(host);
                    }
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

struct AppKitToastHandle {
    view: Retained<NSBox>,
    timer: Option<Retained<NSTimer>>,
    _action_target: Option<Retained<ActionTarget>>,
}

impl AppKitToastHandle {
    fn dismiss(mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        self.view.removeFromSuperview();
    }
}

impl ToastPlatform for super::platform::AppKit {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let controller = host.controller().clone();
        let current = controller.current();
        let active: Rc<RefCell<Option<AppKitToastHandle>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.dismiss();
                }
            }
        });

        ctx.create_effect(move |_, _| {
            if let Some(prev) = active.borrow_mut().take() {
                prev.dismiss();
            }
            let Some(item) = current.read() else {
                return;
            };
            let Some(parent) = current_host_window(mtm).and_then(|w| w.contentView()) else {
                return;
            };

            let toast_id = item.id;
            let box_view = NSBox::new(mtm);
            box_view.setBoxType(NSBoxType::Custom);
            box_view.setBorderWidth(0.0);
            box_view.setCornerRadius(10.0);
            box_view.setFillColor(&NSColor::colorWithCalibratedWhite_alpha(0.12, 0.94));
            box_view.setContentViewMargins(NSSize::new(0.0, 0.0));
            box_view.setTranslatesAutoresizingMaskIntoConstraints(false);

            let content: Retained<NSView> = match box_view.contentView() {
                Some(c) => c,
                None => return,
            };

            let label = NSTextField::labelWithString(&NSString::from_str(&item.toast.message), mtm);
            label.setTextColor(Some(&NSColor::whiteColor()));
            label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            label.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(&label);

            let mut constraints = vec![
                label
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), 16.0),
                label
                    .centerYAnchor()
                    .constraintEqualToAnchor(&content.centerYAnchor()),
                label
                    .topAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&content.topAnchor(), 10.0),
                content
                    .bottomAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&label.bottomAnchor(), 10.0),
            ];

            let action_target = if let Some(action) = item.toast.action {
                let controller_cb = controller.clone();
                let target = ActionTarget::new(
                    move |_| {
                        controller_cb.trigger_action(toast_id);
                    },
                    mtm,
                );
                let button = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::from_str(&action.label),
                        Some(&target),
                        Some(sel!(action:)),
                        mtm,
                    )
                };
                button.setBordered(false);
                button.setContentTintColor(Some(&NSColor::systemBlueColor()));
                button.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
                button.setTranslatesAutoresizingMaskIntoConstraints(false);
                content.addSubview(&button);

                constraints.push(
                    button
                        .leadingAnchor()
                        .constraintEqualToAnchor_constant(&label.trailingAnchor(), 16.0),
                );
                constraints.push(
                    content
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&button.trailingAnchor(), 14.0),
                );
                constraints.push(
                    button
                        .centerYAnchor()
                        .constraintEqualToAnchor(&content.centerYAnchor()),
                );
                Some(target)
            } else {
                constraints.push(
                    content
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&label.trailingAnchor(), 16.0),
                );
                None
            };

            parent.addSubview(&box_view);
            constraints.push(
                box_view
                    .centerXAnchor()
                    .constraintEqualToAnchor(&parent.centerXAnchor()),
            );
            constraints.push(
                parent
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&box_view.bottomAnchor(), 24.0),
            );
            constraints.push(
                box_view
                    .leadingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&parent.leadingAnchor(), 24.0),
            );
            constraints.push(
                parent
                    .trailingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(
                        &box_view.trailingAnchor(),
                        24.0,
                    ),
            );
            let ns_constraints = NSArray::from_retained_slice(&constraints);
            NSLayoutConstraint::activateConstraints(&ns_constraints);

            let secs = item.toast.duration.as_duration().as_secs_f64().max(0.05);
            let controller_timer = controller.clone();
            let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
                controller_timer.complete(toast_id);
            });
            let timer = unsafe {
                NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &block)
            };

            *active.borrow_mut() = Some(AppKitToastHandle {
                view: box_view,
                timer: Some(timer),
                _action_target: action_target,
            });
        });
    }
}
