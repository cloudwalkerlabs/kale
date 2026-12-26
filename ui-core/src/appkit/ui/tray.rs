use crate::widgets::{
    COLOR_SCHEME, ColorScheme, DockVisibility, SystemTray, SystemTrayPlatform, TrayEvent,
    TrayEventHandlers, TrayIcon, TrayScrollOrientation, button_icon_size,
};
use block2::RcBlock;
use kale_core::{SetupContext, Signal};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBitmapFormat, NSBitmapImageRep,
    NSDeviceRGBColorSpace, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSImage,
    NSMenu, NSMenuDelegate, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TRAY_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static KEEP_ALIVE_COUNT: Cell<usize> = const { Cell::new(0) };
    static OPEN_WINDOW_COUNT: Cell<usize> = const { Cell::new(0) };
    static DOCK_POLICIES: RefCell<Vec<(u64, DockVisibility)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn has_keep_alive() -> bool {
    KEEP_ALIVE_COUNT.with(|c| c.get() > 0)
}

pub(super) fn on_window_count_changed(open_windows: usize) {
    OPEN_WINDOW_COUNT.with(|c| c.set(open_windows));
    if let Some(mtm) = MainThreadMarker::new() {
        sync_activation_policy(mtm, open_windows > 0);
    }
}

fn desired_activation_policy() -> NSApplicationActivationPolicy {
    let windows = OPEN_WINDOW_COUNT.with(|c| c.get());
    DOCK_POLICIES.with(|policies| {
        let policies = policies.borrow();
        if policies.iter().any(|(_, p)| *p == DockVisibility::Never) {
            return NSApplicationActivationPolicy::Accessory;
        }
        if policies
            .iter()
            .any(|(_, p)| *p == DockVisibility::WhenWindowOpen)
        {
            return if windows > 0 {
                NSApplicationActivationPolicy::Regular
            } else {
                NSApplicationActivationPolicy::Accessory
            };
        }
        NSApplicationActivationPolicy::Regular
    })
}

fn sync_activation_policy(mtm: MainThreadMarker, activate_on_regular: bool) {
    let app = NSApplication::sharedApplication(mtm);
    let desired = desired_activation_policy();
    if app.activationPolicy() != desired {
        app.setActivationPolicy(desired);
        if activate_on_regular && desired == NSApplicationActivationPolicy::Regular {
            app.activate();
        }
    }
}

struct TrayMenuDelegateState {
    handlers: TrayEventHandlers,
    detach_on_close: Option<Retained<NSStatusItem>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleTrayMenuDelegate"]
    #[ivars = TrayMenuDelegateState]
    struct KaleTrayMenuDelegate;

    unsafe impl NSObjectProtocol for KaleTrayMenuDelegate {}

    unsafe impl NSMenuDelegate for KaleTrayMenuDelegate {
        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, _: &NSMenu) {
            self.ivars().handlers.dispatch(TrayEvent::MenuOpening);
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, _: &NSMenu) {
            if let Some(status_item) = &self.ivars().detach_on_close {
                status_item.setMenu(None);
            }
            self.ivars().handlers.dispatch(TrayEvent::MenuClosed);
        }
    }
);

impl KaleTrayMenuDelegate {
    fn new(
        mtm: MainThreadMarker,
        handlers: TrayEventHandlers,
        detach_on_close: Option<Retained<NSStatusItem>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TrayMenuDelegateState {
            handlers,
            detach_on_close,
        });
        unsafe { msg_send![super(this), init] }
    }
}

struct TrayButtonTargetState {
    status_item: Retained<NSStatusItem>,
    menu: Option<Retained<NSMenu>>,
    opens_menu_on_left_click: bool,
    handlers: TrayEventHandlers,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleTrayButtonTarget"]
    #[ivars = TrayButtonTargetState]
    struct KaleTrayButtonTarget;

    unsafe impl NSObjectProtocol for KaleTrayButtonTarget {}

    impl KaleTrayButtonTarget {
        #[unsafe(method(trayAction:))]
        fn tray_action(&self, _: Option<&AnyObject>) {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let event = NSApplication::sharedApplication(mtm).currentEvent();
            let event_type = event.as_ref().map(|e| e.r#type());
            let ctrl_click = event.as_ref().is_some_and(|e| {
                e.modifierFlags().contains(NSEventModifierFlags::Control)
                    && matches!(e.r#type(), NSEventType::LeftMouseUp | NSEventType::LeftMouseDown)
            });

            if matches!(event_type, Some(NSEventType::RightMouseUp | NSEventType::RightMouseDown))
                || ctrl_click
            {
                self.ivars().handlers.dispatch(TrayEvent::SecondaryClick);
                self.popup_menu(mtm);
                return;
            }

            if matches!(event_type, Some(NSEventType::OtherMouseUp | NSEventType::OtherMouseDown)) {
                self.ivars().handlers.dispatch(TrayEvent::MiddleClick);
                return;
            }

            let click_count = event.as_ref().map_or(1, |e| e.clickCount());
            if click_count >= 2 {
                self.ivars().handlers.dispatch(TrayEvent::DoubleClick);
                return;
            }

            self.ivars().handlers.dispatch(TrayEvent::Click);
            if self.ivars().opens_menu_on_left_click {
                self.popup_menu(mtm);
            }
        }
    }
);

impl KaleTrayButtonTarget {
    fn new(
        mtm: MainThreadMarker,
        status_item: Retained<NSStatusItem>,
        menu: Option<Retained<NSMenu>>,
        opens_menu_on_left_click: bool,
        handlers: TrayEventHandlers,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TrayButtonTargetState {
            status_item,
            menu,
            opens_menu_on_left_click,
            handlers,
        });
        unsafe { msg_send![super(this), init] }
    }

