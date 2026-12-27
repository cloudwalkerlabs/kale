//! App and scene lifecycle.
//!
//! [`run_app`] stores the setup function and calls `UIApplicationMain` with
//! `KaleAppDelegate`. Every connecting `UIWindowScene` gets its own
//! component subtree, built by the setup function in
//! `scene:willConnectToSession:options:` and disposed in `sceneDidDisconnect:`.
//! Ticks run on the GCD main queue (see `crate::apple::app_loop`).

use super::ui::WINDOW_SCENE;
use crate::apple::app_loop::{AppLoop, TICK_WAKER, tick_now};
use crate::widgets::{AppLifecycle, HostLifecycle, MobileLifecycle};
use kale_core::{ComponentId, ReactiveScope, SetupContext};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSSet, NSString, NSUserActivity};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIOpenURLContext, UIResponder, UIScene,
    UISceneConfiguration, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIWindowScene,
    UIWindowSceneDelegate,
};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

/// Name of the scene configuration returned by `KaleAppDelegate`; matches
/// the one the generated Info.plist declares.
const SCENE_CONFIGURATION_NAME: &str = "Default Configuration";

type BoxedSetup = Box<dyn FnOnce(&mut SetupContext)>;

enum AppSetup {
    /// Runs for the first scene only.
    Once(Option<BoxedSetup>),
    /// Runs for every scene that connects.
    Reconnectable(Rc<dyn Fn(&mut SetupContext)>),
}

thread_local! {
    static APP: OnceCell<AppState> = const { OnceCell::new() };
    static STATE_SETUP: RefCell<Option<BoxedSetup>> = const { RefCell::new(None) };
    static APP_SETUP: RefCell<Option<AppSetup>> = const { RefCell::new(None) };
}

fn take_setup() -> Option<BoxedSetup> {
    APP_SETUP.with(|setup| match setup.borrow_mut().as_mut()? {
        AppSetup::Once(setup) => setup.take(),
        AppSetup::Reconnectable(setup) => {
            let setup = setup.clone();
            let setup: BoxedSetup = Box::new(move |ctx| setup(ctx));
            Some(setup)
        }
    })
}

/// Starts UIKit and never returns. Must be called on the main thread, e.g.
/// from an `extern "C"` function that the Xcode host's `main()` calls.
///
/// `setup` builds the component tree for the first scene that connects. It is
/// `FnOnce`, so if iOS later disconnects that scene (it may do so to reclaim
/// memory while the app is in the background) and connects a new one, there
/// is nothing to rebuild it with and the new scene stays empty. Use
/// [`run_app_reconnectable`] to rebuild the tree for every scene.
pub fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) -> ! {
    start(AppSetup::Once(Some(Box::new(setup))), |_| {})
}

/// Like [`run_app`], but runs `setup` again for every scene that connects,
/// so the UI is rebuilt after iOS disconnects and reconnects the scene.
pub fn run_app_reconnectable(setup: impl Fn(&mut SetupContext) + 'static) -> ! {
    run_app_with_state(|_| {}, setup)
}

/// Builds app state once and mounts each scene as a child of that state.
/// Values provided as contexts in `state` are visible in each scene setup.
pub fn run_app_with_state(
    state: impl FnOnce(&mut SetupContext) + 'static,
    view: impl Fn(&mut SetupContext) + 'static,
) -> ! {
    start(AppSetup::Reconnectable(Rc::new(view)), state)
}

fn start(setup: AppSetup, state: impl FnOnce(&mut SetupContext) + 'static) -> ! {
    let mtm = MainThreadMarker::new().expect("run_app must be called on the main thread");
    crate::apple::notifications::prepare();
    super::inter_app::prepare();
    APP_SETUP.with(|slot| *slot.borrow_mut() = Some(setup));
    STATE_SETUP.with(|slot| *slot.borrow_mut() = Some(Box::new(state)));

    // UIKit looks both classes up by name, so register them first.
    let _ = KaleSceneDelegate::class();
    let delegate_class = NSString::from_class(KaleAppDelegate::class());
    UIApplication::main(None, Some(&delegate_class), mtm)
}

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and this class does
    // not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleAppDelegate"]
    struct KaleAppDelegate;

    unsafe impl NSObjectProtocol for KaleAppDelegate {}

    unsafe impl UIApplicationDelegate for KaleAppDelegate {
        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            _application: &UIApplication,
            _launch_options: Option<&AnyObject>,
        ) -> bool {
            true
        }

        /// Hands every new session to `KaleSceneDelegate`, so the scene
        /// delegate is used even if the Info.plist names no delegate class.
        #[unsafe(method_id(application:configurationForConnectingSceneSession:options:))]
        fn configuration_for_connecting_scene_session(
            &self,
            _application: &UIApplication,
            session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) -> Retained<UISceneConfiguration> {
            let configuration = UISceneConfiguration::configurationWithName_sessionRole(
                Some(&NSString::from_str(SCENE_CONFIGURATION_NAME)),
                &session.role(),
                self.mtm(),
            );
            // SAFETY: the class is a UIResponder conforming to
            // UIWindowSceneDelegate, as UIKit requires.
            unsafe { configuration.setDelegateClass(Some(KaleSceneDelegate::class())) };
            configuration
        }
    }
);

