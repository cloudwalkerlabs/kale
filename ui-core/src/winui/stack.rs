//! `Stack` as a custom WinUI [`Panel`] running the shared [`StackLayout`]:
//! children overlap in component order, each at its fixed or measured size
//! (clamped to the stack), placed by [`Alignment`].

use super::panel::{PanelLayout, create_styled_panel};
use crate::widgets::box_with_bounds::publication::PendingBounds;
use crate::widgets::{self, Alignment, Modifier, NativeView, NativeViewRegistry, StackLayout};
use crate::widgets::{ContentBounds, StackWithBounds, WithModifier};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Controls::Panel;
use reactive_core::{
    BoxedComponent, Component, ComponentId, FunctionTracker, SetupContext, Signal, StoredSignal,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Foundation::{Rect, Size as WinSize};

pub struct Stack {
    modifier: Modifier,
    bounds: Option<StoredSignal<Option<ContentBounds>>>,
    surface: Option<crate::widgets::surface::SurfaceSignal>,
    children: Vec<BoxedComponent>,
    alignment: Option<Box<dyn Signal<Value = Alignment>>>,
}

struct StackState {
    layout: RefCell<StackLayout<super::NativeViewHandle>>,
    panel: RefCell<Option<Panel>>,
    tracker: FunctionTracker,
    bounds: Option<BoundsWatch>,
}

impl StackState {
    fn measure_child_live(
        view: &super::NativeViewHandle,
        limit: (Option<f32>, Option<f32>),
    ) -> (f32, f32) {
        let constraint = WinSize {
            Width: limit.0.unwrap_or(f32::INFINITY).max(0.0),
            Height: limit.1.unwrap_or(f32::INFINITY).max(0.0),
        };
        super::ignore_error(view.Measure(constraint));
        let desired = view.DesiredSize().unwrap_or_default();
        (desired.Width, desired.Height)
    }

    fn read_child_desired(view: &super::NativeViewHandle) -> (f32, f32) {
        let desired = view.DesiredSize().unwrap_or_default();
        (desired.Width, desired.Height)
    }

    fn invalidate(&self) {
        if let Some(panel) = self.panel.borrow().as_ref() {
            super::ignore_error(panel.InvalidateMeasure());
        }
    }
}

impl PanelLayout for StackState {
    fn measure(&self, available: WinSize) -> WinSize {
        let limit = (
            available
                .Width
                .is_finite()
                .then_some(available.Width.max(0.0)),
            available
                .Height
                .is_finite()
                .then_some(available.Height.max(0.0)),
        );
        let (width, height) = self.tracker.run_tracking(|| {
            let layout = self.layout.borrow();
            let size = layout.measure(limit, Self::measure_child_live);

            // Re-measure fixed-size children during MeasureOverride (never in
            // ArrangeOverride) so their XAML DesiredSize matches their frame.
            let mut frames = Vec::new();
            layout.layout(
                size,
                |view, _| Self::read_child_desired(view),
                |view, frame| frames.push((view.clone(), frame)),
            );
            drop(layout);
            for (view, (_, _, w, h)) in frames {
                super::ignore_error(view.Measure(WinSize {
                    Width: w.max(0.0),
                    Height: h.max(0.0),
                }));
            }
            size
        });

        WinSize {
            Width: width.ceil().max(0.0),
            Height: height.ceil().max(0.0),
        }
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        let size = (final_size.Width.max(0.0), final_size.Height.max(0.0));
        let mut frames = Vec::new();
        let (content_width, content_height) = self.tracker.run_tracking(|| {
            self.layout.borrow().place_children(
                size,
                |view, _| Self::read_child_desired(view),
                |view, frame| frames.push((view.clone(), frame)),
            )
        });

        for (view, (x, y, w, h)) in frames {
            super::ignore_error(view.Arrange(Rect {
                X: x,
                Y: y,
                Width: w.max(0.0),
                Height: h.max(0.0),
            }));
        }

        if let Some(bounds) = &self.bounds {
            bounds.record(content_width, content_height);
        }
        final_size
    }
}

struct StackRegistry(Rc<StackState>);

impl NativeViewRegistry<super::NativeViewHandle> for StackRegistry {
    fn update_view(
        &self,
        component_id: ComponentId,
        view: super::NativeViewHandle,
        modifier: Modifier,
    ) {
        let next = self
            .0
            .layout
            .borrow_mut()
            .insert(component_id, view.clone(), modifier);

        if let Some(panel) = self.0.panel.borrow().as_ref()
            && let Ok(children) = panel.Children()
        {
            let mut existing = 0;
            if children.IndexOf(&view, &mut existing).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(existing));
            }
            let mut next_idx = 0;
            if let Some(next_view) = next
                && children.IndexOf(&next_view, &mut next_idx).unwrap_or(false)
            {
                super::ignore_error(children.InsertAt(next_idx, &view));
            } else {
                super::ignore_error(children.Append(&view));
            }
        }
        self.0.invalidate();
    }

    fn clear_view(&self, _component_id: ComponentId, view: super::NativeViewHandle) {
        self.0.layout.borrow_mut().remove(&view);
        if let Some(panel) = self.0.panel.borrow().as_ref()
            && let Ok(children) = panel.Children()
        {
            let mut existing = 0;
            if children.IndexOf(&view, &mut existing).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(existing));
            }
        }
        self.0.invalidate();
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

        let panel_slot: Rc<RefCell<Option<Panel>>> = Rc::new(RefCell::new(None));
        let tracker = ctx.create_fn_tracking({
            let panel_slot = Rc::clone(&panel_slot);
            move || {
                if let Some(panel) = panel_slot.borrow().as_ref() {
                    super::ignore_error(panel.InvalidateMeasure());
                }
            }
        });

        let state = Rc::new(StackState {
            layout: RefCell::new(StackLayout::with_modifier(ctx.scope(), &mut modifier)),
            panel: RefCell::new(None),
            tracker,
            bounds: bounds.map(|signal| BoundsWatch::new(ctx, signal)),
        });

        let panel = create_styled_panel(ctx, state.clone(), surface);
        *panel_slot.borrow_mut() = Some(panel.clone());
        *state.panel.borrow_mut() = Some(panel.clone());

        ctx.on_cleanup({
            let state = Rc::clone(&state);
            let panel_slot = Rc::clone(&panel_slot);
            move || {
                state.panel.borrow_mut().take();
                panel_slot.borrow_mut().take();
            }
        });

        NativeView::from_parts(
            {
                let panel = panel.clone();
                move |_| panel
            },
            |panel| super::to_element(&panel),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(alignment) = alignment {
            let state = Rc::clone(&state);
            ctx.create_effect(move |_, _| {
                state.layout.borrow_mut().set_alignment(alignment.read());
                state.invalidate();
            });
        }

        let registry: Rc<dyn NativeViewRegistry<_>> = Rc::new(StackRegistry(state));
        for child in children {
            let registry = Rc::clone(&registry);
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&super::VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}

thread_local! {
    static BOX_BOUNDS: RefCell<HashMap<usize, PendingBounds>> = RefCell::new(HashMap::new());
}

struct BoundsWatch {
    key: usize,
    pending: PendingBounds,
}

impl BoundsWatch {
    fn new(ctx: &SetupContext, signal: StoredSignal<Option<ContentBounds>>) -> Self {
        let pending = PendingBounds::new(ctx, signal);
        static NEXT_KEY: AtomicUsize = AtomicUsize::new(0);
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        BOX_BOUNDS.with(|watches| watches.borrow_mut().insert(key, pending.clone()));
        ctx.on_cleanup(move || {
            BOX_BOUNDS.with(|watches| watches.borrow_mut().remove(&key));
        });
        Self { key, pending }
    }

    fn record(&self, width: f32, height: f32) {
        if !self.pending.record(width, height) {
            return;
        }
        // DispatcherQueue's delegate is Send. Capture only the key and
        // retrieve the local signal when the delegate runs on the UI thread.
        let key = self.key;
        let queued = DispatcherQueue::GetForCurrentThread()
            .and_then(|dispatcher| {
                dispatcher.TryEnqueue(&DispatcherQueueHandler::new(move || {
                    let pending = BOX_BOUNDS.with(|watches| watches.borrow().get(&key).cloned());
                    if let Some(pending) = pending {
                        pending.publish();
                    }
                    Ok(())
                }))
            })
            .unwrap_or(false);
        if !queued {
            self.pending.clear();
        }
    }
}
