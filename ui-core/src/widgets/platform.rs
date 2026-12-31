use super::{
    Button, Canvas, Divider, Flex, Image, ImageCodec, Label, List, NativeViewRegistry, Picker,
    Pressable, ProgressIndicator, ScrollView, Slider, Stack, TextInput, Toggle, Window,
};
use kale_core::{ContextKey, SetupContext};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppLifecycle {
    Active,
    Inactive,
    Background,
}

/// Foreground state of the native host containing the component tree.
pub static APP_LIFECYCLE: ContextKey<AppLifecycle> = ContextKey::new();

#[cfg(any(feature = "android", feature = "uikit"))]
pub(crate) use mobile_lifecycle::{HostLifecycle, MobileLifecycle};

#[cfg(any(test, feature = "android", feature = "uikit"))]
mod mobile_lifecycle {
    use super::{APP_LIFECYCLE, AppLifecycle, Rc, SetupContext};
    use kale_core::StoredSignal;
    use std::cell::Cell;

    pub(crate) struct MobileLifecycle {
        signal: StoredSignal<AppLifecycle>,
        active: Cell<usize>,
        inactive: Cell<usize>,
    }

    impl MobileLifecycle {
        pub(crate) fn new(ctx: &SetupContext) -> Rc<Self> {
            Rc::new(Self {
                signal: ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Background),
                active: Cell::new(0),
                inactive: Cell::new(0),
            })
        }

        pub(crate) fn host(self: &Rc<Self>, ctx: &SetupContext) -> HostLifecycle {
            let host = HostLifecycle {
                app: self.clone(),
                signal: ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Background),
                current: Cell::new(AppLifecycle::Background),
            };
            host.update(AppLifecycle::Inactive);
            host
        }

        fn count(&self, state: AppLifecycle) -> Option<&Cell<usize>> {
            match state {
                AppLifecycle::Active => Some(&self.active),
                AppLifecycle::Inactive => Some(&self.inactive),
                AppLifecycle::Background => None,
            }
        }
    }

    pub(crate) struct HostLifecycle {
        app: Rc<MobileLifecycle>,
        signal: StoredSignal<AppLifecycle>,
        current: Cell<AppLifecycle>,
    }

    impl HostLifecycle {
        pub(crate) fn update(&self, value: AppLifecycle) {
            let prior = self.current.replace(value);
            if prior == value {
                return;
            }
            if let Some(count) = self.app.count(prior) {
                count.set(count.get() - 1);
            }
            if let Some(count) = self.app.count(value) {
                count.set(count.get() + 1);
            }
            let aggregate = if self.app.active.get() != 0 {
                AppLifecycle::Active
            } else if self.app.inactive.get() != 0 {
                AppLifecycle::Inactive
            } else {
                AppLifecycle::Background
            };
            self.app.signal.update_if_changes(aggregate);
            self.signal.update_if_changes(value);
        }
    }

    impl Drop for HostLifecycle {
        fn drop(&mut self) {
            self.update(AppLifecycle::Background);
        }
    }

    #[cfg(test)]
    #[test]
    fn app_lifecycle_follows_the_most_active_host() {
        use kale_core::ReactiveScope;

        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let mobile = MobileLifecycle::new(&root);
        let state = root.use_context(&APP_LIFECYCLE).unwrap();
        assert_eq!(state.read(), AppLifecycle::Background);

        let (_, first) = scope.setup_child(root.component_id(), |ctx| mobile.host(ctx));
        let (_, second) = scope.setup_child(root.component_id(), |ctx| mobile.host(ctx));
        assert_eq!(state.read(), AppLifecycle::Inactive);
        first.update(AppLifecycle::Active);
        assert_eq!(state.read(), AppLifecycle::Active);
        second.update(AppLifecycle::Background);
        assert_eq!(state.read(), AppLifecycle::Active);
        drop(first);
        assert_eq!(state.read(), AppLifecycle::Background);
    }
}

pub trait Platform: 'static {
    type NativeViewHandle: Clone + 'static;

    type ImageCodec: ImageCodec;
    type Button: Button;
    type Canvas: Canvas;
    type Pressable: Pressable;
    type Divider: Divider;
    type Label: Label;
    type Image: Image<NativeHandle = <Self::ImageCodec as ImageCodec>::NativeHandle>;
    type ProgressIndicator: ProgressIndicator;
    type TextInput: TextInput;
    type SecureInput: super::SecureInput;
    type Slider: Slider;
    type Toggle: Toggle;
    type Picker: Picker;
    type ScrollView: ScrollView;
    type Stack: Stack;
    type Window: Window;
    type List: List;
    type Flex: Flex;

    fn native_view_registry_key()
    -> &'static ContextKey<Rc<dyn NativeViewRegistry<Self::NativeViewHandle>>>;

    /// Start the platform's main loop, call `setup` to build the component
    /// tree, then block until the application exits.
    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static);

    /// Replaces the Android activity's back handler. Register during setup or
    /// while the activity is active on the UI thread. Return `true` to consume
    /// back or `false` to let the native dispatcher continue. Other backends
    /// ignore this hook.
    ///
    /// # Migration
    ///
    /// Call Android's registration API directly under `#[cfg(target_os = "android")]`:
    ///
    /// ```ignore
    /// #[cfg(target_os = "android")]
    /// kale::platform::android::register_back_handler(move || {
    ///     // Return `true` to consume Back, or `false` to let Android handle it.
    ///     false
    /// });
    /// ```
    ///
    /// For handlers tied to a component's lifetime, use
    /// `kale::platform::android::register_scoped_back_handler(ctx, ...)`.
    ///
    /// This shared trait method and its empty non-Android implementations are
    /// deprecated in `0.7.0` and planned for removal in `0.8.0`.
    #[deprecated(
        since = "0.7.0",
        note = "Android-only hook; use `kale::platform::android::register_back_handler` (or `register_scoped_back_handler`) under `#[cfg(target_os = \"android\")]`. Planned for removal in 0.8.0."
    )]
    fn register_back_handler(on_back: impl FnMut() -> bool + 'static);
}
