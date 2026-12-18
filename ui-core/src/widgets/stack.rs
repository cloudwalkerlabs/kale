use crate::widgets::common_modifiers::PADDINGS_KEY;
use crate::widgets::{CommonModifiers, EdgeInsets, Modifier, SizeSpec};
use reactive_core::{Component, ComponentId, ReactiveScope, Signal};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    TopLeading,
    Top,
    TopTrailing,
    Leading,
    #[default]
    Center,
    Trailing,
    BottomLeading,
    Bottom,
    BottomTrailing,
}

impl Signal for Alignment {
    type Value = Self;

    fn read(&self) -> Self::Value {
        *self
    }
}

pub trait Stack: Component + Sized + 'static {
    fn new() -> Self;
    fn alignment(self, alignment: impl Signal<Value = Alignment> + 'static) -> Self;
    fn child(self, child: impl Component + 'static) -> Self;
    fn surface_style(self, style: impl Signal<Value = super::SurfaceStyle> + 'static) -> Self;
}

impl Alignment {
    /// Where a `child`-sized box sits inside a `container`-sized one, as the
    /// offset of its top-leading corner. Leading is left: right-to-left
    /// layouts are not handled yet.
    pub fn offset(self, container: (f32, f32), child: (f32, f32)) -> (f32, f32) {
        use Alignment::*;
        let free = |container: f32, child: f32| (container - child).max(0.0);
        let x = match self {
            TopLeading | Leading | BottomLeading => 0.0,
            Top | Center | Bottom => free(container.0, child.0) / 2.0,
            TopTrailing | Trailing | BottomTrailing => free(container.0, child.0),
        };
        let y = match self {
            TopLeading | Top | TopTrailing => 0.0,
            Leading | Center | Trailing => free(container.1, child.1) / 2.0,
            BottomLeading | Bottom | BottomTrailing => free(container.1, child.1),
        };
        (x, y)
    }
}

struct StackChild<V> {
    component: ComponentId,
    view: V,
    modifier: Modifier,
}

#[derive(Clone)]
pub(crate) struct StackPadding(Option<Rc<dyn Signal<Value = EdgeInsets>>>);

impl StackPadding {
    pub(crate) fn take_from(modifier: &mut Modifier) -> Self {
        // Stack measures and places with its own padding. Keep that padding out
        // of the modifier passed to the parent, which may also apply padding.
        Self(modifier.take(&PADDINGS_KEY))
    }

    fn read(&self) -> EdgeInsets {
        self.0
            .as_ref()
            .map_or_else(EdgeInsets::default, |padding| padding.read())
    }

    pub(crate) fn content_frame(&self, (width, height): (f32, f32)) -> (f32, f32, f32, f32) {
        let padding = self.read();
        let left = (padding.left as f32).min(width);
        let top = (padding.top as f32).min(height);
        (
            left,
            top,
            (width - left - padding.right as f32).max(0.0),
            (height - top - padding.bottom as f32).max(0.0),
        )
    }
}

/// The children of a native Stack and the layout every backend shares: each
/// child gets its fixed size from its modifier, or its own measured size,
/// clamped by its `min_size` / `max_size` modifiers (`min` beats `max`) and
/// finally capped at the stack's own size (`limit` beats `min`); the stack is
/// as large as its largest child plus its padding; and each child is placed by the stack's
/// [`Alignment`]. Children are kept in component order, which is drawing order:
/// later ones are on top.
///
/// Modifier signals are read while measuring, so backends call it under a
/// `FunctionTracker` to relayout when one changes.
pub struct StackLayout<V> {
    scope: ReactiveScope,
    children: Vec<StackChild<V>>,
    padding: StackPadding,
    alignment: Alignment,
}

impl<V: Clone + PartialEq> StackLayout<V> {
    pub fn new(scope: ReactiveScope) -> Self {
        Self::with_modifier(scope, &mut Modifier::default())
    }

    pub(crate) fn with_modifier(scope: ReactiveScope, modifier: &mut Modifier) -> Self {
        Self {
            scope,
            children: Vec::new(),
            padding: StackPadding::take_from(modifier),
            alignment: Alignment::default(),
        }
    }

    pub fn alignment(&self) -> Alignment {
        self.alignment
    }

    pub fn set_alignment(&mut self, alignment: Alignment) {
        self.alignment = alignment;
    }

    /// Adds `view`, or replaces the view of `component`. Returns the child
    /// it now sits before, if any, so the backend can insert the native view
    /// at the same place.
    pub fn insert(&mut self, component: ComponentId, view: V, modifier: Modifier) -> Option<V> {
        self.children.retain(|c| c.component != component);
        let index = self.children.partition_point(|c| {
            self.scope
                .compare_components(c.component, component)
                .is_lt()
        });
        self.children.insert(
            index,
            StackChild {
                component,
                view,
                modifier,
            },
        );
        self.children.get(index + 1).map(|c| c.view.clone())
    }

    pub fn remove(&mut self, view: &V) {
        self.children.retain(|c| c.view != *view);
    }

    pub fn views(&self) -> impl Iterator<Item = &V> {
        self.children.iter().map(|c| &c.view)
    }

    /// The size of each child, given the most the stack offers on each axis
    /// (`None`: no limit). `measure` gets a child and the same limits.
    fn child_sizes(
        &self,
        limit: (Option<f32>, Option<f32>),
        mut measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
    ) -> Vec<(f32, f32)> {
        // Resolve one axis into `(min, max)` with precedence:
        // `min` beats `max`, and the stack's own `axis_limit` beats both.
        let resolve_bounds = |min_spec: SizeSpec,
                              max_spec: SizeSpec,
                              axis_limit: Option<f32>|
         -> (f32, Option<f32>) {
            let cap = |size: f32| axis_limit.map_or(size, |l| size.min(l));
            let min = match min_spec {
                SizeSpec::Fixed(m) => cap(m as f32),
                SizeSpec::Unspecified => 0.0,
            };
            let max = match max_spec {
                SizeSpec::Fixed(m) => Some(cap((m as f32).max(min))),
                SizeSpec::Unspecified => axis_limit,
            };
            (min, max)
        };
        let clamp = |size: f32, (min, max): (f32, Option<f32>)| {
            let size = max.map_or(size, |m| size.min(m));
            size.max(min)
        };
        self.children
            .iter()
            .map(|child| {
                let (width, height) = child.modifier.get_size().read();
                let (min_width, min_height) = child.modifier.get_min_size().read();
                let (max_width, max_height) = child.modifier.get_max_size().read();
                let bounds_w = resolve_bounds(min_width, max_width, limit.0);
                let bounds_h = resolve_bounds(min_height, max_height, limit.1);
                let fixed = |spec, bounds| match spec {
                    SizeSpec::Fixed(size) => Some(clamp(size as f32, bounds)),
                    SizeSpec::Unspecified => None,
                };
                let fixed_width = fixed(width, bounds_w);
                let fixed_height = fixed(height, bounds_h);
                let measured = if fixed_width.is_some() && fixed_height.is_some() {
                    (0.0, 0.0)
                } else {
                    measure(
                        &child.view,
                        (fixed_width.or(bounds_w.1), fixed_height.or(bounds_h.1)),
                    )
                };
                (
                    fixed_width.unwrap_or_else(|| clamp(measured.0, bounds_w)),
                    fixed_height.unwrap_or_else(|| clamp(measured.1, bounds_h)),
                )
            })
            .collect()
    }

    /// The stack's natural size, including its padding and capped at `limit`.
    pub fn measure(
        &self,
        limit: (Option<f32>, Option<f32>),
        measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
    ) -> (f32, f32) {
        let padding = self.padding.read();
        let horizontal = padding.left as f32 + padding.right as f32;
        let vertical = padding.top as f32 + padding.bottom as f32;
        let inner_limit = (
            limit.0.map(|width| (width - horizontal).max(0.0)),
            limit.1.map(|height| (height - vertical).max(0.0)),
        );
        let (width, height) = self
            .child_sizes(inner_limit, measure)
            .into_iter()
            .fold((0.0_f32, 0.0_f32), |(w, h), (cw, ch)| {
                (w.max(cw), h.max(ch))
            });
        (
            (width + horizontal).min(limit.0.unwrap_or(f32::INFINITY)),
            (height + vertical).min(limit.1.unwrap_or(f32::INFINITY)),
        )
    }

    /// Places every child inside a stack of `size`: `place` gets each view
    /// with its frame as `(x, y, width, height)`.
    pub fn layout(
        &self,
        size: (f32, f32),
        measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
        place: impl FnMut(&V, (f32, f32, f32, f32)),
    ) {
        self.place_children(size, measure, place);
    }

    /// Places children and returns the size of the same padded content area.
    pub(crate) fn place_children(
        &self,
        size: (f32, f32),
        measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
        mut place: impl FnMut(&V, (f32, f32, f32, f32)),
    ) -> (f32, f32) {
        let (left, top, width, height) = self.padding.content_frame(size);
        let sizes = self.child_sizes((Some(width), Some(height)), measure);
        for (child, child_size) in self.children.iter().zip(sizes) {
            let (x, y) = self.alignment.offset((width, height), child_size);
            place(&child.view, (left + x, top + y, child_size.0, child_size.1));
        }
        (width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::CommonModifiers;
    use reactive_core::SetupContext;

    #[test]
    fn alignment_offsets() {
        let container = (100.0, 50.0);
        let child = (20.0, 10.0);
        assert_eq!(Alignment::TopLeading.offset(container, child), (0.0, 0.0));
        assert_eq!(Alignment::Center.offset(container, child), (40.0, 20.0));
        assert_eq!(
            Alignment::BottomTrailing.offset(container, child),
            (80.0, 40.0)
        );
        assert_eq!(Alignment::Top.offset(container, child), (40.0, 0.0));
        assert_eq!(Alignment::Trailing.offset(container, child), (80.0, 20.0));
        // A child larger than the stack starts at its corner.
        assert_eq!(Alignment::Center.offset(child, container), (0.0, 0.0));
    }

    /// Three sibling components under one root, in order. The contexts keep
    /// them alive.
    fn components() -> (ReactiveScope, Vec<SetupContext>, Vec<ComponentId>) {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let mut contexts: Vec<_> = (0..3).map(|_| root.new_child()).collect();
        contexts.push(root);
        let ids = contexts[..3].iter().map(|c| c.component_id()).collect();
        (scope, contexts, ids)
    }

    #[test]
    fn padding_is_owned_by_the_stack_and_counted_once() {
        let (scope, _contexts, ids) = components();
        let padding = scope.create_signal(EdgeInsets {
            top: 3,
            right: 7,
            bottom: 5,
            left: 11,
        });
        let mut modifier = Modifier::new().paddings(padding.clone()).width(80usize);
        let mut stack = StackLayout::with_modifier(scope, &mut modifier);
        stack.set_alignment(Alignment::TopLeading);
        stack.insert(ids[0], "child", Modifier::new());
        assert_eq!(modifier.get_paddings().read(), None);
        assert_eq!(modifier.get_size().read().0, SizeSpec::Fixed(80));

        assert_eq!(
            stack.measure((Some(100.0), None), |_, limit| {
                assert_eq!(limit, (Some(82.0), None));
                (20.0, 30.0)
            }),
            (38.0, 38.0)
        );
        let inner = stack.place_children(
            (100.0, 50.0),
            |_, limit| {
                assert_eq!(limit, (Some(82.0), Some(42.0)));
                (20.0, 30.0)
            },
            |_, frame| assert_eq!(frame, (11.0, 3.0, 20.0, 30.0)),
        );
        assert_eq!(inner, (82.0, 42.0));

        padding.update(EdgeInsets::all(16));
        assert_eq!(
            stack.measure((Some(10.0), Some(12.0)), |_, _| (20.0, 30.0)),
            (10.0, 12.0)
        );
        let inner = stack.place_children(
            (10.0, 12.0),
            |_, _| (20.0, 30.0),
            |_, frame| assert_eq!(frame, (10.0, 12.0, 0.0, 0.0)),
        );
        assert_eq!(inner, (0.0, 0.0));
    }

    #[test]
    fn children_stay_in_component_order() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        assert_eq!(stack.insert(ids[2], "c", Modifier::default()), None);
        assert_eq!(stack.insert(ids[0], "a", Modifier::default()), Some("c"));
        assert_eq!(stack.insert(ids[1], "b", Modifier::default()), Some("c"));
        assert_eq!(stack.views().copied().collect::<Vec<_>>(), ["a", "b", "c"]);

        stack.remove(&"b");
        assert_eq!(stack.insert(ids[1], "b2", Modifier::default()), Some("c"));
        assert_eq!(stack.views().copied().collect::<Vec<_>>(), ["a", "b2", "c"]);
    }

    #[test]
    fn measures_to_the_largest_child_and_places_by_alignment() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        stack.insert(ids[0], "big", Modifier::new().sized(80usize, 40usize));
        stack.insert(ids[1], "text", Modifier::default());
        stack.insert(ids[2], "wide", Modifier::new().width(300usize));

        let measure = |view: &&str, limit: (Option<f32>, Option<f32>)| match *view {
            "text" => (30.0, 12.0),
            // Fills what it is offered.
            _ => (limit.0.unwrap_or(10.0), 6.0),
        };
        assert_eq!(stack.measure((None, None), measure), (300.0, 40.0));
        assert_eq!(stack.measure((Some(100.0), None), measure), (100.0, 40.0));

        stack.set_alignment(Alignment::BottomTrailing);
        let mut frames = Vec::new();
        stack.layout((100.0, 40.0), measure, |view, frame| {
            frames.push((*view, frame))
        });
        assert_eq!(
            frames,
            [
                ("big", (20.0, 0.0, 80.0, 40.0)),
                ("text", (70.0, 28.0, 30.0, 12.0)),
                // Its fixed width is clamped to the stack's.
                ("wide", (0.0, 34.0, 100.0, 6.0)),
            ]
        );
    }

    #[test]
    fn clamps_fixed_dimension_before_measuring_wrapping_child() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        stack.insert(ids[0], "wrapping", Modifier::new().width(300usize));

        // A wrapping child whose height increases as its width shrinks:
        // 300px wide fits on 1 line (20px), 100px wide wraps to 3 lines (60px).
        let mut seen_widths = Vec::new();
        let mut measure = |_view: &&str, limit: (Option<f32>, Option<f32>)| {
            let width = limit.0.expect("fixed width passed as limit");
            seen_widths.push(width);
            let lines = (300.0 / width).ceil();
            (width, lines * 20.0)
        };

        assert_eq!(
            stack.measure((Some(100.0), None), &mut measure),
            (100.0, 60.0)
        );

        let mut frames = Vec::new();
        stack.layout((100.0, 60.0), &mut measure, |view, frame| {
            frames.push((*view, frame));
        });
        assert_eq!(frames, [("wrapping", (0.0, 0.0, 100.0, 60.0))]);
        assert_eq!(seen_widths, [100.0, 100.0]);
    }

    #[test]
    fn honors_min_and_max_size_modifiers() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        stack.insert(ids[0], "small", Modifier::new().min_sized(80usize, 30usize));
        stack.insert(
            ids[1],
            "wrapping",
            Modifier::new().max_width(100usize).max_height(50usize),
        );

        let mut seen_wrapping_widths = Vec::new();
        let mut measure = |view: &&str, limit: (Option<f32>, Option<f32>)| match *view {
            "small" => (20.0, 10.0),
            "wrapping" => {
                let width = limit.0.expect("max_width passed as measure limit");
                seen_wrapping_widths.push(width);
                (width, 80.0)
            }
            _ => (0.0, 0.0),
        };

        assert_eq!(
            stack.measure((Some(200.0), Some(200.0)), &mut measure),
            (100.0, 50.0)
        );

        let mut frames = Vec::new();
        stack.layout((200.0, 200.0), &mut measure, |view, frame| {
            frames.push((*view, frame));
        });
        assert_eq!(
            frames,
            [
                ("small", (60.0, 85.0, 80.0, 30.0)),
                ("wrapping", (50.0, 75.0, 100.0, 50.0)),
            ]
        );
        assert_eq!(seen_wrapping_widths, [100.0, 100.0]);
    }
}
