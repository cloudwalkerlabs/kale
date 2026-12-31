use crate::Prop;
use crate::widgets::{
    COLOR_SCHEME, CONTENT_BOUNDS, ColorScheme, CommonWindow, ContentBounds, InputEvent, Key,
    KeyModifiers, KeyShortcut, Modifier, NativeView, NativeViewRegistry, Point, PointerButton,
    PointerPhase, SHORTCUT_REGISTRY, ShortcutRegistry,
};
use glib::object::Cast;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use kale_core::{BoxedComponent, Component, ComponentId, SetupContext, Signal};
use std::cell::RefCell;
use std::rc::Rc;

pub type Window = CommonWindow<gtk4::Widget>;

impl crate::widgets::DesktopWindow for Window {}

#[cfg(target_os = "linux")]
impl crate::widgets::WindowIconSupport for Window {
    fn supports_window_icon() -> bool {
        gtk4::gdk::Display::default().is_some_and(|display| display.is::<gdk4_x11::X11Display>())
    }
}

pub static PROP_TITLE: Prop<Window, gtk4::ApplicationWindow, String> =
    Prop::new(|w, title| w.set_title(Some(&title)));

mod viewport_imp {
    use crate::widgets::ContentBounds;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;
    use gtk4::{Orientation, Widget, glib};
    use kale_core::StoredSignal;
    use std::cell::{Cell, OnceCell};

    #[derive(Default)]
    pub struct KaleViewportHost {
        pub content_bounds: OnceCell<StoredSignal<ContentBounds>>,
        pub pending_bounds: Cell<Option<ContentBounds>>,
        pub alive: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KaleViewportHost {
        const NAME: &'static str = "KaleViewportHost";
        type Type = super::KaleViewportHost;
        type ParentType = Widget;
    }

    impl ObjectImpl for KaleViewportHost {
        fn dispose(&self) {
            self.alive.set(false);
            self.pending_bounds.set(None);
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for KaleViewportHost {
        fn request_mode(&self) -> gtk4::SizeRequestMode {
            self.obj()
                .first_child()
                .map(|child| child.request_mode())
                .unwrap_or(gtk4::SizeRequestMode::ConstantSize)
        }

        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.obj()
                .first_child()
                .map(|child| child.measure(orientation, for_size))
                .unwrap_or((0, 0, -1, -1))
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = self.obj().first_child() {
                child.allocate(width, height, baseline, None);
            }
            let bounds = ContentBounds::sanitized(width as f32, height as f32);
            if self.alive.get()
                && bounds.width > 0.0
                && bounds.height > 0.0
                && self.pending_bounds.replace(Some(bounds)).is_none()
            {
                let weak = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    let Some(host) = weak.upgrade() else {
                        return;
                    };
                    let imp = host.imp();
                    if imp.alive.get()
                        && let Some(bounds) = imp.pending_bounds.take()
                        && let Some(signal) = imp.content_bounds.get()
                    {
                        signal.update_if_changes(bounds);
                    }
                });
            }
        }
    }
}

