//! One crate for writing a reactive native app that builds for every
//! supported platform.
//!
//! The backend is picked from the compilation target:
//!
//! | Target  | Backend                                   |
//! |---------|-------------------------------------------|
//! | macOS   | AppKit (GTK with the `gtk` feature)       |
//! | Linux   | GTK                                       |
//! | iOS     | UIKit                                     |
//! | Android | Android View system                       |
//!
//! An app is a library crate that declares its entry point with [`app!`]:
//!
//! ```ignore
//! use kale::prelude::*;
//!
//! kale::app!(app);
//!
//! fn app(ctx: &mut SetupContext) {
//!     let content = |ctx: &mut SetupContext| ctx.child(Label::new("Hello, world"));
//!     #[cfg(any(target_os = "android", target_os = "ios"))]
//!     let window = Window::hosted("Hello", content);
//!     kale::cfg_desktop! {
//!         let window = Window::new("Hello", content, 400.0, 300.0);
//!     }
//!     ctx.child(window);
//! }
//! ```
//!
//! plus a `src/main.rs` containing `fn main() { my_app::run() }` for desktop.
//! `cargo kale new` generates both.

mod diagnostics;

/// The reactive runtime: signals, effects, components and control flow.
pub use kale_core as core;

/// Polls a sendable future on a Tokio worker. A resource can await this for
/// networking and decoding, then publish the result to signals on the UI thread.
/// Dropping the awaiting future asks Tokio to cancel the task at its next yield.
#[cfg(feature = "tokio")]
pub async fn run_in_background<F>(work: F) -> Result<F::Output, tokio::task::JoinError>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio_util::task::AbortOnDropHandle::new(tokio::spawn(work)).await
}

/// Shared widget traits, modifiers and layout types. Use these to write
/// components that are generic over [`widgets::Platform`].
pub use kale_ui_core::{Prop, inter_app, notifications, widgets};

/// Headless [`MockPlatform`] and [`TestHarness`] for unit-testing reactive
/// components without a native display or simulator.
#[cfg(feature = "test-utils")]
pub mod testing {
    pub use kale_ui_core::mock::*;
}

/// Platform backends, for native escape hatches.
pub mod platform {
    #[cfg(target_os = "android")]
    pub use kale_ui_core::android;
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    pub use kale_ui_core::appkit;
    #[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
    pub use kale_ui_core::gtk;
    #[cfg(target_os = "ios")]
    pub use kale_ui_core::uikit;
    #[cfg(target_os = "windows")]
    pub use kale_ui_core::winui;
}

/// The backend for the current compilation target.
#[cfg(target_os = "android")]
pub type DefaultPlatform = kale_ui_core::android::platform::Android;
/// The backend for the current compilation target.
#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub type DefaultPlatform = kale_ui_core::appkit::platform::AppKit;
/// The backend for the current compilation target.
#[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
pub type DefaultPlatform = kale_ui_core::gtk::platform::Gtk;
/// The backend for the current compilation target.
#[cfg(target_os = "ios")]
pub type DefaultPlatform = kale_ui_core::uikit::platform::UIKit;
/// The backend for the current compilation target.
#[cfg(target_os = "windows")]
pub type DefaultPlatform = kale_ui_core::winui::platform::WinUI;

/// Concrete widget types of [`DefaultPlatform`], so app code doesn't have to
/// be generic over the platform.
pub mod ui {
    use super::DefaultPlatform;
    use kale_ui_core::widgets::Platform;

