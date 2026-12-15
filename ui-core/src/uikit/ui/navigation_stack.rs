use super::controller_host::ControllerHost;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{NativeView, NavBarAction, NavigationPlatform, NavigationStack, bind_routes};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIBarButtonItem, UIBarButtonItemStyle, UIImage, UIImageRenderingMode,
    UINavigationController, UINavigationControllerDelegate, UIRectEdge, UIViewController,
};
use reactive_core::{SetupContext, Signal};
use std::cell::RefCell;
use std::rc::Rc;

type DidShow = Box<dyn Fn(usize)>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveNavigationDelegate"]
    #[ivars = DidShow]
    struct NavigationDelegate;

    unsafe impl NSObjectProtocol for NavigationDelegate {}

    unsafe impl UINavigationControllerDelegate for NavigationDelegate {
        #[unsafe(method(navigationController:didShowViewController:animated:))]
        fn did_show(&self, nav: &UINavigationController, _: &UIViewController, _: bool) {
            (self.ivars())(nav.viewControllers().count());
        }
    }
);

fn build_bar_button(
    route_ctx: &SetupContext,
    action: NavBarAction,
    mtm: MainThreadMarker,
) -> Retained<UIBarButtonItem> {
    let target = ActionTarget::new(
        {
            let action = action.clone();
            move |_| action.invoke()
        },
        mtm,
    );
    let item = unsafe {
        UIBarButtonItem::initWithTitle_style_target_action(
            UIBarButtonItem::alloc(mtm),
            None,
            UIBarButtonItemStyle::Plain,
            Some(target.as_object()),
            Some(sel!(performAction:)),
        )
    };
    ActionTarget::attach_to(target, &item);

    if let Some(icon) = action.icon.clone() {
        let item_for_icon = item.clone();
        let title_fallback = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            let asset = icon.read();
            let name = NSString::from_str(asset.name);
            if let Some(img) = UIImage::imageNamed(&name) {
                let templated = img.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate);
                item_for_icon.setImage(Some(&templated));
                item_for_icon.setTitle(None);
            } else {
                item_for_icon.setImage(None);
                item_for_icon.setTitle(Some(&NSString::from_str(&title_fallback.read())));
            }
        });
    } else {
        let item_for_title = item.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            item_for_title.setTitle(Some(&NSString::from_str(&title.read())));
        });
    }

    {
        let item_for_enabled = item.clone();
        let enabled = action.enabled.clone();
        route_ctx.create_effect(move |_, _| {
            item_for_enabled.setEnabled(enabled.read());
        });
    }

    {
        let item_for_a11y = item.clone();
        let action_for_a11y = action.clone();
        route_ctx.create_effect(move |_, _| {
            let label = action_for_a11y.resolved_accessibility_label();
            item_for_a11y.setAccessibilityLabel(Some(&NSString::from_str(&label)), mtm);
        });
    }

    item
}

impl NavigationPlatform for super::platform::UIKit {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let edge_to_edge = navigation.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let nav = UINavigationController::new(mtm);
                let host = ControllerHost::new(nav.clone().into_super(), mtm);

                let displayed = Rc::new(RefCell::new(Vec::<Rc<R>>::new()));
                let state = navigation.state.clone();
                let delegate = NavigationDelegate::alloc(mtm).set_ivars(Box::new({
                    let displayed = displayed.clone();
                    move |visible_count| {
                        // didShow occurs after a committed transition. A cancelled
                        // edge swipe leaves the native stack at its full depth.
                        state.finish_native_pop(&displayed.borrow(), visible_count);
                    }
                }));
                let delegate: Retained<NavigationDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                unsafe {
                    nav.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                }
                ctx.on_cleanup({
                    let host = host.clone();
                    let nav = nav.clone();
                    move || {
                        unsafe {
                            nav.setDelegate(None);
                        }
                        host.detach_controller();
                        drop(delegate);
                    }
                });

                bind_routes(
                    ctx,
                    navigation,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    move |route_ctx, _route, _depth, options, view| {
                        let controller = UIViewController::new(mtm);
                        {
                            let controller_for_title = controller.clone();
                            let title = options.title.clone();
                            route_ctx.create_effect(move |_, _| {
                                controller_for_title
                                    .setTitle(Some(&NSString::from_str(&title.read())));
                            });
                        }
                        let nav_item = controller.navigationItem();
                        if !options.leading.is_empty() {
                            let items: Vec<_> = options
                                .leading
                                .into_iter()
                                .map(|action| build_bar_button(route_ctx, action, mtm))
                                .collect();
                            nav_item.setLeftItemsSupplementBackButton(true);
                            nav_item
                                .setLeftBarButtonItems(Some(&NSArray::from_retained_slice(&items)));
                        }
                        if !options.trailing.is_empty() {
                            // UIKit lays out rightBarButtonItems from trailing edge inward,
                            // so reverse to preserve declared left-to-right order.
                            let items: Vec<_> = options
                                .trailing
                                .into_iter()
                                .rev()
                                .map(|action| build_bar_button(route_ctx, action, mtm))
                                .collect();
                            nav_item.setRightBarButtonItems(Some(&NSArray::from_retained_slice(
                                &items,
                            )));
                        }
                        controller.setEdgesForExtendedLayout(if edge_to_edge {
                            UIRectEdge::all()
                        } else {
                            UIRectEdge::empty()
                        });
                        controller.setView(Some(&view));
                        controller
                    },
                    move |pages, _| {
                        *displayed.borrow_mut() =
                            pages.iter().map(|(route, _)| route.clone()).collect();
                        let controllers = pages
                            .iter()
                            .map(|(_, page)| page.clone())
                            .collect::<Vec<_>>();
                        let current = nav.viewControllers();
                        let same = current.count() == controllers.len()
                            && current
                                .iter()
                                .zip(&controllers)
                                .all(|(left, right)| &left == right);
                        if !same {
                            nav.setViewControllers_animated(
                                &NSArray::from_retained_slice(&controllers),
                                false,
                            );
                        }
                    },
                );
                host
            },
            |view| view.into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
