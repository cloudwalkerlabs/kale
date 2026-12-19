use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView, MenuItem,
    MenuItemRole, NativeView, Sheet, SheetPlatform, ToastHost, ToastPlatform, bind_sheet,
    row_content,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSTimer};
use objc2_ui_kit::{
    NSLayoutConstraint, UIAction, UIAdaptivePresentationControllerDelegate, UIAlertAction,
    UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIButton, UIButtonType, UIColor,
    UIContextMenuConfiguration, UIContextMenuInteraction, UIContextMenuInteractionDelegate,
    UIControlEvents, UIControlState, UIFont, UILabel, UIMenu, UIMenuElement,
    UIMenuElementAttributes, UIModalPresentationStyle, UINavigationController,
    UIPresentationController, UITabBarController, UIView, UIViewController, UIWindow,
    UIWindowScene,
};
use speck_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

fn key_window(scene: &UIWindowScene) -> Option<Retained<UIWindow>> {
    let windows = scene.windows();
    windows
        .iter()
        .find(|w| w.isKeyWindow())
        .or_else(|| windows.firstObject())
}

/// The view of the deepest selected tab / top navigation page, whose safe area
/// excludes tab and navigation bars, so toasts sit above them.
fn innermost_view(window: &UIWindow) -> Option<Retained<UIView>> {
    let mut current = window.rootViewController()?;
    loop {
        if let Some(presented) = current.presentedViewController() {
            current = presented;
        } else if let Some(tabs) = current.downcast_ref::<UITabBarController>() {
            match unsafe { tabs.selectedViewController() } {
                Some(next) => current = next,
                None => break,
            }
        } else if let Some(nav) = current.downcast_ref::<UINavigationController>() {
            match nav.topViewController() {
                Some(next) => current = next,
                None => break,
            }
        } else if let Some(child) = current.childViewControllers().lastObject() {
            current = child;
        } else {
            break;
        }
    }
    current.view()
}

fn top_view_controller(scene: &UIWindowScene) -> Option<Retained<UIViewController>> {
    let window = key_window(scene)?;
    let mut current = window.rootViewController()?;
    while let Some(presented) = current.presentedViewController() {
        current = presented;
    }
    Some(current)
}

impl AlertPlatform for super::platform::UIKit {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let scene = super::window_scene(ctx);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<Retained<UIAlertController>>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(controller) = active.borrow_mut().take() {
                    controller.dismissViewControllerAnimated_completion(true, None);
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let controller = UIAlertController::alertControllerWithTitle_message_preferredStyle(
                    Some(&NSString::from_str(&title.read())),
                    Some(&NSString::from_str(&message.read())),
                    UIAlertControllerStyle::Alert,
                    mtm,
                );
                for action in actions.iter() {
                    let style = match action.role {
                        AlertActionRole::Default => UIAlertActionStyle::Default,
                        AlertActionRole::Cancel => UIAlertActionStyle::Cancel,
                        AlertActionRole::Destructive => UIAlertActionStyle::Destructive,
                    };
                    let open_cb = open.clone();
                    let active_cb = active.clone();
                    let on_press = action.on_press.clone();
                    let handler = RcBlock::new(move |_action: NonNull<UIAlertAction>| {
                        let _ = active_cb.borrow_mut().take();
                        open_cb.update_if_changes(false);
                        on_press();
                    });
                    let ui_action = UIAlertAction::actionWithTitle_style_handler(
                        Some(&NSString::from_str(&action.title)),
                        style,
                        Some(&handler),
                        mtm,
                    );
                    controller.addAction(&ui_action);
                }
                if let Some(presenter) = top_view_controller(&scene) {
                    *active.borrow_mut() = Some(controller.clone());
                    presenter.presentViewController_animated_completion(&controller, true, None);
                }
            } else if !should_open && is_open {
                if let Some(controller) = active.borrow_mut().take() {
                    controller.dismissViewControllerAnimated_completion(true, None);
                }
            }
        });
    }
}

struct SheetDismissState {
    on_dismiss: Rc<dyn Fn()>,
    dismissed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpeckUIKitSheetDelegate"]
    #[ivars = SheetDismissState]
    struct SheetDelegate;