    pub type Alert = kale_ui_core::widgets::Alert<DefaultPlatform>;
    pub type BoxWithBounds = kale_ui_core::widgets::BoxWithBounds<Stack>;
    pub type Button = <DefaultPlatform as Platform>::Button;
    pub type Canvas = <DefaultPlatform as Platform>::Canvas;
    pub type ContextMenu = kale_ui_core::widgets::ContextMenu<DefaultPlatform>;
    pub type Pressable = <DefaultPlatform as Platform>::Pressable;
    pub type Divider = <DefaultPlatform as Platform>::Divider;
    pub type Flex = <DefaultPlatform as Platform>::Flex;
    pub type Image = <DefaultPlatform as Platform>::Image;
    pub type ImageCodec = <DefaultPlatform as Platform>::ImageCodec;
    pub type Label = <DefaultPlatform as Platform>::Label;
    pub type List = <DefaultPlatform as Platform>::List;
    pub type LazyList = kale_ui_core::widgets::LazyList<List>;
    pub type ProgressIndicator = <DefaultPlatform as Platform>::ProgressIndicator;
    pub type Slider = <DefaultPlatform as Platform>::Slider;
    pub type Toggle = <DefaultPlatform as Platform>::Toggle;
    pub type TabView = kale_ui_core::widgets::TabView<DefaultPlatform>;
    pub type NavigationDrawer = kale_ui_core::widgets::NavigationDrawer<DefaultPlatform>;
    pub type NavigationStack<R> = kale_ui_core::widgets::NavigationStack<DefaultPlatform, R>;
    pub type Picker = <DefaultPlatform as Platform>::Picker;
    pub type ScrollView = <DefaultPlatform as Platform>::ScrollView;
    pub type Stack = <DefaultPlatform as Platform>::Stack;
    pub type TextInput = <DefaultPlatform as Platform>::TextInput;
    pub type SecureInput = <DefaultPlatform as Platform>::SecureInput;
    pub type Sheet = kale_ui_core::widgets::Sheet<DefaultPlatform>;
    pub type ToastHost = kale_ui_core::widgets::ToastHost<DefaultPlatform>;
    pub type Window = <DefaultPlatform as Platform>::Window;
}

/// `true` on desktop targets (`macos`, `linux`, `windows`) and `false` on
/// mobile targets (`ios`, `android`). Use for lightweight runtime checks that
/// do not reference desktop-only types; use [`cfg_desktop!`] to guard
/// [`desktop`] APIs at compile time.
pub const IS_DESKTOP: bool = cfg!(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows"
));

/// Desktop-only APIs available on macOS, Linux, and Windows.
///
/// Intentionally excluded from [`prelude`] so cross-platform apps explicitly
/// scope desktop-only UI (for example with [`cfg_desktop!`]).
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub mod desktop {
    use crate::DefaultPlatform;

    pub type MenuBar = kale_ui_core::widgets::MenuBar<DefaultPlatform>;
    pub type SystemTray = kale_ui_core::widgets::SystemTray<DefaultPlatform>;

    pub use kale_ui_core::widgets::{
        DesktopPlatform, DesktopWindow, DockVisibility, Menu, MenuActionItem, MenuActionRole,
        MenuBarBuilder, MenuBarPlatform, MenuBuilder, MenuRadioGroup, MenuRole, MenuStandardEntry,
        MenuToggleItem, StandardMenuItem, SystemTrayPlatform, TrayEvent, TrayIcon,
        TrayScrollOrientation, WindowIcon, WindowIconSupport,
    };

    /// Cleanly terminates the desktop application event loop.
    pub fn quit() {
        <DefaultPlatform as SystemTrayPlatform>::quit_app();
    }
}

/// Compiles the enclosed items or statements only on desktop targets (`macos`,
/// `linux`, `windows`). On mobile targets (`ios`, `android`), expands to
/// nothing.
///
/// Use this to guard references to [`desktop`] APIs in cross-platform apps
/// without repeating target `#[cfg(...)]` predicates.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
#[macro_export]
macro_rules! cfg_desktop {
    ($($tt:tt)*) => {
        $($tt)*
    };
}

/// Compiles the enclosed items or statements only on desktop targets (`macos`,
/// `linux`, `windows`). On mobile targets (`ios`, `android`), expands to
/// nothing.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[macro_export]
macro_rules! cfg_desktop {
    ($($tt:tt)*) => {};
}

/// Returns the app-scoped inter-app service installed by the native app runner.
pub use kale_ui_core::inter_app::use_external_apps;

/// Returns the app-scoped local notification service installed by the native
/// app runner.
pub use kale_ui_core::notifications::use_notifications;

/// Creates a native file picker scoped to the calling component.
#[cfg(any(target_os = "android", all(target_os = "macos", not(feature = "gtk"))))]
pub fn use_file_picker(ctx: &core::SetupContext) -> widgets::FilePicker {
    <DefaultPlatform as widgets::FilePickerPlatform>::file_picker(ctx)
}

