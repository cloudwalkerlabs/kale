//! Activity lifecycle and the tick loop.
//!
//! Ticks are driven by the main thread's `ALooper`, the native counterpart of
//! `Handler`/`MessageQueue`. A pipe registered on the looper acts as the wake
//! signal: wakers may fire from any thread and only write one byte, so waking
//! never touches the JVM.

use super::bindings::{KaleActivity, KaleDialogs};
use super::java::{self, JavaObject};
use super::ui::{ACTIVITY, ContentFrame, TICK_WAKER, window::install_registry};
use crate::android_back::BackDispatch;
use crate::widgets::{AppLifecycle, COLOR_SCHEME, ColorScheme, HostLifecycle, MobileLifecycle};
use jni::objects::{JClassLoader, JObject, JString};
use jni::refs::{Auto, IntoAuto, Weak as JniWeak};
use jni::sys::{JNI_ERR, JNI_VERSION_1_6, jboolean, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM};
use kale_core::{ComponentId, ReactiveScope, SetupContext, StoredSignal};
use std::cell::{OnceCell, RefCell};
use std::ffi::{CString, c_char, c_int, c_void};
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::AsRawFd;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Wake, Waker};

#[repr(C)]
struct ALooper {
    _private: [u8; 0],
}

type ALooperCallback = unsafe extern "C" fn(fd: c_int, events: c_int, data: *mut c_void) -> c_int;

const ALOOPER_POLL_CALLBACK: c_int = -2;
const ALOOPER_EVENT_INPUT: c_int = 1;
const ANDROID_LOG_ERROR: c_int = 6;

#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_forThread() -> *mut ALooper;
    fn ALooper_acquire(looper: *mut ALooper);
    fn ALooper_release(looper: *mut ALooper);
    fn ALooper_addFd(
        looper: *mut ALooper,
        fd: c_int,
        ident: c_int,
        events: c_int,
        callback: Option<ALooperCallback>,
        data: *mut c_void,
    ) -> c_int;
    fn ALooper_removeFd(looper: *mut ALooper, fd: c_int) -> c_int;
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

type Setup = fn(&mut SetupContext);
static SETUP: OnceLock<(Setup, Setup)> = OnceLock::new();

/// Wake signal shared with every [`Waker`] handed out by the tick loop.
///
/// Both pipe ends live here so a waker outliving the activity writes into an
/// unread pipe instead of a closed one (which would raise `SIGPIPE`).
struct TickSignal {
    scheduled: AtomicBool,
    reader: PipeReader,
    writer: PipeWriter,
}

impl Wake for TickSignal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        // At most one byte is ever in flight: it is written on the
        // false -> true transition and consumed by `on_tick`.
        if !self.scheduled.swap(true, Ordering::AcqRel) {
            let _ = (&self.writer).write_all(&[1]);
        }
    }
}

struct AppState {
    scope: ReactiveScope,
    root: ComponentId,
    looper: *mut ALooper,
    signal: Arc<TickSignal>,
    waker: Waker,
    lifecycle: Rc<MobileLifecycle>,
    /// Weak reference to the host's `ClassLoader` so native `ALooper` ticks
    /// carry the correct loader context without keeping the loader alive.
    loader: RefCell<Option<JniWeak<JClassLoader<'static>>>>,
}

impl AppState {
    fn record_host_loader(&self, env: &mut Env, activity: &JObject) {
        if let Some(loader) = java::capture_object_loader(env, activity) {
            *self.loader.borrow_mut() = Some(loader);
        }
    }

    fn upgrade_loader<'local>(
        &self,
        env: &mut Env<'local>,
    ) -> Option<Auto<'local, JClassLoader<'local>>> {
        let mut slot = self.loader.borrow_mut();
        let weak = slot.as_ref()?;
        match java::checked(env, "host loader", |env| weak.upgrade_local(env)) {
            Some(loader) => Some(loader.auto()),
            None => {
                *slot = None;
                None
            }
        }
    }

    fn with_loader<T>(&self, f: impl FnOnce() -> T) -> T {
        java::with_env(|env| {
            let loader = self.upgrade_loader(env);
            let _guard = java::push_loader(env, loader.as_deref());
            f()
        })
    }
}

struct HostConfiguration {
    scheme: StoredSignal<ColorScheme>,
    locale: StoredSignal<String>,
    layout_direction: StoredSignal<crate::widgets::LayoutDirection>,
}

