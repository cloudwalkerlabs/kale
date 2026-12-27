//! Activity lifecycle and the tick loop.
//!
//! Ticks are driven by the main thread's `ALooper`, the native counterpart of
//! `Handler`/`MessageQueue`. A pipe registered on the looper acts as the wake
//! signal: wakers may fire from any thread and only write one byte, so waking
//! never touches the JVM.

use super::java::{self, JavaObject};
use super::ui::{ACTIVITY, ContentFrame, TICK_WAKER, window::install_registry};
use crate::widgets::{AppLifecycle, COLOR_SCHEME, ColorScheme, HostLifecycle, MobileLifecycle};
use jni::objects::{JObject, JString, JValue};
use jni::strings::JNIString;
use jni::sys::{JNI_ERR, JNI_VERSION_1_6, jboolean, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM, NativeMethod};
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
}

struct ActivityState {
    root: ComponentId,
    app: Rc<AppState>,
    back: Rc<ActivityBack>,
    lifecycle: HostLifecycle,
    scheme: StoredSignal<ColorScheme>,
    locale: StoredSignal<String>,
    layout_direction: StoredSignal<crate::widgets::LayoutDirection>,
}

/// Owns a tree mounted in an existing Android view. Drop on the UI thread
/// before the host view is destroyed (for example, in `onDestroyView`).
pub struct MountedView {
    root: ComponentId,
    app: Rc<AppState>,
    lifecycle: HostLifecycle,
    scheme: StoredSignal<ColorScheme>,
    locale: StoredSignal<String>,
    layout_direction: StoredSignal<crate::widgets::LayoutDirection>,
}

impl MountedView {
    /// Updates appearance when the embedding host handles configuration changes.
    pub fn set_color_scheme(&self, scheme: ColorScheme) {
        self.scheme.update_if_changes(scheme);
    }
    /// Updates the locale tag when the embedding host handles configuration changes.
    pub fn set_locale(&self, locale: String) {
        self.locale.update_if_changes(locale);
    }
    /// Updates the layout direction when the embedding host handles configuration changes.
    pub fn set_layout_direction(&self, direction: crate::widgets::LayoutDirection) {
        self.layout_direction.update_if_changes(direction);
    }
    /// Updates the lifecycle signal from the enclosing native host.
    pub fn set_lifecycle(&self, value: AppLifecycle) {
        self.lifecycle.update(value);
        if value == AppLifecycle::Background {
            tick_now(&self.app.scope, &self.app.waker);
        }
    }
}

impl Drop for MountedView {
    fn drop(&mut self) {
        self.app.scope.dispose_component(self.root);
    }
}