/// Creates a permission handle scoped to the calling component.
pub fn use_permission(
    ctx: &core::SetupContext,
    permission: widgets::Permission,
) -> widgets::PermissionHandle {
    <DefaultPlatform as widgets::PermissionPlatform>::permission(ctx, permission)
}

/// Everything an app usually needs: the reactive runtime, the widget types of
/// the current platform, and the widget traits (imported anonymously so their
/// methods resolve without clashing with the type names).
pub mod prelude {
    pub use crate::DefaultPlatform;
    pub use crate::inter_app::{
        ActivationEvent, ExternalApps, InterAppError, ShareContent, ShareOutcome, use_external_apps,
    };
    pub use crate::notifications::{
        NotificationContent, NotificationError, NotificationId, NotificationPermission,
        Notifications, use_notifications,
    };
    pub use crate::ui::*;
    pub use kale_core::{
        BoxedComponent, Component, IntoSignal, Match, ReadStoredSignal, ResourceState,
        SetupContext, Show, Signal, SignalExt, StoredSignal, Switch,
    };
    #[cfg(any(target_os = "ios", target_os = "android"))]
    pub use kale_ui_core::widgets::HostedWindow as _;
    pub use kale_ui_core::widgets::{
        APP_LIFECYCLE, Accessibility, AccessibilityRole, AlertActionRole, AlignContent, AlignItems,
        Alignment, AppLifecycle, ButtonRole, COLOR_SCHEME, CONTENT_BOUNDS, CONTENT_INSETS,
        CanvasSize, Color, ColorScheme, CommonModifiers, ContentBounds, ContentFit,
        DEFAULT_DRAWER_WIDTH, DividerOrientation, DrawCommand, DrawContext, EdgeInsets, Edit,
        EditDecision, EditorState, FlexDirection, FlexProps, FlexUnit, FlexWrap, FocusHandle,
        FontFamily, FontWeight, InputEvent, JustifyContent, Key, KeyModifiers, KeyShortcut,
        KeyboardType, LAYOUT_DIRECTION, LOCALE, LayoutDirection, LazyListBuilder, LineCap,
        LineJoin, ListComparator, ListData, ListOrientation, ListState, MenuItemRole, Modifier,
        NavBarAction, NavRouteOptions, NavStack, Path, PathSegment, Permission, PermissionError,
        PermissionHandle, PermissionResult, PermissionStatus, Platform, Point, PointerButton,
        PointerPhase, Rect, ReturnKey, RichText, RichTextBuilder, RichTextRun, RichTextStyle,
        SHORTCUT_REGISTRY, ScrollAlign, ScrollDirection, Selection, SheetOptions, ShortcutRegistry,
        StrokeStyle, SurfaceStyle, THEME, TOAST, TextAlignment, TextEditor, TextStyle, Theme,
        ThemeColors, ThemeProvider, ThemeSpacing, ThemeTypography, Toast, ToastAction,
        ToastController, ToastDuration, VectorAsset, WINDOW_INSETS, WindowIcon, WindowInsets,
        WithModifier, provide_toast, register_shortcut, use_theme, use_toast,
    };
    pub use kale_ui_core::widgets::{
        Button as _, Canvas as _, Divider as _, Flex as _, Image as _, ImageCodec as _, Label as _,
        List as _, Picker as _, Pressable as _, ProgressIndicator as _, RichLabel as _,
        ScrollView as _, SecureInput as _, Slider as _, Stack as _, TextInput as _, Toggle as _,
        Window as _,
    };
}