glib::wrapper! {
    pub struct KaleViewportHost(ObjectSubclass<viewport_imp::KaleViewportHost>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl KaleViewportHost {
    fn new() -> Self {
        let host: Self = glib::Object::new();
        host.set_hexpand(true);
        host.set_vexpand(true);
        host
    }

    fn set_child(&self, child: Option<&gtk4::Widget>) {
        if let Some(existing) = self.first_child() {
            if child == Some(&existing) {
                return;
            }
            existing.unparent();
        }
        if let Some(child) = child {
            child.set_parent(self);
        }
    }

    fn provide_content_bounds(&self, ctx: &SetupContext, initial: ContentBounds) {
        let signal = ctx.provide_context(&CONTENT_BOUNDS, initial);
        let imp = self.imp();
        let _ = imp.content_bounds.set(signal);
        imp.alive.set(true);
        let host = self.clone();
        ctx.on_cleanup(move || {
            let imp = host.imp();
            imp.alive.set(false);
            imp.pending_bounds.set(None);
        });
    }
}

struct WindowViewRegistry(KaleViewportHost);

impl NativeViewRegistry<gtk4::Widget> for WindowViewRegistry {
    fn update_view(&self, _component_id: ComponentId, view: gtk4::Widget, _modifier: Modifier) {
        self.0.set_child(Some(&view));
    }

    fn clear_view(&self, _component_id: ComponentId, view: gtk4::Widget) {
        if self.0.first_child().as_ref() == Some(&view) {
            self.0.set_child(None);
        }
    }
}

/// Mounts a navigation screen or tab page in its own GTK viewport host so
/// [`CONTENT_BOUNDS`] reflects the page's allocated size.
pub(super) fn mount_page(ctx: &mut SetupContext, content: BoxedComponent) {
    NativeView::from_parts(
        |_| KaleViewportHost::new(),
        |host: KaleViewportHost| host.upcast(),
        |_, _| {},
        Modifier::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |host, ctx| {
        let inherited = ctx
            .use_context(&CONTENT_BOUNDS)
            .map(|signal| signal.read())
            .unwrap_or_default();
        host.provide_content_bounds(ctx, inherited);
        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(host)) as Rc<dyn NativeViewRegistry<_>>,
        );
        ctx.boxed_child(content);
    })
    .setup_in_component(ctx);
}

// GtkSettings belongs to the display. Restore the most recent remaining
// override when a window closes or returns to the system preference.
fn update_display_scheme(window: ComponentId, scheme: Option<ColorScheme>) {
    thread_local! {
        static OVERRIDES: RefCell<Vec<(ComponentId, ColorScheme)>> = const { RefCell::new(Vec::new()) };
    }
    let change = OVERRIDES.with_borrow_mut(|overrides| {
        let previous = overrides.last().map(|(_, scheme)| *scheme);
        overrides.retain(|(owner, _)| *owner != window);
        if let Some(scheme) = scheme {
            overrides.push((window, scheme));
        }
        let current = overrides.last().map(|(_, scheme)| *scheme);
        (current != previous).then_some(current)
    });
    if let Some(scheme) = change {
        apply_gtk_color_scheme_override(scheme);
    }
}