impl HostConfiguration {
    fn provide(ctx: &SetupContext, activity: &JavaObject) -> Self {
        let scheme = ctx.provide_context(&COLOR_SCHEME, activity_color_scheme(activity));
        let (locale_value, rtl) = java::with_env_checked("HostConfiguration", |env| {
            let dialogs = java::app_binding::<KaleDialogs>(env)?;
            let locale = match dialogs.currentLocale(env)? {
                Some(s) => s.auto().try_to_string(env)?,
                None => "en-US".to_string(),
            };
            let rtl = dialogs.isRtl(env, activity.as_obj())?;
            Ok((locale, rtl))
        });
        let locale = ctx.provide_context(&crate::widgets::LOCALE, locale_value);
        let layout_direction = ctx.provide_context(
            &crate::widgets::LAYOUT_DIRECTION,
            if rtl {
                crate::widgets::LayoutDirection::Rtl
            } else {
                crate::widgets::LayoutDirection::Ltr
            },
        );
        super::permissions::provide_host(ctx);
        ctx.set_static_context(&ACTIVITY, activity.clone());
        Self {
            scheme,
            locale,
            layout_direction,
        }
    }
}

struct ActivityState {
    root: ComponentId,
    app: Rc<AppState>,
    back: Rc<BackHost>,
    lifecycle: HostLifecycle,
    configuration: HostConfiguration,
}

/// Owns a tree mounted in an existing Android view. Drop on the UI thread
/// before the host view is destroyed (for example, in `onDestroyView`).
///
/// The embedding host stays in charge of `OnBackPressedDispatcher` registration
/// and lifecycle. Offer Back to this specific mounted screen with
/// [`MountedView::dispatch_back`].
pub struct MountedView {
    root: ComponentId,
    app: Rc<AppState>,
    back: Rc<BackHost>,
    lifecycle: HostLifecycle,
    configuration: HostConfiguration,
}

impl MountedView {
    /// Updates appearance when the embedding host handles configuration changes.
    pub fn set_color_scheme(&self, scheme: ColorScheme) {
        self.configuration.scheme.update_if_changes(scheme);
    }
    /// Updates the locale tag when the embedding host handles configuration changes.
    pub fn set_locale(&self, locale: String) {
        self.configuration.locale.update_if_changes(locale);
    }
    /// Updates the layout direction when the embedding host handles configuration changes.
    pub fn set_layout_direction(&self, direction: crate::widgets::LayoutDirection) {
        self.configuration
            .layout_direction
            .update_if_changes(direction);
    }
    /// Updates the lifecycle signal from the enclosing native host.
    pub fn set_lifecycle(&self, value: AppLifecycle) {
        self.lifecycle.update(value);
        if value == AppLifecycle::Background {
            self.app
                .with_loader(|| tick_now(&self.app.scope, &self.app.waker));
        }
    }

    /// Offers an Android Back press to this mounted screen.
    ///
    /// Runs scoped Back handlers registered inside this mount using the same
    /// priority rules as `KaleActivity`:
    ///
    /// 1. Modal scoped handlers (such as an open `NavigationDrawer`), LIFO.
    /// 2. Scoped handlers (such as `NavigationStack` or
    ///    [`register_scoped_back_handler`]), LIFO.
    ///
    /// Returns `true` if a handler consumed Back (and flushes any synchronous
    /// reactive updates caused by that handler), or `false` if every handler
    /// declined or none are registered so the host can continue its own Back
    /// navigation.
    ///
    /// Call on the Android UI thread while this handle is alive. `mount_view`
    /// never registers an `OnBackPressedCallback` on the host activity; the
    /// host stays in charge of dispatcher registration, lifecycle, and
    /// fallback. If the host never calls `dispatch_back`, scoped handlers
    /// inside this mount remain registered until disposal and are never
    /// invoked.
    pub fn dispatch_back(&self) -> bool {
        let app = self.app.clone();
        let back = self.back.clone();
        app.with_loader(|| {
            let handled = back.dispatch.dispatch();
            if handled {
                tick_now(&app.scope, &app.waker);
            }
            handled
        })
    }
}

impl Drop for MountedView {
    fn drop(&mut self) {
        self.app
            .with_loader(|| self.app.scope.dispose_component(self.root));
    }
}

