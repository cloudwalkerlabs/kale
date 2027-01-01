mod inter_app;
mod notifications;
mod ui;
pub use gtk4;
pub use ui::window::{MountContainer, MountedView, mount_view};
pub use ui::*;

use crate::widgets::{APP_LIFECYCLE, AppLifecycle, COLOR_SCHEME, ColorScheme};
use gtk4::glib;
use gtk4::prelude::*;
use kale_core::{ReactiveScope, SetupContext, StoredSignal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Wake, Waker};

struct UiState {
    scope: ReactiveScope,
    ticking: Cell<bool>,
    tick_again: Cell<bool>,
}

pub(crate) struct AppState {
    ui: Mutex<Option<glib::thread_guard::ThreadGuard<Rc<UiState>>>>,
    tick_scheduled: AtomicBool,
    disposed: AtomicBool,
}

impl AppState {
    pub(crate) fn new(scope: ReactiveScope) -> Arc<Self> {
        Arc::new(Self {
            ui: Mutex::new(Some(glib::thread_guard::ThreadGuard::new(Rc::new(
                UiState {
                    scope,
                    ticking: Cell::new(false),
                    tick_again: Cell::new(false),
                },
            )))),
            tick_scheduled: AtomicBool::new(false),
            disposed: AtomicBool::new(false),
        })
    }

    pub(crate) fn tick(self: &Arc<Self>) {
        self.tick_scheduled.store(false, Ordering::Release);
        self.tick_now();
    }

    pub(crate) fn tick_now(self: &Arc<Self>) {
        let state = self
            .ui
            .lock()
            .unwrap()
            .as_ref()
            .map(|guard| guard.get_ref().clone());
        let Some(ui) = state else {
            return;
        };
        // Nested main loops may consume an idle wake while this scope is ticking.
        // Defer that wake until the outer tick finishes, independently per pane.
        if ui.ticking.replace(true) {
            ui.tick_again.set(true);
            return;
        }
        struct Reset<'a>(&'a UiState);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.ticking.set(false);
            }
        }
        let _reset = Reset(&ui);
        let waker = Waker::from(self.clone());
        ui.scope.tick(&mut Context::from_waker(&waker));
        if ui.tick_again.replace(false) {
            self.wake_by_ref();
        }
    }

    /// Marks this scheduler as disposed and extracts the [`ReactiveScope`] on
    /// the GTK main thread. Future wakes become no-ops and any already-queued
    /// idle callback exits immediately without touching the scope.
    pub(crate) fn shutdown(&self) -> Option<ReactiveScope> {
        self.disposed.store(true, Ordering::Release);
        self.ui
            .lock()
            .unwrap()
            .take()
            .map(|guard| guard.into_inner().scope.clone())
    }
}

impl Wake for AppState {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.disposed.load(Ordering::Acquire) {
            return;
        }
        if !self.tick_scheduled.swap(true, Ordering::AcqRel) {
            let state = self.clone();
            glib::idle_add_once(move || state.tick());
        }
    }
}

fn update_lifecycle(app: &gtk4::Application, lifecycle: &StoredSignal<AppLifecycle>) {
    let windows = app.windows();
    let value = if windows.iter().any(|window| window.is_active()) {
        AppLifecycle::Active
    } else if windows.iter().any(|window| window.is_visible()) {
        AppLifecycle::Inactive
    } else {
        AppLifecycle::Background
    };
    lifecycle.update_if_changes(value);
}