    fn popup_menu(&self, mtm: MainThreadMarker) {
        let Some(menu) = &self.ivars().menu else {
            return;
        };
        self.ivars().status_item.setMenu(Some(menu));
        if let Some(button) = self.ivars().status_item.button(mtm) {
            unsafe { button.performClick(None) };
        }
    }
}

fn ns_image_from_rgba(width: u32, height: u32, pixels: &[u8]) -> Option<Retained<NSImage>> {
    let w = width as isize;
    let h = height as isize;
    if w <= 0 || h <= 0 || pixels.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w,
            h,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::AlphaNonpremultiplied,
            w * 4,
            32,
        )
    }?;
    let dst = rep.bitmapData();
    if dst.is_null() {
        return None;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), dst, pixels.len());
    }
    let target = 18.0_f64;
    let scale = target / (width.max(height) as f64);
    let size = NSSize::new(
        ((width as f64) * scale).max(1.0),
        ((height as f64) * scale).max(1.0),
    );
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&rep);
    image.setTemplate(false);
    Some(image)
}

fn ns_image_for_tray_icon(icon: TrayIcon, scheme: ColorScheme) -> Option<Retained<NSImage>> {
    match icon {
        TrayIcon::Template(asset) => {
            let img = super::image_view::load_vector_image(asset, ColorScheme::Light)?;
            let (w, h) = button_icon_size(asset, 18.0);
            img.setSize(NSSize::new(w as f64, h as f64));
            img.setTemplate(true);
            Some(img)
        }
        TrayIcon::Vector(asset) => {
            let img = super::image_view::load_vector_image(asset, scheme)?;
            let (w, h) = button_icon_size(asset, 18.0);
            img.setSize(NSSize::new(w as f64, h as f64));
            img.setTemplate(false);
            Some(img)
        }
        TrayIcon::Rgba {
            width,
            height,
            pixels,
        } => ns_image_from_rgba(width, height, &pixels),
        TrayIcon::None => None,
    }
}

