//! `Stack` as a `KaleLayout` running the shared [`StackLayout`]: children
//! overlap in component order, each placed by the stack's alignment.
//! Sizes are in dp, like Flex, so modifier values mean the same everywhere.

use super::flex::display_density;
use super::layout::{
    ViewGroupLayout, attach, layout_view, measure_spec, measure_view, new_layout_view,
    request_layout, resolve_size,
};
use super::{StackLayoutView, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::android::bindings::{View, ViewGroup};
use crate::android::callback::{new_callback, release_callback};
use crate::android::java::{self, with_env_checked};
use crate::widgets::box_with_bounds::publication::PendingBounds;
use crate::widgets::{self, Alignment, Modifier, NativeView, NativeViewRegistry, StackLayout};
use crate::widgets::{ContentBounds, StackWithBounds, WithModifier};
use jni::refs::IntoAuto;
use kale_core::{
    BoxedComponent, Component, ComponentId, FunctionTracker, SetupContext, Signal, StoredSignal,
};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Stack {
    modifier: Modifier,
    bounds: Option<StoredSignal<Option<ContentBounds>>>,
    surface: Option<crate::widgets::surface::SurfaceSignal>,
    children: Vec<BoxedComponent>,
    alignment: Option<Box<dyn Signal<Value = Alignment>>>,
}

struct StackState {
    layout: RefCell<StackLayout<JavaObject>>,
    view: StackLayoutView,
    /// Pixels per dp.
    density: f32,
    /// Requests a new layout when a child's modifier read during layout
    /// changes.
    tracker: FunctionTracker,
    bounds: Option<(PendingBounds, JavaObject)>,
}

impl StackState {
    /// Measures a child within `limit` (dp, `None` for no limit).
    fn measure_child(&self, view: &JavaObject, limit: (Option<f32>, Option<f32>)) -> (f32, f32) {
        let spec = |limit: Option<f32>| match limit {
            Some(size) => {
                measure_spec::make((size * self.density).floor() as i32, measure_spec::AT_MOST)
            }
            None => measure_spec::make(0, measure_spec::UNSPECIFIED),
        };
        let (width, height) = measure_view(view, spec(limit.0), spec(limit.1));
        (width as f32 / self.density, height as f32 / self.density)
    }
}

impl ViewGroupLayout for StackState {
    fn measure(&self, width_spec: i32, height_spec: i32) -> (i32, i32) {
        if measure_spec::mode(width_spec) == measure_spec::EXACTLY
            && measure_spec::mode(height_spec) == measure_spec::EXACTLY
        {
            return (
                measure_spec::size(width_spec),
                measure_spec::size(height_spec),
            );
        }
        let limit = |spec: i32| match measure_spec::mode(spec) {
            measure_spec::UNSPECIFIED => None,
            _ => Some(measure_spec::size(spec) as f32 / self.density),
        };
        let (width, height) = self.tracker.run_tracking(|| {
            self.layout
                .borrow()
                .measure((limit(width_spec), limit(height_spec)), |view, limit| {
                    self.measure_child(view, limit)
                })
        });
        (
            resolve_size((width * self.density).ceil() as i32, width_spec),
            resolve_size((height * self.density).ceil() as i32, height_spec),
        )
    }

    fn layout(&self, width: i32, height: i32) {
        let size = (width as f32 / self.density, height as f32 / self.density);
        let mut frames = Vec::new();
        let (content_width, content_height) = self.tracker.run_tracking(|| {
            self.layout.borrow().place_children(
                size,
                |view, limit| self.measure_child(view, limit),
                |view, frame| frames.push((view.clone(), frame)),
            )
        });
        let px = |dp: f32| (dp * self.density).round() as i32;
        for (view, (x, y, w, h)) in frames {
            let (left, top, right, bottom) = (px(x), px(y), px(x + w), px(y + h));
            measure_view(
                &view,
                measure_spec::make(right - left, measure_spec::EXACTLY),
                measure_spec::make(bottom - top, measure_spec::EXACTLY),
            );
            layout_view(&view, left, top, right, bottom);
        }
        if let Some((bounds, callback)) = &self.bounds
            && bounds.record(content_width, content_height)
            && !with_env_checked("View.post", |env| {
                let view_b = java::system_binding::<View>(env)?;
                view_b
                    .bind(env, self.view.as_obj())?
                    .post(env, callback.as_obj())
            })
        {
            bounds.clear();
        }
    }
}

struct ViewRegistry(Rc<StackState>);

impl NativeViewRegistry<JavaObject> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: JavaObject, modifier: Modifier) {
        let state = &self.0;
        let next = state
            .layout
            .borrow_mut()
            .insert(component_id, view.clone(), modifier);