fn apply_gtk_color_scheme_override(scheme: Option<ColorScheme>) {
    let Some(settings) = gtk4::Settings::default() else {
        return;
    };
    // GTK 4.20+ prefers `gtk-interface-color-scheme` (`GtkInterfaceColorScheme`)
    // over `gtk-application-prefer-dark-theme`.
    if let Some(pspec) = settings.find_property("gtk-interface-color-scheme")
        && let Some(enum_class) = glib::EnumClass::with_type(pspec.value_type())
    {
        match scheme {
            None => settings.reset_property("gtk-interface-color-scheme"),
            Some(ColorScheme::Dark) => {
                if let Some(val) = enum_class.to_value_by_nick("dark") {
                    settings.set_property_from_value("gtk-interface-color-scheme", &val);
                }
            }
            Some(ColorScheme::Light) => {
                if let Some(val) = enum_class.to_value_by_nick("light") {
                    settings.set_property_from_value("gtk-interface-color-scheme", &val);
                }
            }
        }
        return;
    }
    match scheme {
        None => {
            settings.reset_property("gtk-application-prefer-dark-theme");
            settings.reset_property("gtk-theme-name");
        }
        Some(ColorScheme::Dark) => {
            settings.reset_property("gtk-theme-name");
            settings.set_gtk_application_prefer_dark_theme(true);
        }
        Some(ColorScheme::Light) => {
            settings.set_gtk_application_prefer_dark_theme(false);
            if let Some(theme) = settings.gtk_theme_name() {
                let lower = theme.to_ascii_lowercase();
                if lower.ends_with("-dark") {
                    let base = &theme[..theme.len() - 5];
                    if !base.is_empty() {
                        settings.set_gtk_theme_name(Some(base));
                    }
                }
            }
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok()
            .map(|raw| raw.split('.').next().unwrap_or("en-US").replace('_', "-"))
            .filter(|s| !s.is_empty() && s != "C" && s != "POSIX")
            .unwrap_or_else(|| "en-US".to_string());
        let direction = if gtk4::Widget::default_direction() == gtk4::TextDirection::Rtl {
            crate::widgets::LayoutDirection::Rtl
        } else {
            crate::widgets::LayoutDirection::from_locale(&locale)
        };
        ctx.provide_context(&crate::widgets::LOCALE, locale);
        let direction = ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, direction);
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_close_request,
            mut desktop,
            on_input,
            color_scheme_override,
            ..
        } = *self;

        if let Some(scheme_override) = color_scheme_override {
            let scheme_override: Rc<dyn Signal<Value = Option<ColorScheme>>> =
                Rc::from(scheme_override);
            let host_scheme = ctx.use_context(&COLOR_SCHEME);
            let override_for_scheme = scheme_override.clone();
            ctx.set_context(&COLOR_SCHEME, move || {
                override_for_scheme.read().unwrap_or_else(|| {
                    host_scheme
                        .as_ref()
                        .map(Signal::read)
                        .unwrap_or(ColorScheme::Light)
                })
            });
            let window = ctx.component_id();
            ctx.create_effect(move |_, _| {
                update_display_scheme(window, scheme_override.read());
            });
            ctx.on_cleanup(move || update_display_scheme(window, None));
        }

        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::platform::Gtk>::new(
            toast,
        ));

        let app_window = NativeView::from_parts(
            move |_ctx| {
                let app = gtk4::gio::Application::default()
                    .and_then(|a| a.downcast::<gtk4::Application>().ok())
                    .expect("Window must be set up inside gtk::Application::activate");
                let window = gtk4::ApplicationWindow::new(&app);
                window.set_default_size(initial_width as i32, initial_height as i32);
                window
            },
            |w| w.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TITLE, title)
        .setup_in_component(ctx);
        let changed = app_window.connect_direction_changed(move |window, _| {
            direction.update_if_changes(match window.direction() {
                gtk4::TextDirection::Rtl => crate::widgets::LayoutDirection::Rtl,
                _ => crate::widgets::LayoutDirection::Ltr,
            });
        });
        ctx.on_cleanup({
            let window = app_window.clone();
            move || window.disconnect(changed)
        });
        let close = app_window.connect_close_request(move |window| {
            if let Some(handler) = &on_close_request
                && !handler()
            {
                return glib::Propagation::Stop;
            }
            if window
                .application()
                .is_some_and(|app| app.windows().len() <= 1)
                && !super::tray::has_keep_alive()
            {
                crate::gtk::stop_app();
            }
            glib::Propagation::Proceed
        });

        let shell = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let menu_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        menu_slot.set_visible(false);
        let host = KaleViewportHost::new();
        desktop.bind_min_size(ctx, {
            let host = host.clone();
            move |size| {
                let dim = |v: f32| if v > 0.0 { v.ceil() as i32 } else { -1 };
                host.set_size_request(dim(size.width), dim(size.height));
            }
        });
        shell.append(&menu_slot);
        shell.append(&host);
        app_window.set_child(Some(&shell));
        let menu_host = super::menu_bar::GtkWindowMenuHost::new(app_window.clone(), menu_slot);
        super::menu_bar::register_window_host(&menu_host);
        ctx.set_static_context(&super::menu_bar::WINDOW_MENU_HOST, menu_host);
        if let Some(handler) = on_input {
            let controller = gtk4::EventControllerLegacy::new();
            controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
            let window = app_window.clone();
            let content_host = host.clone();
            controller.connect_event(move |_, event| {
                if let Some(input) = input_event(&window, &content_host, event) {
                    handler(input);
                }
                glib::Propagation::Proceed
            });
            app_window.add_controller(controller.clone());
            let window = app_window.clone();
            ctx.on_cleanup(move || {
                if window.application().is_some() {
                    window.remove_controller(&controller);
                }
            });
        }
        host.provide_content_bounds(ctx, ContentBounds::sanitized(initial_width, initial_height));

        let shortcuts = Rc::new(ShortcutRegistry::new());
        ctx.set_static_context(&SHORTCUT_REGISTRY, shortcuts.clone());
        let key_controller = gtk4::EventControllerKey::new();
        // Give scoped handlers first refusal before GTK dispatches menu accelerators.
        key_controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key_controller.connect_key_pressed(move |controller, keyval, _, state| {
            let Some(shortcut) = shortcut_from_gdk(keyval, state) else {
                return glib::Propagation::Proceed;
            };
            let text_input_focused = controller
                .widget()
                .and_then(|widget| widget.downcast::<gtk4::ApplicationWindow>().ok())
                .and_then(|window| gtk4::prelude::GtkWindowExt::focus(&window))
                .is_some_and(|widget| {
                    widget.is::<gtk4::TextView>() || widget.is::<gtk4::Editable>()
                });
            if shortcuts.dispatch(shortcut, text_input_focused) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        app_window.add_controller(key_controller);

        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(host)) as Rc<dyn NativeViewRegistry<_>>,
        );

        ctx.boxed_child(child);

        app_window.present();
        if let Some(report) = desktop.bind_focus(ctx, {
            let window = app_window.clone();
            move || {
                if window.application().is_some() {
                    window.present();
                }
            }
        }) {
            report(app_window.is_active());
            let token =
                app_window.connect_is_active_notify(move |window| report(window.is_active()));
            let window = app_window.clone();
            ctx.on_cleanup(move || {
                if window.application().is_some() {
                    window.disconnect(token);
                }
            });
        }
        #[cfg(target_os = "linux")]
        desktop.bind_icon(ctx, {
            let window = app_window.clone();
            move |icon| set_x11_icon(&window, icon.as_ref())
        });
        ctx.on_cleanup({
            let window = app_window.clone();
            move || {
                // A native close may already have destroyed the window (which
                // detaches it from its GtkApplication and clears signal handlers).
                // App-driven disposal must bypass the user veto.
                if window.application().is_some() {
                    window.disconnect(close);
                    window.destroy();
                }
            }
        });

        #[cfg(debug_assertions)]
        maybe_schedule_screenshot(&app_window);
    }
}

