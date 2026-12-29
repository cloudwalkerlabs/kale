use crate::Prop;
use crate::widgets::WithModifier;
use crate::widgets::accessibility::NativeAccessibility;
use crate::widgets::common_modifiers::CommonModifiers;
use crate::widgets::modifier::Modifier;
use crate::widgets::theme::{Theme, use_theme};
use kale_core::{Component, ComponentId, ContextKey, ReactiveScope, SetupContext, Signal};
use std::rc::Rc;

pub struct NativeView<BN: 'static, N: 'static> {
    pub(crate) create: Box<dyn FnOnce(&mut SetupContext) -> N>,
    on_update: Option<Box<dyn FnMut(&mut N, &ReactiveScope)>>,
    pub(crate) modifier: Modifier,
    pub(crate) registry_key: &'static ContextKey<Rc<dyn NativeViewRegistry<BN>>>,
    pub(crate) to_base: fn(N) -> BN,
    pub(crate) prop_binders: Vec<Box<dyn FnOnce(N, &mut SetupContext)>>,
    pub(crate) keyed_binders: Vec<(&'static str, Box<dyn FnOnce(N, &mut SetupContext)>)>,
}

pub trait NativeViewRegistry<V> {
    fn update_view(&self, component_id: ComponentId, view: V, modifier: Modifier);
    fn clear_view(&self, component_id: ComponentId, view: V);
}

impl<BN, N> NativeView<BN, N>
where
    BN: Clone + NativeAccessibility + 'static,
    N: Clone + 'static,
{
    pub fn setup_in_component(self, ctx: &mut SetupContext) -> N {
        let Self {
            create,
            on_update,
            modifier,
            registry_key,
            to_base,
            prop_binders,
            keyed_binders,
        } = self;

        let native_view = create(ctx);
        let accessibility = modifier.get_accessibility();
        let tooltip = modifier.get_tooltip();
        let registry = ctx.use_context(registry_key);

        if let Some(registry) = registry.read() {
            let component_id = ctx.component_id();
            let base_view = to_base(native_view.clone());
            registry.update_view(component_id, base_view.clone(), modifier);
            ctx.on_cleanup(move || registry.clear_view(component_id, base_view));
        }

        if let Some(accessibility) = accessibility {
            BN::bind_accessibility(ctx, to_base(native_view.clone()), accessibility);
        }

        if let Some(tooltip) = tooltip {
            BN::bind_tooltip(ctx, to_base(native_view.clone()), tooltip);
        }

        for binder in prop_binders {
            binder(native_view.clone(), ctx);
        }

        for (_, binder) in keyed_binders {
            binder(native_view.clone(), ctx);
        }

        if let Some(mut on_update) = on_update {
            let mut native_view = native_view.clone();
            ctx.create_effect(move |scope, _| {
                on_update(&mut native_view, scope);
            });
        }

        native_view
    }

    /// Builds a view component from its parts. Deliberately not named `new`,
    /// so it doesn't shadow the widget traits' `new` on concrete widget types.
    pub fn from_parts(
        create: impl FnOnce(&mut SetupContext) -> N + 'static,
        to_base: fn(N) -> BN,
        on_update: impl FnMut(&mut N, &ReactiveScope) + 'static,
        modifier: Modifier,
        registry_key: &'static ContextKey<Rc<dyn NativeViewRegistry<BN>>>,
    ) -> Self {
        let mut view = Self::from_factory(create, to_base, registry_key);
        view.on_update = Some(Box::new(on_update));
        view.modifier = modifier;
        view
    }

    pub(crate) fn from_factory(
        create: impl FnOnce(&mut SetupContext) -> N + 'static,
        to_base: fn(N) -> BN,
        registry_key: &'static ContextKey<Rc<dyn NativeViewRegistry<BN>>>,
    ) -> Self {
        Self {
            create: Box::new(create),
            to_base,
            on_update: None,
            modifier: Modifier::default(),
            registry_key,
            prop_binders: Vec::new(),
            keyed_binders: Vec::new(),
        }
    }

    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        self,
        prop: Prop<FrameworkType, N, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.bind_setup(move |view, ctx| {
            prop.bind(ctx, view, value);
        })
    }