/// Mounts into a FrameLayout in an existing Activity or Fragment. Call on
/// the main thread after the host loads the library containing `android_main!`.
pub fn mount_view(
    activity: JavaObject,
    parent: ContentFrame,
    setup: impl FnOnce(&mut SetupContext),
) -> MountedView {
    let &(setup_state, _) = SETUP
        .get()
        .expect("load the app library before mounting a view");
    let app = APP.with(|app| app.get_or_init(|| start_app(setup_state)).clone());
    let (root, (lifecycle, scheme, locale, layout_direction)) =
        app.scope.setup_child(app.root, |ctx| {
            let lifecycle = app.lifecycle.host(ctx);
            let scheme = ctx.provide_context(&COLOR_SCHEME, activity_color_scheme(&activity));
            let locale_value = java::call_static_object(
                "io/cloudwalkerlabs/kale/KaleDialogs",
                "currentLocale",
                "()Ljava/lang/String;",
                &[],
            )
            .map(|obj| {
                java::with_env(|env| {
                    let string =
                        java::check(env, env.as_cast::<JString>(obj.as_obj()), "currentLocale");
                    java::check(env, string.try_to_string(env), "currentLocale")
                })
            })
            .unwrap_or_else(|| "en-US".to_string());
            let rtl = java::with_env(|env| {
                let res = java::static_method(
                    env,
                    "io/cloudwalkerlabs/kale/KaleDialogs",
                    "isRtl",
                    "(Landroid/app/Activity;)Z",
                    &[JValue::Object(activity.as_obj())],
                );
                java::check(env, res, "isRtl").z().unwrap_or(false)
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
            ctx.set_static_context(&ACTIVITY, activity);
            install_registry(ctx, parent);
            setup(ctx);
            (lifecycle, scheme, locale, layout_direction)
        });
    MountedView {
        root,
        app,
        lifecycle,
        scheme,
        locale,
        layout_direction,
    }
}

type BackHandler = Box<dyn FnMut() -> bool>;

struct ActivityBack {
    activity: JavaObject,
    handler: RefCell<Option<BackHandler>>,
    modal_scoped: RefCell<Vec<Rc<dyn Fn() -> bool>>>,
    scoped: RefCell<Vec<Rc<dyn Fn() -> bool>>>,
}

static ACTIVITY_BACK: kale_core::ContextKey<Rc<ActivityBack>> = kale_core::ContextKey::new();

thread_local! {
    static APP: OnceCell<Rc<AppState>> = const { OnceCell::new() };
    static ACTIVE_BACK: RefCell<Weak<ActivityBack>> = const { RefCell::new(Weak::new()) };
}

pub(crate) fn register_back_handler(handler: impl FnMut() -> bool + 'static) {
    if let Some(back) = ACTIVE_BACK.with(|active| active.borrow().upgrade()) {
        back.handler.replace(Some(Box::new(handler)));
        back.activity.call_void("enableKaleBackHandler", "()V", &[]);
    }
}

pub(crate) fn register_scoped_back_handler(
    ctx: &SetupContext,
    handler: impl Fn() -> bool + 'static,
) {
    if let Some(back) = ctx.use_context(&ACTIVITY_BACK).map(|signal| signal.read()) {
        let handler: Rc<dyn Fn() -> bool> = Rc::new(handler);
        back.scoped.borrow_mut().push(handler.clone());
        back.activity.call_void("enableKaleBackHandler", "()V", &[]);
        ctx.on_cleanup(move || {
            back.scoped
                .borrow_mut()
                .retain(|registered| !Rc::ptr_eq(registered, &handler));
        });
    }
}

/// Registers a modal-priority scoped back handler that runs ahead of all
/// non-modal scoped back handlers (such as `NavigationStack`), even for stacks
/// mounted later inside dynamically pushed routes.
pub(crate) fn register_modal_back_handler(
    ctx: &SetupContext,
    handler: impl Fn() -> bool + 'static,
) {
    if let Some(back) = ctx.use_context(&ACTIVITY_BACK).map(|signal| signal.read()) {
        let handler: Rc<dyn Fn() -> bool> = Rc::new(handler);
        back.modal_scoped.borrow_mut().push(handler.clone());
        back.activity.call_void("enableKaleBackHandler", "()V", &[]);
        ctx.on_cleanup(move || {
            back.modal_scoped
                .borrow_mut()
                .retain(|registered| !Rc::ptr_eq(registered, &handler));
        });
    }
}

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
        register(
            env,
            "io/cloudwalkerlabs/kale/KaleActivity",
            &[
                ("nativeCreate", "()J", native_create as *mut c_void),
                ("nativeDestroy", "(J)V", native_destroy as *mut c_void),
                ("nativeLifecycle", "(JI)V", native_lifecycle as *mut c_void),
                ("nativeOnBack", "(J)Z", native_on_back as *mut c_void),
                (
                    "nativeConfigurationChanged",
                    "(JILjava/lang/String;Z)V",
                    native_configuration_changed as *mut c_void,
                ),
            ],
        );
        super::ui::layout::register_natives(env);
        super::ui::canvas::try_register_natives(env);
        super::callback::register_natives(env);
        super::notifications::register(env);
        super::inter_app::register(env);
        super::activity_result::register_class(env);
        super::ui::list::register_natives(env);
        super::ui::drawer::register_class(env);
        super::ui::file_picker::register_class(env);
        super::ui::label::register_class(env);
        super::ui::overlay::register_class(env);
        super::ui::picker::register_class(env);
        super::ui::pressable::register_class(env);
        super::ui::text_input::register_natives(env);
        super::ui::tab_view::register_class(env);
        super::ui::window::register_natives(env);

        Ok::<_, jni::errors::Error>(())
    })
    .expect("JNI_OnLoad runs on an attached thread");
    let _ = SETUP.set((state, view));
    JNI_VERSION_1_6
}