/// Mounts into a `FrameLayout` in an existing `Activity` or `Fragment`.
///
/// Call on the Android UI thread after the host loads the library initialized
/// with [`on_load`], [`on_load_with_state`], or `android_main!`.
///
/// Each mount gets its own isolated scoped Back dispatch table. Forward Back
/// from the host's `OnBackPressedDispatcher` to this mount with
/// [`MountedView::dispatch_back`]. Dropping the returned [`MountedView`]
/// disposes the component tree, removes its views from `parent`, and releases
/// all scoped Back handlers registered inside the mount.
pub fn mount_view(
    activity: JavaObject,
    parent: ContentFrame,
    setup: impl FnOnce(&mut SetupContext),
) -> MountedView {
    let &(setup_state, _) = SETUP
        .get()
        .expect("load the app library before mounting a view");
    let app = APP.with(|app| app.get_or_init(|| start_app(setup_state)).clone());
    let back = BackHost::for_mounted_view();
    let (root, (lifecycle, configuration)) = java::with_env(|env| {
        app.record_host_loader(env, activity.as_obj());
        let loader = app.upgrade_loader(env);
        let _guard = java::push_loader(env, loader.as_deref());
        app.scope.setup_child(app.root, |ctx| {
            let lifecycle = app.lifecycle.host(ctx);
            let configuration = HostConfiguration::provide(ctx, &activity);
            ctx.set_static_context(&BACK_HOST, back.clone());
            install_registry(ctx, parent);
            setup(ctx);
            (lifecycle, configuration)
        })
    });
    MountedView {
        root,
        app,
        back,
        lifecycle,
        configuration,
    }
}

enum BackOwner {
    /// Managed by `KaleActivity`, which owns an `OnBackPressedCallback` enabled
    /// on the first handler registration.
    KaleActivity(JavaObject),
    /// Managed by an embedding host via [`mount_view`]. The host owns
    /// `OnBackPressedDispatcher` registration and forwards Back explicitly via
    /// [`MountedView::dispatch_back`].
    MountedHost,
}

struct BackHost {
    owner: BackOwner,
    dispatch: Rc<BackDispatch>,
}

impl BackHost {
    fn for_activity(activity: JavaObject) -> Rc<Self> {
        Rc::new(Self {
            owner: BackOwner::KaleActivity(activity),
            dispatch: Rc::new(BackDispatch::new()),
        })
    }

    fn for_mounted_view() -> Rc<Self> {
        Rc::new(Self {
            owner: BackOwner::MountedHost,
            dispatch: Rc::new(BackDispatch::new()),
        })
    }

    fn on_handler_registered(&self) {
        if let BackOwner::KaleActivity(activity) = &self.owner {
            enable_back_handler(activity);
        }
    }
}

static BACK_HOST: kale_core::ContextKey<Rc<BackHost>> = kale_core::ContextKey::new();

thread_local! {
    static APP: OnceCell<Rc<AppState>> = const { OnceCell::new() };
    static ACTIVE_BACK: RefCell<Weak<BackHost>> = const { RefCell::new(Weak::new()) };
}

fn enable_back_handler(activity: &JavaObject) {
    java::with_env_checked("KaleActivity.enableKaleBackHandler", |env| {
        let binding = java::app_binding_with_natives::<KaleActivity>(env, KALE_ACTIVITY_NATIVES)?;
        binding
            .bind(env, activity.as_obj())?
            .enableKaleBackHandler(env)
    });
}

/// Replaces the current Android `KaleActivity`'s activity-level Back handler.
///
/// Call on the UI thread during `setup` or while the activity is active.
///
/// - **Replacement:** Any previously registered activity-level handler is
///   dropped and replaced by `handler`. A running handler may also replace
///   itself by calling `register_back_handler`.
/// - **Activity lifetime:** The handler is owned by the current `KaleActivity`
///   and dropped when the activity is destroyed (including during
///   configuration-change recreation). When the activity is recreated, your
///   view `setup` runs again for the new activity and should register its
///   handler again. If called when no `KaleActivity` is being set up or
///   active (including inside [`mount_view`]), registration has no effect.
/// - **Callback result:** Return `true` to consume the Back press, or `false`
///   to let Android's `OnBackPressedDispatcher` continue native Back dispatch
///   (such as finishing the activity).
/// - **Ordering:** Component-scoped modal handlers (such as an open
///   `NavigationDrawer`) and scoped handlers (such as `NavigationStack` or
///   [`register_scoped_back_handler`]) run before this activity-level handler.
///
/// For handlers whose lifetime should match a mounted component (for example a
/// pushed screen, conditional `Show` branch, or an embedded [`mount_view`]
/// screen), use [`register_scoped_back_handler`].
pub fn register_back_handler(handler: impl FnMut() -> bool + 'static) {
    if let Some(back) = ACTIVE_BACK.with(|active| active.borrow().upgrade()) {
        back.dispatch.replace_handler(handler);
        back.on_handler_registered();
    }
}

