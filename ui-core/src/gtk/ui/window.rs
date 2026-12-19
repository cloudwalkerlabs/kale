use crate::Prop;
use crate::widgets::{
    CONTENT_BOUNDS, CommonWindow, ContentBounds, Key, KeyModifiers, KeyShortcut, Modifier,
    NativeView, NativeViewRegistry, SHORTCUT_REGISTRY, ShortcutRegistry,
};
use glib::object::Cast;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use speck_core::{BoxedComponent, Component, ComponentId, SetupContext};
use std::rc::Rc;

pub type Window = CommonWindow<gtk4::Widget>;

pub static PROP_TITLE: Prop<Window, gtk4::ApplicationWindow, String> =
    Prop::new(|w, title| w.set_title(Some(&title)));

mod viewport_imp {
    use crate::widgets::ContentBounds;
    use gtk4::prelude::*;
    use gtk4::subclass::prelude::*;
    use gtk4::{Orientation, Widget, glib};
    use speck_core::StoredSignal;
    use std::cell::{Cell, OnceCell};

    #[derive(Default)]
    pub struct SpeckViewportHost {
        pub content_bounds: OnceCell<StoredSignal<ContentBounds>>,
        pub pending_bounds: Cell<Option<ContentBounds>>,
        pub alive: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SpeckViewportHost {
        const NAME: &'static str = "SpeckViewportHost";
        type Type = super::SpeckViewportHost;
        type ParentType = Widget;
    }

    impl ObjectImpl for SpeckViewportHost {
        fn dispose(&self) {
            self.alive.set(false);
            self.pending_bounds.set(None);
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for SpeckViewportHost {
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
    pub struct SpeckViewportHost(ObjectSubclass<viewport_imp::SpeckViewportHost>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl SpeckViewportHost {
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

struct WindowViewRegistry(SpeckViewportHost);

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
        |_| SpeckViewportHost::new(),
        |host: SpeckViewportHost| host.upcast(),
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

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::platform::Gtk>::new(
            toast,
        ));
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
        ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, direction);
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_close_request,
            ..
        } = *self;

        let app_window = NativeView::from_parts(
            move |ctx| {
                let app = gtk4::gio::Application::default()
                    .and_then(|a| a.downcast::<gtk4::Application>().ok())
                    .expect("Window must be set up inside gtk::Application::activate");
                let window = gtk4::ApplicationWindow::new(&app);
                window.set_default_size(initial_width as i32, initial_height as i32);
                let app_for_close = app.clone();
                window.connect_close_request(move |_| {
                    if let Some(handler) = &on_close_request
                        && !handler()
                    {
                        return glib::Propagation::Stop;
                    }
                    if app_for_close.windows().len() <= 1 {
                        crate::gtk::stop_app();
                    }
                    glib::Propagation::Proceed
                });
                ctx.on_cleanup({
                    let window = window.clone();
                    move || window.close()
                });
                window.present();
                window
            },
            |w| w.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TITLE, title)
        .setup_in_component(ctx);

        let host = SpeckViewportHost::new();
        app_window.set_child(Some(&host));
        host.provide_content_bounds(ctx, ContentBounds::sanitized(initial_width, initial_height));

        let shortcuts = Rc::new(ShortcutRegistry::new());
        ctx.set_static_context(&SHORTCUT_REGISTRY, shortcuts.clone());
        let key_controller = gtk4::EventControllerKey::new();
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

        #[cfg(debug_assertions)]
        maybe_schedule_screenshot(&app_window);
    }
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
        GdkKey::Tab | GdkKey::ISO_Left_Tab => Key::Tab,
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

    let Ok(path) = std::env::var("SPECK_GTK_SCREENSHOT") else {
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
