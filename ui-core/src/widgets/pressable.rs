use super::{Modifier, NativeView, WithModifier};
use crate::Prop;
use reactive_core::{Component, SetupContext, Signal};
use std::cell::RefCell;
use std::rc::Rc;

/// A native button with custom display content. Make the content decorative
/// or informational, and place other interactive controls beside the button.
pub trait Pressable: Component + WithModifier + Sized + 'static {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self;

    /// Controls native activation and accessibility. Defaults to enabled.
    /// Use the same signal to style disabled custom content.
    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;

    /// Exposes application-owned selection to assistive technology. Defaults
    /// to unselected. Use a signal in the custom content to style selection.
    /// Activation leaves the selection unchanged unless the callback updates it.
    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self;
}

type EnabledSignal = Rc<RefCell<Option<Box<dyn Signal<Value = bool>>>>>;

pub struct NativePressable<BN: 'static, N: 'static> {
    view: NativeView<BN, N>,
    enabled: EnabledSignal,
}

impl<BN: Clone, N: Clone> NativePressable<BN, N> {
    pub fn from_view(view: NativeView<BN, N>) -> Self {
        Self {
            view,
            enabled: EnabledSignal::default(),
        }
    }

    pub(crate) fn with_handler(
        on_press: impl Fn() + 'static,
        create_view: impl FnOnce(Box<dyn Fn()>) -> NativeView<BN, N>,
    ) -> Self {
        let enabled = EnabledSignal::default();
        let current = enabled.clone();
        let view = create_view(Box::new(move || {
            // A native event can arrive before the enabled binding's next tick.
            if is_enabled(&current) {
                on_press();
            }
        }));
        Self { view, enabled }
    }
}

impl<BN: Clone + super::NativeAccessibility, N: Clone> NativePressable<BN, N> {
    pub fn setup_in_component(self, ctx: &mut SetupContext) -> N {
        self.view.setup_in_component(ctx)
    }

    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, N, ValueType>,
        signal: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, signal);
        self
    }

    pub(crate) fn bind_enabled(
        self,
        enabled: impl Signal<Value = bool> + 'static,
        setter: fn(&N, bool),
    ) -> Self {
        self.enabled.replace(Some(Box::new(enabled)));
        let current = self.enabled.clone();
        self.bind_state("enabled", move || is_enabled(&current), setter)
    }

    pub(crate) fn bind_state(
        mut self,
        key: &'static str,
        signal: impl Signal<Value = bool> + 'static,
        setter: fn(&N, bool),
    ) -> Self {
        self.view = self.view.bind_keyed(key, move |view, ctx| {
            Prop::<Self, _, _>::new(setter).bind_if_changed(ctx, view, signal);
        });
        self
    }
}

fn is_enabled(enabled: &EnabledSignal) -> bool {
    enabled.borrow().as_ref().is_none_or(|signal| signal.read())
}

impl<BN: Clone + super::NativeAccessibility, N: Clone> Component for NativePressable<BN, N> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        self.setup_in_component(ctx);
    }
}

impl<BN: Clone, N: Clone> WithModifier for NativePressable<BN, N> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

#[cfg(any(feature = "appkit", feature = "uikit"))]
pub(crate) fn available_space(width: f64, height: f64) -> taffy::Size<taffy::AvailableSpace> {
    let axis = |length: f64| {
        if length > 0.0 && length < f32::MAX as f64 {
            taffy::AvailableSpace::Definite(length as f32)
        } else {
            taffy::AvailableSpace::MaxContent
        }
    };
    taffy::Size {
        width: axis(width),
        height: axis(height),
    }
}