        // Child order is drawing order: keep it in component order.
        with_env_checked("Stack.update_view", |env| {
            let view_b = java::system_binding::<View>(env)?;
            let group_b = java::system_binding::<ViewGroup>(env)?;
            let view_ref = view_b.bind(env, view.as_obj())?;
            let group_ref = group_b.bind(env, state.view.as_obj())?;
            let parent = view_ref.getParent(env)?.map(IntoAuto::auto);
            if let Some(parent) = parent.as_deref()
                && env.is_same_object(state.view.as_obj(), parent)?
            {
                group_ref.removeView(env, view.as_obj())?;
            }
            let index = match next {
                Some(next) => group_ref.indexOfChild(env, next.as_obj())?,
                None => -1,
            };
            group_ref.addViewAt(env, view.as_obj(), index)
        });
        request_layout(&state.view);
    }

    fn clear_view(&self, _component_id: ComponentId, view: JavaObject) {
        let state = &self.0;
        state.layout.borrow_mut().remove(&view);
        with_env_checked("Stack.clear_view", |env| {
            let group_b = java::system_binding::<ViewGroup>(env)?;
            group_b
                .bind(env, state.view.as_obj())?
                .removeView(env, view.as_obj())
        });
    }
}

impl widgets::Stack for Stack {
    fn new() -> Self {
        Self {
            modifier: Modifier::default(),
            bounds: None,
            surface: None,
            children: Vec::new(),
            alignment: None,
        }
    }

    fn alignment(mut self, alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self.alignment = Some(Box::new(alignment));
        self
    }

    fn surface_style(
        mut self,
        style: impl Signal<Value = crate::widgets::SurfaceStyle> + 'static,
    ) -> Self {
        self.surface = Some(Box::new(style));
        self
    }

    fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
}

impl WithModifier for Stack {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl StackWithBounds for Stack {
    fn with_bounds_signal(mut self, signal: StoredSignal<Option<ContentBounds>>) -> Self {
        self.bounds = Some(signal);
        self
    }
}

impl Component for Stack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            mut modifier,
            bounds,
            surface,
            children,
            alignment,
        } = *self;

        let view = StackLayoutView(new_layout_view(ctx));
        let tracker = ctx.create_fn_tracking({
            let view = view.clone();
            move || request_layout(&view)
        });
        let bounds = bounds.map(|signal| {
            let bounds = PendingBounds::new(ctx, signal);
            let callback = new_callback({
                let bounds = bounds.clone();
                move || bounds.publish()
            });
            ctx.on_cleanup({
                let view = view.clone();
                let callback = callback.clone();
                move || {
                    with_env_checked("View.removeCallbacks", |env| {
                        let view_b = java::system_binding::<View>(env)?;
                        let _ = view_b
                            .bind(env, view.as_obj())?
                            .removeCallbacks(env, callback.as_obj())?;
                        Ok(())
                    });
                    release_callback(&callback);
                }
            });
            (bounds, callback)
        });
        let state = Rc::new(StackState {
            layout: RefCell::new(StackLayout::with_modifier(ctx.scope(), &mut modifier)),
            view: view.clone(),
            density: display_density(ctx),
            tracker,
            bounds,
        });
        attach(ctx, &view, state.clone());

        NativeView::from_parts(
            {
                let view = view.clone();
                move |_| view
            },
            Into::into,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(surface) = surface {
            super::surface::bind(ctx, view.0.clone(), surface);
        }

        if let Some(alignment) = alignment {
            let state = state.clone();
            ctx.create_effect(move |_, _| {
                state.layout.borrow_mut().set_alignment(alignment.read());
                request_layout(&state.view);
            });
        }

        let registry: Rc<dyn NativeViewRegistry<_>> = Rc::new(ViewRegistry(state));
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}