#[cfg(target_os = "linux")]
fn set_x11_icon(window: &gtk4::ApplicationWindow, icon: Option<&crate::widgets::WindowIcon>) {
    use gdk4_x11::{X11Display, X11Surface};
    use std::os::raw::c_ulong;
    use x11::xlib;

    let Some(surface) = window.surface().and_downcast::<X11Surface>() else {
        return;
    };
    let Ok(display) = surface.display().downcast::<X11Display>() else {
        return;
    };
    // Xlib expects an array of native longs even for a format-32 property.
    // The first two CARDINALs are width and height, followed by straight ARGB.
    unsafe {
        let connection = display.xdisplay();
        let atom = xlib::XInternAtom(connection, c"_NET_WM_ICON".as_ptr(), 0);
        if atom == 0 {
            return;
        }
        if let Some(icon) = icon {
            let mut data = Vec::with_capacity(2 + icon.pixels.len() / 4);
            data.extend([c_ulong::from(icon.width), c_ulong::from(icon.height)]);
            data.extend(
                icon.pixels
                    .chunks_exact(4)
                    .map(|px| c_ulong::from(u32::from_be_bytes([px[3], px[0], px[1], px[2]]))),
            );
            let Ok(len) = i32::try_from(data.len()) else {
                return;
            };
            xlib::XChangeProperty(
                connection,
                surface.xid(),
                atom,
                xlib::XA_CARDINAL,
                32,
                xlib::PropModeReplace,
                data.as_ptr().cast(),
                len,
            );
        } else {
            xlib::XDeleteProperty(connection, surface.xid(), atom);
        }
        xlib::XFlush(connection);
    }
}