pub(crate) fn provide_color_scheme(ctx: &SetupContext) {
    fn current(settings: &gtk4::Settings) -> ColorScheme {
        if settings
            .find_property("gtk-interface-color-scheme")
            .is_some()
        {
            let value = settings.property_value("gtk-interface-color-scheme");
            if let Some((_, scheme)) = glib::EnumValue::from_value(&value) {
                match scheme.nick() {
                    "dark" => return ColorScheme::Dark,
                    "light" => return ColorScheme::Light,
                    _ => {}
                }
            }
        }
        if settings.is_gtk_application_prefer_dark_theme()
            || settings
                .gtk_theme_name()
                .is_some_and(|theme| theme.to_ascii_lowercase().ends_with("dark"))
        {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        }
    }

    let Some(settings) = gtk4::Settings::default() else {
        ctx.provide_context(&COLOR_SCHEME, ColorScheme::Light);
        return;
    };
    let scheme = ctx.provide_context(&COLOR_SCHEME, current(&settings));
    let changed = move |settings: &gtk4::Settings| scheme.update_if_changes(current(settings));
    let scheme_property = "gtk-interface-color-scheme";
    let interface = settings.find_property(scheme_property).map(|_| {
        let changed = changed.clone();
        settings.connect_notify_local(Some(scheme_property), move |settings, _| changed(settings))
    });
    let variant = settings.connect_gtk_application_prefer_dark_theme_notify(changed.clone());
    let theme = settings.connect_gtk_theme_name_notify(changed);
    ctx.on_cleanup(move || {
        if let Some(interface) = interface {
            settings.disconnect(interface);
        }
        settings.disconnect(variant);
        settings.disconnect(theme);
    });
}

/// Start the GTK application with the default application ID. See
/// [`run_app_with_id`].
pub fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
    run_app_with_id("io.cloudwalkerlabs.kale.app", setup);
}

/// Start the GTK application. Initialises GTK, runs `setup` to build the
/// component tree inside the `activate` signal, then enters the GLib main loop.
/// Blocks until [`stop_app`] is called.
///
/// `application_id` is the reverse-DNS ID GTK uses for D-Bus registration and
/// single-instance handling.
pub fn run_app_with_id(application_id: &str, setup: impl FnOnce(&mut SetupContext) + 'static) {
    let app = gtk4::Application::builder()
        .application_id(application_id)
        .flags(gtk4::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let events = RefCell::new(Some(notifications::register(&app)));
    let activation_events = RefCell::new(Some(inter_app::register(&app)));
    let setup = RefCell::new(Some(Box::new(setup) as Box<dyn FnOnce(&mut SetupContext)>));
    let state = Rc::new(RefCell::new(None));
    let active_state = state.clone();

    app.connect_activate(move |app| {
        if let Some(setup_fn) = setup.borrow_mut().take() {
            let scope = ReactiveScope::default();
            let mut ctx = SetupContext::new_root(&scope);
            crate::notifications::Notifications::install(
                &ctx,
                notifications::Gtk(app.clone()),
                events.take().unwrap(),
            );
            crate::inter_app::ExternalApps::install(
                &ctx,
                inter_app::Gtk(app.clone()),
                activation_events.take().unwrap(),
            );
            provide_color_scheme(&ctx);
            let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
            let root = ctx.component_id();
            let on_window_added = lifecycle.clone();
            app.connect_window_added(move |_, window| {
                let lifecycle = on_window_added.clone();
                let window_changed = move |window: &gtk4::Window| {
                    if let Some(app) = window.application() {
                        update_lifecycle(&app, &lifecycle);
                    }
                };
                window.connect_is_active_notify(window_changed.clone());
                window.connect_visible_notify(window_changed);
            });
            app.connect_window_removed({
                let lifecycle = lifecycle.clone();
                move |app, _| update_lifecycle(app, &lifecycle)
            });
            let scheduler = AppState::new(scope.clone());
            active_state.replace(Some(scheduler.clone()));
            let shutdown_scheduler = scheduler.clone();
            app.connect_shutdown(move |_| {
                lifecycle.update_if_changes(AppLifecycle::Background);
                shutdown_scheduler.tick_now();
                scope.dispose_component(root);
                drop(shutdown_scheduler.shutdown());
            });
            setup_fn(&mut ctx);
            scheduler.wake();
        }
    });

    app.run();

    if let Some(scheduler) = state.borrow_mut().take() {
        drop(scheduler.shutdown());
    }
}

/// Stop the app, causing [`run_app`] to return.
pub fn stop_app() {
    use gtk4::gio::prelude::ApplicationExt;
    if let Some(app) = gtk4::gio::Application::default() {
        app.quit();
    }
}