struct AppState {
    app_loop: Rc<AppLoop>,
    root: ComponentId,
    scope: ReactiveScope,
    lifecycle: Rc<MobileLifecycle>,
}

struct SceneState {
    app_loop: Rc<AppLoop>,
    root: ComponentId,
    scope: ReactiveScope,
    lifecycle: Rc<HostLifecycle>,
}

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and this class does
    // not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSceneDelegate"]
    #[ivars = RefCell<Option<SceneState>>]
    struct KaleSceneDelegate;

    impl KaleSceneDelegate {
        // UIKit creates the delegate with `alloc`/`init`; the ivars must be
        // initialised here.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(RefCell::new(None));
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl NSObjectProtocol for KaleSceneDelegate {}

    unsafe impl UISceneDelegate for KaleSceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn scene_will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            options: &UISceneConnectionOptions,
        ) {
            if let Some(response) = options.notificationResponse() {
                crate::apple::notifications::scene_response(&response);
            }
            // On newer iOS versions, URLContexts / userActivities can be nil
            // despite being annotated nonnull in UIKit headers.
            let url_contexts: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };
            if let Some(url_contexts) = url_contexts {
                super::inter_app::handle_url_contexts(&url_contexts);
            }
            let user_activities: Option<Retained<NSSet<NSUserActivity>>> =
                unsafe { msg_send![options, userActivities] };
            if let Some(user_activities) = user_activities {
                for activity in user_activities.iter() {
                    super::inter_app::handle_user_activity(&activity);
                }
            }
            self.connect(scene);
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn scene_open_url_contexts(
            &self,
            _scene: &UIScene,
            url_contexts: &NSSet<UIOpenURLContext>,
        ) {
            super::inter_app::handle_url_contexts(url_contexts);
        }

        #[unsafe(method(scene:continueUserActivity:))]
        fn scene_continue_user_activity(&self, _scene: &UIScene, user_activity: &NSUserActivity) {
            super::inter_app::handle_user_activity(user_activity);
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn scene_did_disconnect(&self, _scene: &UIScene) {
            self.disconnect();
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            self.lifecycle_changed(AppLifecycle::Inactive);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn did_become_active(&self, _scene: &UIScene) {
            self.lifecycle_changed(AppLifecycle::Active);
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            self.lifecycle_changed(AppLifecycle::Inactive);
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn did_enter_background(&self, _scene: &UIScene) {
            self.lifecycle_changed(AppLifecycle::Background);
        }
    }

    unsafe impl UIWindowSceneDelegate for KaleSceneDelegate {}
);

impl KaleSceneDelegate {
    fn connect(&self, scene: &UIScene) {
        let Some(window_scene) = scene.downcast_ref::<UIWindowScene>() else {
            tracing::warn!("ignoring a scene that is not a UIWindowScene");
            return;
        };

        let Some(setup) = take_setup() else {
            tracing::error!(
                "scene reconnected but the setup function was already used; \
                 start the app with run_app_reconnectable to rebuild the UI"
            );
            return;
        };

        // A delegate serves one scene, but be safe if UIKit reuses it.
        self.disconnect();

        let (scope, app_loop, app_root, app_lifecycle) = APP.with(|app| {
            let app = app.get_or_init(|| {
                let scope = ReactiveScope::default();
                let app_loop = Rc::new(AppLoop::new(scope.clone(), self.mtm()));
                let mut ctx = SetupContext::new_root(&scope);
                ctx.set_static_context(&TICK_WAKER, app_loop.waker());
                crate::apple::notifications::install(&ctx);
                super::inter_app::install(&ctx);
                let lifecycle = MobileLifecycle::new(&ctx);
                let state = STATE_SETUP.with(|slot| slot.borrow_mut().take());
                if let Some(state) = state {
                    state(&mut ctx);
                }
                AppState {
                    app_loop,
                    scope,
                    root: ctx.component_id(),
                    lifecycle,
                }
            });
            (
                app.scope.clone(),
                app.app_loop.clone(),
                app.root,
                app.lifecycle.clone(),
            )
        });
        let (root, lifecycle) = scope.setup_child(app_root, |ctx| {
            let lifecycle = Rc::new(app_lifecycle.host(ctx));
            ctx.set_static_context(&WINDOW_SCENE, window_scene.retain());
            setup(ctx);
            lifecycle
        });
        app_loop.schedule_tick();

        self.ivars().replace(Some(SceneState {
            app_loop,
            root,
            scope,
            lifecycle,
        }));
    }

    fn lifecycle_changed(&self, value: AppLifecycle) {
        let Some((lifecycle, scope, waker)) = self.ivars().borrow().as_ref().map(|state| {
            (
                state.lifecycle.clone(),
                state.scope.clone(),
                state.app_loop.waker(),
            )
        }) else {
            return;
        };
        lifecycle.update(value);
        if value == AppLifecycle::Background {
            tick_now(&scope, &waker);
        }
    }

    fn disconnect(&self) {
        // Release the borrow before running cleanups, which are user code.
        let state = self.ivars().borrow_mut().take();
        if let Some(state) = state {
            state.scope.dispose_component(state.root);
        }
    }
}