fn scroll_delta(
    direction: gtk4::gdk::ScrollDirection,
    deltas: impl FnOnce() -> (f64, f64),
) -> Option<Point> {
    use gtk4::gdk::ScrollDirection;
    let delta = match direction {
        ScrollDirection::Smooth => {
            let (x, y) = deltas();
            Point::new(x as f32, y as f32)
        }
        ScrollDirection::Up => Point::new(0.0, -1.0),
        ScrollDirection::Down => Point::new(0.0, 1.0),
        ScrollDirection::Left => Point::new(-1.0, 0.0),
        ScrollDirection::Right => Point::new(1.0, 0.0),
        _ => return None,
    };
    (delta.x != 0.0 || delta.y != 0.0).then_some(delta)
}

fn input_event(
    window: &gtk4::ApplicationWindow,
    host: &KaleViewportHost,
    event: &gtk4::gdk::Event,
) -> Option<InputEvent> {
    use gtk4::gdk::{ButtonEvent, EventType, KeyEvent, ModifierType, ScrollEvent};
    let kind = event.event_type();
    if let Some(key) = event.downcast_ref::<KeyEvent>() {
        let state = event.modifier_state();
        return Some(InputEvent::Key {
            key: shortcut_from_gdk(key.keyval(), state).map(|shortcut| shortcut.key),
            code: key.keycode(),
            modifiers: KeyModifiers {
                primary: state.contains(ModifierType::CONTROL_MASK),
                shift: state.contains(ModifierType::SHIFT_MASK),
                alt: state.contains(ModifierType::ALT_MASK),
            },
            pressed: kind == EventType::KeyPress,
        });
    }
    if let Some(scroll) = event.downcast_ref::<ScrollEvent>() {
        return scroll_delta(scroll.direction(), || scroll.deltas())
            .map(|delta| InputEvent::Scroll { delta });
    }
    let phase = match kind {
        EventType::ButtonPress | EventType::TouchBegin => PointerPhase::Down,
        EventType::MotionNotify | EventType::TouchUpdate => PointerPhase::Move,
        EventType::ButtonRelease | EventType::TouchEnd => PointerPhase::Up,
        EventType::TouchCancel => PointerPhase::Cancel,
        _ => return None,
    };
    let (sx, sy) = event.position()?;
    let (tx, ty) = window.surface_transform();
    let window_point = gtk4::graphene::Point::new((sx - tx) as f32, (sy - ty) as f32);
    let point = window
        .compute_point(host, &window_point)
        .unwrap_or(window_point);
    let button = event
        .downcast_ref::<ButtonEvent>()
        .map(|button| match button.button() {
            1 => PointerButton::Primary,
            2 => PointerButton::Middle,
            3 => PointerButton::Secondary,
            _ => PointerButton::Other,
        });
    Some(InputEvent::Pointer {
        phase,
        position: Point::new(point.x(), point.y()),
        // GDK returns a nullable, borrowed sequence. The boxed wrapper
        // copies it, losing the identity shared by events in a touch.
        id: unsafe { gtk4::gdk::ffi::gdk_event_get_event_sequence(event.as_ptr()) as usize },
        button,
    })
}