/// Declares the app's entry point. Call it once, in the crate root of the app
/// library, with a `fn(&mut SetupContext)` that builds the component tree.
/// Use `app!(state = setup_state, view = setup_view)` to initialize shared
/// state once. Contexts provided during `setup_state` are visible to each view
/// and retained across Android activity recreation and iOS scene reconnection.
///
/// It generates:
/// - `pub fn run()`, which starts the platform main loop and blocks until the
///   app exits. Desktop binaries call it from `main`.
/// - On Android, `JNI_OnLoad`, which `KaleActivity` reaches by loading the
///   library.
/// - On iOS and desktop targets, `extern "C" fn kale_main()`, which a
///   native host's `main` (such as the Xcode host on iOS or a CMake host on
///   desktop) can call.
#[macro_export]
macro_rules! app {
    ($setup:expr $(,)?) => {
        $crate::app!(state = |_| {}, view = $setup);
    };
    (state = $state:expr, view = $setup:expr $(,)?) => {
        fn __kale_state(ctx: &mut $crate::core::SetupContext) {
            $crate::__private::init();
            ($state)(ctx)
        }

        fn __kale_setup(ctx: &mut $crate::core::SetupContext) {
            ($setup)(ctx)
        }

        /// Starts the app and blocks until it exits.
        pub fn run() {
            // `cargo kale` sets the ID from `[package.metadata.kale]`.
            const ID: &str = match ::std::option_env!("KALE_APP_ID") {
                Some(id) => id,
                None => ::std::concat!("rs.kale.", ::std::env!("CARGO_PKG_NAME")),
            };
            $crate::__private::run_with_state(ID, __kale_state, __kale_setup)
        }

        #[cfg(target_os = "android")]
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn JNI_OnLoad(
            vm: *mut $crate::__private::jni::sys::JavaVM,
            _reserved: *mut ::std::ffi::c_void,
        ) -> $crate::__private::jni::sys::jint {
            unsafe { $crate::__private::android_on_load_with_state(vm, __kale_state, __kale_setup) }
        }

        #[cfg(not(target_os = "android"))]
        #[unsafe(no_mangle)]
        pub extern "C" fn kale_main() -> ::std::ffi::c_int {
            run();
            0
        }
    };
}

#[doc(hidden)]
pub mod __private {
    use kale_core::SetupContext;

    #[cfg(target_os = "android")]
    pub use kale_ui_core::android::__jni as jni;
    #[cfg(target_os = "android")]
    pub use kale_ui_core::android::on_load as android_on_load;
    #[cfg(target_os = "android")]
    pub use kale_ui_core::android::on_load_with_state as android_on_load_with_state;

    /// Runs on the main thread before the app's setup function.
    pub fn init() {
        static LOGGING: std::sync::Once = std::sync::Once::new();
        LOGGING.call_once(super::diagnostics::install);
        #[cfg(feature = "tokio")]
        enter_tokio();
    }

    /// Enters a process-wide multi-threaded tokio runtime on the calling
    /// thread, for good. Later calls are no-ops.
    #[cfg(feature = "tokio")]
    fn enter_tokio() {
        use std::sync::{LazyLock, Once};

        static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build tokio runtime")
        });
        static ENTER: Once = Once::new();
        // The guard must outlive the main loop, which never hands control
        // back on mobile, so it is leaked.
        ENTER.call_once(|| std::mem::forget(RUNTIME.enter()));
    }

    #[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
    pub fn run(app_id: &str, setup: impl FnOnce(&mut SetupContext) + 'static) {
        kale_ui_core::gtk::run_app_with_id(app_id, setup);
    }

    // iOS may disconnect a scene to reclaim memory and reconnect it later, so
    // the UI is rebuilt on every connect.
    #[cfg(target_os = "ios")]
    pub fn run(_app_id: &str, setup: fn(&mut SetupContext)) {
        init();
        kale_ui_core::uikit::run_app_reconnectable(setup);
    }

    #[cfg(target_os = "ios")]
    pub fn run_with_state(
        _app_id: &str,
        state: fn(&mut SetupContext),
        view: fn(&mut SetupContext),
    ) {
        init();
        kale_ui_core::uikit::run_app_with_state(state, view);
    }

    #[cfg(not(target_os = "ios"))]
    pub fn run_with_state(app_id: &str, state: fn(&mut SetupContext), view: fn(&mut SetupContext)) {
        run(app_id, move |ctx| {
            state(ctx);
            ctx.child(view);
        });
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "ios",
        all(target_os = "macos", feature = "gtk")
    )))]
    pub fn run(_app_id: &str, setup: impl FnOnce(&mut SetupContext) + 'static) {
        use kale_ui_core::widgets::Platform;
        <crate::DefaultPlatform as Platform>::run_app(setup);
    }
}