/// Registers a component-scoped Android Back handler on the enclosing
/// `KaleActivity` or [`mount_view`] host.
///
/// The handler stays active until `ctx`'s component is disposed (automatically
/// unregistered via [`SetupContext::on_cleanup`]) or the enclosing host is
/// destroyed.
///
/// - **Ordering:** Scoped handlers run in LIFO order (most recently mounted
///   first), after modal handlers (such as an open `NavigationDrawer`) and
///   before `KaleActivity`'s activity-level handler from
///   [`register_back_handler`].
/// - **Callback result:** Return `true` to consume the Back press, or `false`
///   to pass it to the next handler or let the host continue native Back
///   dispatch.
/// - **Host lifetime:** Reads the enclosing Back host from `ctx` directly, so
///   it works from lazily mounted components (such as `Show` branches) as well
///   as during initial `setup`. Inside `KaleActivity`, registration enables the
///   activity's `OnBackPressedCallback`. Inside [`mount_view`], handlers belong
///   only to that mount and run when the embedding host calls
///   [`MountedView::dispatch_back`]; if the host never forwards Back, the
///   handlers stay registered until cleanup and never run.
pub fn register_scoped_back_handler(ctx: &SetupContext, handler: impl Fn() -> bool + 'static) {
    if let Some(back) = ctx.use_context(&BACK_HOST).map(|signal| signal.read()) {
        back.dispatch.register_scoped(ctx, handler);
        back.on_handler_registered();
    }
}

/// Registers a modal-priority scoped back handler that runs ahead of all
/// non-modal scoped back handlers (such as `NavigationStack`), even for stacks
/// mounted later inside dynamically pushed routes.
pub(crate) fn register_modal_back_handler(
    ctx: &SetupContext,
    handler: impl Fn() -> bool + 'static,
) {
    if let Some(back) = ctx.use_context(&BACK_HOST).map(|signal| signal.read()) {
        back.dispatch.register_modal_scoped(ctx, handler);
        back.on_handler_registered();
    }
}

const KALE_ACTIVITY_NATIVES: &[(&str, &str, *mut c_void)] = &[
    ("nativeCreate", "()J", native_create as *mut c_void),
    ("nativeDestroy", "(J)V", native_destroy as *mut c_void),
    ("nativeLifecycle", "(JI)V", native_lifecycle as *mut c_void),
    ("nativeOnBack", "(J)Z", native_on_back as *mut c_void),
    (
        "nativeConfigurationChanged",
        "(JILjava/lang/String;Z)V",
        native_configuration_changed as *mut c_void,
    ),
];

/// Entry point for [`android_main!`](crate::android_main). Stores the app's
/// setup function and registers the native methods of the `io.cloudwalkerlabs.kale`
/// Java classes.
///
/// # Safety
/// `vm` must be the `JavaVM` pointer passed to `JNI_OnLoad`.
pub unsafe fn on_load(vm: *mut jni::sys::JavaVM, setup: fn(&mut SetupContext)) -> jint {
    unsafe { on_load_with_state(vm, |_| {}, setup) }
}

/// Like [`on_load`], with a process-lifetime state setup callback. Each
/// activity mounts its view callback as a child of that state.
///
/// # Safety
/// `vm` must be the `JavaVM` pointer passed to `JNI_OnLoad`.
pub unsafe fn on_load_with_state(vm: *mut jni::sys::JavaVM, state: Setup, view: Setup) -> jint {
    install_panic_hook();
    // Return a library-load error if the Java and Rust entry points disagree.
    // A panic must never unwind through JNI_OnLoad.
    std::panic::catch_unwind(|| unsafe { register_app(vm, state, view) }).unwrap_or(JNI_ERR)
}