fn shortcut_from_gdk(
    keyval: gtk4::gdk::Key,
    state: gtk4::gdk::ModifierType,
) -> Option<KeyShortcut> {
    use gtk4::gdk::{Key as GdkKey, ModifierType};
    let primary = state.contains(ModifierType::CONTROL_MASK);
    let alt = state.contains(ModifierType::ALT_MASK);
    let mut shift = state.contains(ModifierType::SHIFT_MASK);
    let key = match keyval {
        GdkKey::Escape => Key::Escape,
        GdkKey::Return | GdkKey::KP_Enter => Key::Enter,
        GdkKey::BackSpace => Key::Backspace,
        GdkKey::Delete | GdkKey::KP_Delete => Key::Delete,
        GdkKey::Tab | GdkKey::ISO_Left_Tab => Key::Tab,
        GdkKey::Up | GdkKey::KP_Up => Key::Up,
        GdkKey::Down | GdkKey::KP_Down => Key::Down,
        GdkKey::Left | GdkKey::KP_Left => Key::Left,
        GdkKey::Right | GdkKey::KP_Right => Key::Right,
        GdkKey::Home | GdkKey::KP_Home => Key::Home,
        GdkKey::End | GdkKey::KP_End => Key::End,
        GdkKey::Page_Up | GdkKey::KP_Page_Up => Key::PageUp,
        GdkKey::Page_Down | GdkKey::KP_Page_Down => Key::PageDown,
        GdkKey::F1 => Key::F(1),
        GdkKey::F2 => Key::F(2),
        GdkKey::F3 => Key::F(3),
        GdkKey::F4 => Key::F(4),
        GdkKey::F5 => Key::F(5),
        GdkKey::F6 => Key::F(6),
        GdkKey::F7 => Key::F(7),
        GdkKey::F8 => Key::F(8),
        GdkKey::F9 => Key::F(9),
        GdkKey::F10 => Key::F(10),
        GdkKey::F11 => Key::F(11),
        GdkKey::F12 => Key::F(12),
        GdkKey::KP_Divide => {
            shift = false;
            Key::Char('/')
        }
        other => {
            let ch = other.to_unicode()?;
            if !ch.is_ascii() || ch.is_ascii_control() {
                return None;
            }
            if !ch.is_ascii_alphabetic() && !primary && !alt {
                shift = false;
            }
            Key::char(ch)
        }
    };
    Some(KeyShortcut::new(
        key,
        KeyModifiers {
            primary,
            shift,
            alt,
        },
    ))
}

#[cfg(debug_assertions)]
fn maybe_schedule_screenshot(window: &gtk4::ApplicationWindow) {
    use gtk4::prelude::{GskRendererExt, PaintableExt, SnapshotExt, TextureExt, WidgetExt};

    let Ok(path) = std::env::var("KALE_GTK_SCREENSHOT") else {
        return;
    };
    let window = window.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
        let width = window.width().max(1);
        let height = window.height().max(1);
        let paintable = gtk4::WidgetPaintable::new(Some(&window));
        let snapshot = gtk4::Snapshot::new();
        paintable.snapshot(&snapshot, width as f64, height as f64);
        if let Some(node) = snapshot.to_node() {
            let renderer = gtk4::gsk::CairoRenderer::new();
            if renderer.realize(None::<&gtk4::gdk::Surface>).is_ok() {
                let rect = gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
                let texture = renderer.render_texture(&node, Some(&rect));
                let _ = texture.save_to_png(&path);
                renderer.unrealize();
            }
        }
        crate::gtk::stop_app();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_delta_handles_discrete_and_smooth_directions() {
        use gtk4::gdk::ScrollDirection;

        let unreachable_deltas = || -> (f64, f64) {
            panic!("deltas() must not be called for discrete scroll events");
        };
        assert_eq!(
            scroll_delta(ScrollDirection::Up, unreachable_deltas),
            Some(Point::new(0.0, -1.0))
        );
        assert_eq!(
            scroll_delta(ScrollDirection::Down, unreachable_deltas),
            Some(Point::new(0.0, 1.0))
        );
        assert_eq!(
            scroll_delta(ScrollDirection::Left, unreachable_deltas),
            Some(Point::new(-1.0, 0.0))
        );
        assert_eq!(
            scroll_delta(ScrollDirection::Right, unreachable_deltas),
            Some(Point::new(1.0, 0.0))
        );
        assert_eq!(
            scroll_delta(ScrollDirection::Smooth, || (1.5, -2.5)),
            Some(Point::new(1.5, -2.5))
        );
        assert_eq!(scroll_delta(ScrollDirection::Smooth, || (0.0, 0.0)), None);
    }
}