pub(crate) fn register(env: &mut Env, class: &'static str, methods: &[(&str, &str, *mut c_void)]) {
    let descriptors: Vec<_> = methods
        .iter()
        .map(|&(name, sig, function)| (JNIString::new(name), JNIString::new(sig), function))
        .collect();
    // Each call site supplies the descriptor and its matching JNI callback.
    let methods: Vec<_> = descriptors
        .iter()
        .map(|(name, sig, function)| unsafe { NativeMethod::from_raw_parts(name, sig, *function) })
        .collect();
    let found = env.find_class(jni::strings::JNIString::new(class));
    let found = java::check(env, found, class);
    let result = unsafe { env.register_native_methods(&found, &methods) };
    java::check(env, result, class);
    java::keep_app_class(env, class, &found);
}

extern "system" fn native_create(_env: EnvUnowned, activity: JObject) -> jlong {
    let &(setup_state, setup_view) = SETUP.get().expect("android_main! setup function");
    let activity = java::with_env(|env| JavaObject::new(env, &activity));
    let app = APP.with(|app| app.get_or_init(|| start_app(setup_state)).clone());
    let back = Rc::new(ActivityBack {
        activity: activity.clone(),
        handler: RefCell::new(None),
        modal_scoped: RefCell::new(Vec::new()),
        scoped: RefCell::new(Vec::new()),
    });
    let (root, (lifecycle, scheme, locale, layout_direction)) =
        app.scope.setup_child(app.root, |ctx| {
            let lifecycle = app.lifecycle.host(ctx);
            let scheme = ctx.provide_context(&COLOR_SCHEME, activity_color_scheme(&activity));
            let locale_value = java::call_static_object(
                "io/cloudwalkerlabs/kale/KaleDialogs",
                "currentLocale",
                "()Ljava/lang/String;",
                &[],
            )
            .map(|obj| {
                java::with_env(|env| {
                    let string =
                        java::check(env, env.as_cast::<JString>(obj.as_obj()), "currentLocale");
                    java::check(env, string.try_to_string(env), "currentLocale")
                })
            })
            .unwrap_or_else(|| "en-US".to_string());
            let rtl = java::with_env(|env| {
                let res = java::static_method(
                    env,
                    "io/cloudwalkerlabs/kale/KaleDialogs",
                    "isRtl",
                    "(Landroid/app/Activity;)Z",
                    &[JValue::Object(activity.as_obj())],
                );
                java::check(env, res, "isRtl").z().unwrap_or(false)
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
            ctx.set_static_context(&ACTIVITY, activity);
            ctx.set_static_context(&TICK_WAKER, app.waker.clone());
            ctx.set_static_context(&ACTIVITY_BACK, back.clone());
            let previous = ACTIVE_BACK.with(|active| active.replace(Rc::downgrade(&back)));
            setup_view(ctx);
            ACTIVE_BACK.with(|active| active.replace(previous));
            (lifecycle, scheme, locale, layout_direction)
        });
    Box::into_raw(Box::new(ActivityState {
        root,
        app,
        back,
        lifecycle,
        scheme,
        locale,
        layout_direction,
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
    state.scheme.update_if_changes(color_scheme(ui_mode));
    java::with_env(|env| {
        if let Ok(tag) = locale.try_to_string(env)
            && !tag.is_empty()
        {
            state.locale.update_if_changes(tag);
        }
    });
    state.layout_direction.update_if_changes(if is_rtl {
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
        tick_now(&app.scope, &app.waker);
    }
}

extern "system" fn native_on_back(_env: EnvUnowned, _activity: JObject, handle: jlong) -> jboolean {
    let back = unsafe { &*(handle as *const ActivityState) }.back.clone();
    let modal_scoped = back.modal_scoped.borrow().clone();
    if modal_scoped.iter().rev().any(|handler| handler()) {
        return true;
    }
    let scoped = back.scoped.borrow().clone();
    if scoped.iter().rev().any(|handler| handler()) {
        return true;
    }
    let Some(mut handler) = back.handler.take() else {
        return false;
    };
    let handled = handler();
    // A running callback can replace itself. Keep that replacement.
    if back.handler.borrow().is_none() {
        back.handler.replace(Some(handler));
    }
    handled
}

extern "system" fn native_destroy(_env: EnvUnowned, _activity: JObject, handle: jlong) {
    let state = unsafe { Box::from_raw(handle as *mut ActivityState) };
    state.app.scope.dispose_component(state.root);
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
    // tick would never be freed without an explicit frame.
    let _ = jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(64, |_| -> jni::errors::Result<()> {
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