impl SystemTrayPlatform for super::platform::AppKit {
    fn mount_system_tray(ctx: &mut SetupContext, tray: SystemTray<Self>) {
        let mtm = MainThreadMarker::new().expect("SystemTray must mount on the main thread");
        let spec = tray.into_spec();
        let opens_menu_on_left_click = spec.opens_menu_on_left_click();
        let tray_id = NEXT_TRAY_ID.fetch_add(1, Ordering::Relaxed);

        if spec.keep_alive {
            KEEP_ALIVE_COUNT.with(|c| c.set(c.get() + 1));
        }

        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(id) = &spec.id {
            status_item.setAutosaveName(Some(&NSString::from_str(id)));
        }

        // Reactive Dock visibility policy.
        DOCK_POLICIES.with(|policies| {
            policies
                .borrow_mut()
                .push((tray_id, DockVisibility::Always));
        });
        {
            let dock_sig = spec.dock_visibility.clone();
            ctx.create_effect(move |_, _| {
                let policy = dock_sig.read();
                DOCK_POLICIES.with(|policies| {
                    let mut policies = policies.borrow_mut();
                    if let Some((_, slot)) = policies.iter_mut().find(|(id, _)| *id == tray_id) {
                        *slot = policy;
                    }
                });
                if let Some(mtm) = MainThreadMarker::new() {
                    sync_activation_policy(mtm, false);
                }
            });
        }

        // Reactive icon.
        {
            let status_for_icon = status_item.clone();
            let icon_sig = spec.icon.clone();
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let icon = icon_sig.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                if let Some(mtm) = MainThreadMarker::new()
                    && let Some(button) = status_for_icon.button(mtm)
                {
                    let image = ns_image_for_tray_icon(icon, scheme);
                    button.setImage(image.as_deref());
                }
            });
        }

        // Reactive title.
        if let Some(title_sig) = spec.title.clone() {
            let status_for_title = status_item.clone();
            ctx.create_effect(move |_, _| {
                let text = title_sig.read();
                if let Some(mtm) = MainThreadMarker::new()
                    && let Some(button) = status_for_title.button(mtm)
                {
                    button.setTitle(&NSString::from_str(&text));
                }
            });
        }

        // Reactive tooltip.
        if let Some(tooltip_sig) = spec.tooltip.clone() {
            let status_for_tip = status_item.clone();
            ctx.create_effect(move |_, _| {
                let tip = tooltip_sig.read();
                if let Some(mtm) = MainThreadMarker::new()
                    && let Some(button) = status_for_tip.button(mtm)
                {
                    let ns = NSString::from_str(&tip);
                    button.setToolTip(if tip.is_empty() { None } else { Some(&ns) });
                }
            });
        }

        // Reactive visibility.
        {
            let status_for_vis = status_item.clone();
            let visible_sig = spec.visible.clone();
            ctx.create_effect(move |_, _| {
                status_for_vis.setVisible(visible_sig.read());
            });
        }

        // Menu + button interaction wiring.
        let use_direct_menu = opens_menu_on_left_click && !spec.handlers.has_custom_interaction();
        let mut retained_menu_handles: Option<Rc<RefCell<super::menu_bar::RetainedHandles>>> = None;
        let mut retained_menu_delegate: Option<Retained<KaleTrayMenuDelegate>> = None;
        let mut retained_menu: Option<Retained<NSMenu>> = None;

        if let Some(entries) = spec.menu_entries {
            let (ns_menu, handles) = super::menu_bar::build_tray_ns_menu(ctx, mtm, entries);
            let detach = if use_direct_menu {
                None
            } else {
                Some(status_item.clone())
            };
            let delegate = KaleTrayMenuDelegate::new(mtm, spec.handlers.clone(), detach);
            ns_menu.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            if use_direct_menu {
                status_item.setMenu(Some(&ns_menu));
            }
            retained_menu = Some(ns_menu);
            retained_menu_handles = Some(handles);
            retained_menu_delegate = Some(delegate);
        }

        let mut retained_target: Option<Retained<KaleTrayButtonTarget>> = None;
        if !use_direct_menu && let Some(button) = status_item.button(mtm) {
            let target = KaleTrayButtonTarget::new(
                mtm,
                status_item.clone(),
                retained_menu.clone(),
                opens_menu_on_left_click,
                spec.handlers.clone(),
            );
            unsafe {
                button.setTarget(Some(&target));
                button.setAction(Some(sel!(trayAction:)));
                let _ = button.sendActionOn(
                    NSEventMask::LeftMouseUp
                        | NSEventMask::RightMouseUp
                        | NSEventMask::OtherMouseUp,
                );
            }
            retained_target = Some(target);
        }

        // Optional scroll monitor over the status bar button's window.
        let scroll_monitor =
            if spec.handlers.on_scroll.is_some() || spec.handlers.on_event.is_some() {
                let status_for_scroll = status_item.clone();
                let handlers = spec.handlers.clone();
                let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
                    let ev = unsafe { event.as_ref() };
                    if let Some(mtm) = MainThreadMarker::new()
                        && let Some(button) = status_for_scroll.button(mtm)
                        && let Some(btn_window) = button.window()
                        && let Some(ev_window) = ev.window(mtm)
                        && Retained::as_ptr(&btn_window) == Retained::as_ptr(&ev_window)
                    {
                        let dy = ev.scrollingDeltaY();
                        let dx = ev.scrollingDeltaX();
                        let (delta, orientation) = if dy.abs() >= dx.abs() {
                            (dy.round() as i32, TrayScrollOrientation::Vertical)
                        } else {
                            (dx.round() as i32, TrayScrollOrientation::Horizontal)
                        };
                        if delta != 0 {
                            handlers.dispatch(TrayEvent::Scroll { delta, orientation });
                        }
                    }
                    event.as_ptr()
                });
                unsafe {
                    NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                        NSEventMask::ScrollWheel,
                        &block,
                    )
                }
            } else {
                None
            };

        let keep_alive = spec.keep_alive;
        ctx.on_cleanup(move || {
            if let Some(monitor) = scroll_monitor {
                unsafe { NSEvent::removeMonitor(&monitor) };
            }
            if let Some(menu) = &retained_menu {
                menu.setDelegate(None);
            }
            if let Some(mtm) = MainThreadMarker::new()
                && let Some(button) = status_item.button(mtm)
            {
                unsafe {
                    button.setTarget(None);
                    button.setAction(None);
                }
            }
            status_item.setMenu(None);
            NSStatusBar::systemStatusBar().removeStatusItem(&status_item);
            drop(retained_target);
            drop(retained_menu_delegate);
            drop(retained_menu_handles);
            drop(retained_menu);

            DOCK_POLICIES.with(|policies| {
                policies.borrow_mut().retain(|(id, _)| *id != tray_id);
            });
            if keep_alive {
                KEEP_ALIVE_COUNT.with(|c| c.set(c.get().saturating_sub(1)));
            }
            if let Some(mtm) = MainThreadMarker::new() {
                sync_activation_policy(mtm, false);
            }
        });
    }

    fn quit_app() {
        crate::appkit::stop_app();
    }
}