    unsafe impl NSObjectProtocol for SheetDelegate {}

    unsafe impl UIAdaptivePresentationControllerDelegate for SheetDelegate {
        #[unsafe(method(presentationControllerDidDismiss:))]
        fn did_dismiss(&self, _: &UIPresentationController) {
            if !self.ivars().dismissed.replace(true) {
                (self.ivars().on_dismiss)();
            }
        }
    }
);

struct UIKitSheetHandle {
    controller: Retained<UIViewController>,
    delegate: Retained<SheetDelegate>,
}

impl SheetPlatform for super::platform::UIKit {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let scene = super::window_scene(ctx);
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let controller = UIViewController::new(mtm);
                controller.setView(Some(&view));
                controller.setModalPresentationStyle(UIModalPresentationStyle::PageSheet);
                let delegate = SheetDelegate::alloc(mtm).set_ivars(SheetDismissState {
                    on_dismiss: on_native_dismiss,
                    dismissed: Cell::new(false),
                });
                let delegate: Retained<SheetDelegate> = unsafe { msg_send![super(delegate), init] };
                if let Some(presentation) = controller.presentationController() {
                    unsafe {
                        presentation.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                    }
                }
                if let Some(presenter) = top_view_controller(&scene) {
                    presenter.presentViewController_animated_completion(&controller, true, None);
                }
                UIKitSheetHandle {
                    controller,
                    delegate,
                }
            },
            |handle| {
                handle.delegate.ivars().dismissed.set(true);
                if let Some(presentation) = handle.controller.presentationController() {
                    unsafe { presentation.setDelegate(None) };
                }
                handle
                    .controller
                    .dismissViewControllerAnimated_completion(true, None);
                drop(handle.delegate);
            },
        );
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpeckUIKitContextMenuDelegate"]
    #[ivars = Rc<Vec<MenuItem>>]
    struct ContextMenuDelegate;

    unsafe impl NSObjectProtocol for ContextMenuDelegate {}

    unsafe impl UIContextMenuInteractionDelegate for ContextMenuDelegate {
        #[unsafe(method_id(contextMenuInteraction:configurationForMenuAtLocation:))]
        fn configuration_for_menu(
            &self,
            _: &UIContextMenuInteraction,
            _: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
            let mtm = MainThreadMarker::from(self);
            let items = self.ivars().clone();
            let action_provider = RcBlock::new(
                move |_suggested: NonNull<NSArray<UIMenuElement>>| -> *mut UIMenu {
                    let actions: Vec<Retained<UIMenuElement>> = items
                        .iter()
                        .map(|item| {
                            let on_press = item.on_press.clone();
                            let handler = RcBlock::new(move |_action: NonNull<UIAction>| {
                                on_press();
                            });
                            let action = unsafe {
                                UIAction::actionWithTitle_image_identifier_handler(
                                    &NSString::from_str(&item.title),
                                    None,
                                    None,
                                    RcBlock::as_ptr(&handler),
                                    mtm,
                                )
                            };
                            if item.role == MenuItemRole::Destructive {
                                action.setAttributes(UIMenuElementAttributes::Destructive);
                            }
                            action.into_super()
                        })
                        .collect();
                    let menu = UIMenu::menuWithChildren(&NSArray::from_retained_slice(&actions), mtm);
                    Retained::autorelease_return(menu)
                },
            );
            Some(unsafe {
                UIContextMenuConfiguration::configurationWithIdentifier_previewProvider_actionProvider(
                    None,
                    std::ptr::null_mut(),
                    RcBlock::as_ptr(&action_provider),
                    mtm,
                )
            })
        }
    }
);

impl ContextMenuPlatform for super::platform::UIKit {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = Rc::new(menu.items);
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
                let delegate = ContextMenuDelegate::alloc(mtm).set_ivars(items);
                let delegate: Retained<ContextMenuDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                let interaction = UIContextMenuInteraction::initWithDelegate(
                    mtm.alloc(),
                    ProtocolObject::from_ref(&*delegate),
                );
                view.addInteraction(ProtocolObject::from_ref(&*interaction));
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        view.removeInteraction(ProtocolObject::from_ref(&*interaction));
                        drop(delegate);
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

struct UIKitToastHandle {
    view: Retained<UIView>,
    timer: Option<Retained<NSTimer>>,
    _action_target: Option<Retained<ActionTarget>>,
}

impl UIKitToastHandle {
    fn dismiss(mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        self.view.removeFromSuperview();
    }
}

impl ToastPlatform for super::platform::UIKit {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let scene = super::window_scene(ctx);
        let controller = host.controller().clone();
        let current = controller.current();
        let active: Rc<RefCell<Option<UIKitToastHandle>>> = Rc::new(RefCell::new(None));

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
            let Some(window) = key_window(&scene) else {
                return;
            };