unsafe fn register_app(vm: *mut jni::sys::JavaVM, state: Setup, view: Setup) -> jint {
    let vm = unsafe { JavaVM::from_raw(vm) };
    vm.with_top_local_frame(|env| {
        let activity_class = java::checked(env, "KaleActivity", |env| {
            env.find_class(jni::jni_str!("io/cloudwalkerlabs/kale/KaleActivity"))
        })
        .auto();
        let loader = java::checked(env, "KaleActivity class loader", |env| {
            activity_class.get_class_loader(env)
        })
        .auto();
        java::set_default_loader(env, &loader);
        let _guard = java::push_loader(env, Some(&loader));
        java::checked(env, "register KaleActivity", |env| {
            java::register_loaded_class::<KaleActivity>(env, &activity_class, KALE_ACTIVITY_NATIVES)
        });

        super::ui::layout::register_natives(env);
        super::ui::canvas::try_register_natives(env);
        super::callback::register_natives(env);
        super::notifications::register(env);
        super::inter_app::register(env);
        super::ui::list::register_natives(env);
        super::ui::text_input::register_natives(env);
        super::ui::window::register_natives(env);

        Ok::<_, jni::errors::Error>(())
    })
    .expect("JNI_OnLoad runs on an attached thread");
    let _ = SETUP.set((state, view));
    JNI_VERSION_1_6
}

extern "system" fn native_create(_env: EnvUnowned, activity: JObject) -> jlong {
    let &(setup_state, setup_view) = SETUP.get().expect("android_main! setup function");
    let app = APP.with(|app| app.get_or_init(|| start_app(setup_state)).clone());
    let (back, root, lifecycle, configuration) = java::with_env(|env| {
        app.record_host_loader(env, &activity);
        let loader = app.upgrade_loader(env);
        let _guard = java::push_loader(env, loader.as_deref());
        let activity = JavaObject::new(env, &activity);
        let back = BackHost::for_activity(activity.clone());
        let (root, (lifecycle, configuration)) = app.scope.setup_child(app.root, |ctx| {
            let lifecycle = app.lifecycle.host(ctx);
            let configuration = HostConfiguration::provide(ctx, &activity);
            ctx.set_static_context(&TICK_WAKER, app.waker.clone());
            ctx.set_static_context(&BACK_HOST, back.clone());
            let previous = ACTIVE_BACK.with(|active| active.replace(Rc::downgrade(&back)));
            setup_view(ctx);
            ACTIVE_BACK.with(|active| active.replace(previous));
            (lifecycle, configuration)
        });
        (back, root, lifecycle, configuration)
    });
    Box::into_raw(Box::new(ActivityState {
        root,
        app,
        back,
        lifecycle,
        configuration,
    })) as jlong
}