    /// Registers a constructor default before the caller's property bindings.
    #[allow(dead_code)] // Used by native button backends.
    pub(crate) fn bind_first<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, N, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.prop_binders.insert(
            0,
            Box::new(move |view, ctx| {
                prop.bind(ctx, view, value);
            }),
        );
        self
    }

    pub(crate) fn bind_setup(mut self, setup: impl FnOnce(N, &mut SetupContext) + 'static) -> Self {
        self.prop_binders.push(Box::new(setup));
        self
    }

    /// Registers a named setup binder, replacing any previous binder registered
    /// under the same key (such as a theme default).
    pub(crate) fn bind_keyed(
        mut self,
        key: &'static str,
        setup: impl FnOnce(N, &mut SetupContext) + 'static,
    ) -> Self {
        let boxed: Box<dyn FnOnce(N, &mut SetupContext)> = Box::new(setup);
        if let Some((_, existing)) = self.keyed_binders.iter_mut().find(|(k, _)| *k == key) {
            *existing = boxed;
        } else {
            self.keyed_binders.push((key, boxed));
        }
        self
    }

    #[cfg(any(feature = "appkit", feature = "uikit", feature = "winui"))]
    pub(crate) fn input_colors(
        self,
        color: Prop<Self, N, crate::widgets::Color>,
        placeholder: Prop<Self, N, crate::widgets::Color>,
    ) -> Self {
        self.bind_theme_default("color", move |view, ctx, theme| {
            color.bind_if_changed(ctx, view, move || theme.read().colors.text_primary);
        })
        .bind_theme_default("placeholder_color", move |view, ctx, theme| {
            placeholder.bind_if_changed(ctx, view, move || theme.read().colors.text_secondary);
        })
    }

    /// Registers a named binder that only runs when an enclosing
    /// [`ThemeProvider`](crate::widgets::ThemeProvider) is present and no
    /// explicit prop has replaced `key`.
    pub(crate) fn bind_theme_default(
        self,
        key: &'static str,
        setup: impl FnOnce(N, &mut SetupContext, Rc<dyn Signal<Value = Theme>>) + 'static,
    ) -> Self {
        self.bind_keyed(key, move |view, ctx| {
            if let Some(theme) = use_theme(ctx) {
                setup(view, ctx, theme);
            }
        })
    }
}

impl<BN, N> WithModifier for NativeView<BN, N>
where
    N: Clone + 'static,
    BN: Clone + 'static,
{
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl<BN, N> Component for NativeView<BN, N>
where
    N: Clone + 'static,
    BN: Clone + NativeAccessibility + 'static,
{
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (*self).setup_in_component(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn caller_binding_runs_after_constructor_default() {
        static REGISTRY: ContextKey<Rc<dyn NativeViewRegistry<()>>> = ContextKey::new();
        const VALUE: Prop<(), Rc<Cell<i32>>, i32> = Prop::new(|view, value| view.set(value));

        let scope = ReactiveScope::new();
        let mut ctx = SetupContext::new_root(&scope);
        let view = NativeView::from_parts(
            |_| Rc::new(Cell::new(0)),
            |_| (),
            |_, _| {},
            Modifier::default(),
            &REGISTRY,
        )
        .bind(VALUE, 2)
        .bind_first(VALUE, 1)
        .setup_in_component(&mut ctx);

        assert_eq!(view.get(), 2);
    }

    #[test]
    fn from_factory_registers_binds_and_cleans_up() {
        use std::cell::RefCell;

        struct RecordingRegistry {
            events: RefCell<Vec<(&'static str, ComponentId)>>,
        }

        impl NativeViewRegistry<()> for RecordingRegistry {
            fn update_view(&self, component_id: ComponentId, _view: (), _modifier: Modifier) {
                self.events.borrow_mut().push(("update", component_id));
            }

            fn clear_view(&self, component_id: ComponentId, _view: ()) {
                self.events.borrow_mut().push(("clear", component_id));
            }
        }

        static REGISTRY: ContextKey<Rc<dyn NativeViewRegistry<()>>> = ContextKey::new();
        const VALUE: Prop<(), Rc<Cell<i32>>, i32> = Prop::new(|view, value| view.set(value));

        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let registry = Rc::new(RecordingRegistry {
            events: RefCell::new(Vec::new()),
        });
        ctx.set_static_context(
            &REGISTRY,
            registry.clone() as Rc<dyn NativeViewRegistry<()>>,
        );

        let signal = ctx.create_signal(10);
        let cleaned = Rc::new(Cell::new(false));
        let cleaned_flag = cleaned.clone();
        let captured = Rc::new(RefCell::new(None));
        let captured_ref = captured.clone();

        let child_id = ctx.child(
            NativeView::from_factory(
                move |ctx| {
                    let handle = Rc::new(Cell::new(0));
                    ctx.on_cleanup(move || cleaned_flag.set(true));
                    *captured_ref.borrow_mut() = Some(handle.clone());
                    handle
                },
                |_| (),
                &REGISTRY,
            )
            .bind(VALUE, signal.clone()),
        );

        let handle = captured.borrow().clone().unwrap();
        assert_eq!(handle.get(), 10);
        assert_eq!(*registry.events.borrow(), vec![("update", child_id)]);

        signal.update(42);
        scope.tick(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        assert_eq!(handle.get(), 42);

        scope.dispose_component(child_id);
        assert!(cleaned.get());
        assert_eq!(
            *registry.events.borrow(),
            vec![("update", child_id), ("clear", child_id)]
        );
    }
}