            let toast_id = item.id;
            let container = UIView::new(mtm);
            container.setBackgroundColor(Some(&UIColor::colorWithWhite_alpha(0.12, 0.94)));
            container.layer().setCornerRadius(10.0);
            container.setTranslatesAutoresizingMaskIntoConstraints(false);

            let label = UILabel::new(mtm);
            label.setText(Some(&NSString::from_str(&item.toast.message)));
            unsafe {
                label.setTextColor(Some(&UIColor::whiteColor()));
                label.setFont(Some(&UIFont::systemFontOfSize(14.0)));
            }
            label.setNumberOfLines(0);
            label.setTranslatesAutoresizingMaskIntoConstraints(false);
            container.addSubview(&label);

            let mut constraints = vec![
                label
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&container.leadingAnchor(), 16.0),
                label
                    .topAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&container.topAnchor(), 12.0),
                container
                    .bottomAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&label.bottomAnchor(), 12.0),
                label
                    .centerYAnchor()
                    .constraintEqualToAnchor(&container.centerYAnchor()),
            ];

            let action_target = if let Some(action) = item.toast.action {
                let controller_cb = controller.clone();
                let target = ActionTarget::new(
                    move |_| {
                        controller_cb.trigger_action(toast_id);
                    },
                    mtm,
                );
                let button = UIButton::buttonWithType(UIButtonType::System, mtm);
                button.setTitle_forState(
                    Some(&NSString::from_str(&action.label)),
                    UIControlState::Normal,
                );
                unsafe {
                    button.setTintColor(Some(&UIColor::systemBlueColor()));
                    button.addTarget_action_forControlEvents(
                        Some(&target),
                        sel!(action:),
                        UIControlEvents::TouchUpInside,
                    );
                }
                button.setTranslatesAutoresizingMaskIntoConstraints(false);
                container.addSubview(&button);

                constraints.push(
                    button
                        .leadingAnchor()
                        .constraintEqualToAnchor_constant(&label.trailingAnchor(), 16.0),
                );
                constraints.push(
                    container
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&button.trailingAnchor(), 16.0),
                );
                constraints.push(
                    button
                        .centerYAnchor()
                        .constraintEqualToAnchor(&container.centerYAnchor()),
                );
                Some(target)
            } else {
                constraints.push(
                    container
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&label.trailingAnchor(), 16.0),
                );
                None
            };

            window.addSubview(&container);
            let anchor_view =
                innermost_view(&window).unwrap_or_else(|| window.clone().into_super());
            let safe = anchor_view.safeAreaLayoutGuide();
            constraints.push(
                container
                    .centerXAnchor()
                    .constraintEqualToAnchor(&safe.centerXAnchor()),
            );
            constraints.push(
                safe.bottomAnchor()
                    .constraintEqualToAnchor_constant(&container.bottomAnchor(), 16.0),
            );
            constraints.push(
                container
                    .leadingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&safe.leadingAnchor(), 16.0),
            );
            constraints.push(
                safe.trailingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(
                        &container.trailingAnchor(),
                        16.0,
                    ),
            );
            let ns_constraints = NSArray::from_retained_slice(&constraints);
            NSLayoutConstraint::activateConstraints(&ns_constraints, mtm);

            let secs = item.toast.duration.as_duration().as_secs_f64().max(0.05);
            let controller_timer = controller.clone();
            let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
                controller_timer.complete(toast_id);
            });
            let timer = unsafe {
                NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &block)
            };

            *active.borrow_mut() = Some(UIKitToastHandle {
                view: container,
                timer: Some(timer),
                _action_target: action_target,
            });
        });
    }
}