fn color_scheme(ui_mode: i32) -> ColorScheme {
    const NIGHT_MASK: i32 = 0x30;
    const NIGHT_YES: i32 = 0x20;
    if ui_mode & NIGHT_MASK == NIGHT_YES {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

fn activity_color_scheme(activity: &JavaObject) -> ColorScheme {
    java::with_env(|env| {
        let resources = activity
            .call(
                env,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )
            .l()
            .expect("activity resources");
        let configuration = env
            .call_method(
                &resources,
                jni::jni_str!("getConfiguration"),
                jni::jni_sig!("()Landroid/content/res/Configuration;"),
                &[],
            )
            .and_then(|value| value.l());
        let configuration = java::check(env, configuration, "activity configuration");
        let mode = env
            .get_field(&configuration, jni::jni_str!("uiMode"), jni::jni_sig!("I"))
            .and_then(|value| value.i());
        let mode = java::check(env, mode, "configuration UI mode");
        env.delete_local_ref(configuration);
        env.delete_local_ref(resources);
        color_scheme(mode)
    })
}

extern "system" fn native_configuration_changed(
    _env: EnvUnowned,
    _activity: JObject,
    handle: jlong,
    ui_mode: jint,
    locale: JString,
    is_rtl: jboolean,
) {
    let state = unsafe { &*(handle as *const ActivityState) };
    state
        .configuration
        .scheme
        .update_if_changes(color_scheme(ui_mode));
    java::with_env(|env| {
        if let Ok(tag) = locale.try_to_string(env)
            && !tag.is_empty()
        {
            state.configuration.locale.update_if_changes(tag);
        }
    });
    state
        .configuration
        .layout_direction
        .update_if_changes(if is_rtl {
            crate::widgets::LayoutDirection::Rtl
        } else {
            crate::widgets::LayoutDirection::Ltr
        });
}

fn start_app(setup: Setup) -> Rc<AppState> {
    let (reader, writer) = std::io::pipe().expect("create tick pipe");
    let signal = Arc::new(TickSignal {
        scheduled: AtomicBool::new(false),
        reader,
        writer,
    });

    let waker = Waker::from(signal.clone());

    let scope = ReactiveScope::default();
    let mut ctx = SetupContext::new_root(&scope);
    ctx.set_static_context(&TICK_WAKER, waker.clone());
    super::notifications::install(&ctx);
    super::inter_app::install(&ctx);
    let lifecycle = MobileLifecycle::new(&ctx);
    setup(&mut ctx);

    let looper = unsafe { ALooper_forThread() };
    assert!(
        !looper.is_null(),
        "nativeCreate must run on a looper thread"
    );
    unsafe { ALooper_acquire(looper) };

    let fd = signal.reader.as_raw_fd();
    waker.wake_by_ref();

    let state = Rc::new(AppState {
        scope,
        root: ctx.component_id(),
        looper,
        waker,
        signal,
        lifecycle,
        loader: RefCell::new(None),
    });

    let registered = unsafe {
        ALooper_addFd(
            looper,
            fd,
            ALOOPER_POLL_CALLBACK,
            ALOOPER_EVENT_INPUT,
            Some(on_tick),
            Rc::as_ptr(&state).cast_mut().cast(),
        )
    };
    assert_eq!(registered, 1, "register reactive tick pipe with ALooper");

    state
}

extern "system" fn native_lifecycle(
    _env: EnvUnowned,
    _activity: JObject,
    handle: jlong,
    lifecycle: jint,
) {
    let state = unsafe { &*(handle as *const ActivityState) };
    let lifecycle = match lifecycle {
        0 => AppLifecycle::Active,
        1 => AppLifecycle::Inactive,
        2 => AppLifecycle::Background,
        _ => return,
    };
    ACTIVE_BACK.with(|active| {
        let mut active = active.borrow_mut();
        let back = Rc::downgrade(&state.back);
        if lifecycle == AppLifecycle::Active {
            *active = back;
        } else if active.ptr_eq(&back) {
            *active = Weak::new();
        }
    });
    state.lifecycle.update(lifecycle);
    if lifecycle == AppLifecycle::Background {
        let app = state.app.clone();
        app.with_loader(|| tick_now(&app.scope, &app.waker));
    }
}

extern "system" fn native_on_back(_env: EnvUnowned, _activity: JObject, handle: jlong) -> jboolean {
    let state = unsafe { &*(handle as *const ActivityState) };
    let app = state.app.clone();
    let back = state.back.clone();
    app.with_loader(|| {
        let handled = back.dispatch.dispatch();
        if handled {
            tick_now(&app.scope, &app.waker);
        }
        handled
    })
}

extern "system" fn native_destroy(_env: EnvUnowned, _activity: JObject, handle: jlong) {
    let state = unsafe { Box::from_raw(handle as *mut ActivityState) };
    state
        .app
        .with_loader(|| state.app.scope.dispose_component(state.root));
}

impl Drop for AppState {
    fn drop(&mut self) {
        unsafe {
            ALooper_removeFd(self.looper, self.signal.reader.as_raw_fd());
            ALooper_release(self.looper);
        }
    }
}

unsafe extern "C" fn on_tick(_fd: c_int, _events: c_int, data: *mut c_void) -> c_int {
    let state = unsafe { &*(data as *const AppState) };

    let mut byte = [0u8; 1];
    let _ = (&state.signal.reader).read_exact(&mut byte);
    state.signal.scheduled.store(false, Ordering::Release);

    // This callback is not a JNI call, so local references created during the
    // tick would never be freed without an explicit frame, and there is no
    // Java stack frame to supply the app ClassLoader.
    let _ = jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(64, |env| -> jni::errors::Result<()> {
            let loader = state.upgrade_loader(env);
            let _guard = java::push_loader(env, loader.as_deref());
            tick_now(&state.scope, &state.waker);
            Ok(())
        });

    1
}

/// Set while a tick runs. Ticks only happen on the main thread.
static TICKING: AtomicBool = AtomicBool::new(false);

/// Ticks `scope` now rather than on the next looper turn, so a change made
/// during a measure or layout pass (a list row given a new item, say) shows in
/// the frame being drawn. Does nothing when called from within a tick.
pub(crate) fn tick_now(scope: &ReactiveScope, waker: &Waker) {
    if TICKING.swap(true, Ordering::Relaxed) {
        return;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TICKING.store(false, Ordering::Relaxed);
        }
    }
    let _reset = Reset;
    scope.tick(&mut Context::from_waker(waker));
}

fn log(priority: c_int, message: &str) {
    if let Ok(text) = CString::new(message) {
        unsafe { __android_log_write(priority, c"kale".as_ptr(), text.as_ptr()) };
    }
}

/// Panics would otherwise only reach stderr, which Android discards.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(ANDROID_LOG_ERROR, &info.to_string());
        default_hook(info);
    }));
}
