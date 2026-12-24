//! Headless tests for `FlexTaffyContainer`: a fake view and measurer stand in
//! for a platform backend, so the bridge can be checked without a UI toolkit.

use crate::widgets::taffy::FlexTaffyContainer;
use crate::widgets::{
    AlignItems, CommonModifiers, EdgeInsets, FlexDirection, FlexProps, FlexUnit, FlexWrap,
    JustifyContent, KEY_FLEX_BASIS, KEY_FLEX_GROW, KEY_FLEX_SHRINK, Modifier,
};
use kale_core::{ReactiveScope, SetupContext};
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, LayoutOutput, RequestedAxis, RunMode, Size};

/// A leaf that behaves like wrapping text: it is never narrower than
/// `min_width` (its widest word) or wider than `max_width` (one line), and
/// grows by `line_height` for every line it wraps onto. A box of fixed size has
/// `min_width == max_width`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FakeView {
    id: u32,
    min_width: f32,
    max_width: f32,
    line_height: f32,
}

impl FakeView {
    fn fixed(id: u32, width: f32, height: f32) -> Self {
        Self {
            id,
            min_width: width,
            max_width: width,
            line_height: height,
        }
    }

    fn text(id: u32, min_width: f32, max_width: f32, line_height: f32) -> Self {
        Self {
            id,
            min_width,
            max_width,
            line_height,
        }
    }

    fn measure(&self, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
        let width = known.width.unwrap_or(match available.width {
            AvailableSpace::MinContent => self.min_width,
            AvailableSpace::MaxContent => self.max_width,
            AvailableSpace::Definite(space) => space.min(self.max_width).max(self.min_width),
        });
        let lines = if width > 0.0 {
            (self.max_width / width).ceil().max(1.0)
        } else {
            1.0
        };
        Size {
            width,
            height: known.height.unwrap_or(lines * self.line_height),
        }
    }
}

type MeasureCall = (u32, Size<Option<f32>>, Size<AvailableSpace>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn frame(id: u32, x: f32, y: f32, width: f32, height: f32) -> Frame {
    Frame {
        id,
        x,
        y,
        width,
        height,
    }
}

struct Harness {
    root: SetupContext,
    tree: FlexTaffyContainer<FakeView>,
    measure_calls: Rc<RefCell<Vec<MeasureCall>>>,
}

impl Harness {
    fn new(props: FlexProps) -> Self {
        Self::with_root_modifier(props, Modifier::new())
    }

    fn with_root_modifier(props: FlexProps, modifier: Modifier) -> Self {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let measure_calls = Rc::new(RefCell::new(Vec::new()));
        let mut tree = FlexTaffyContainer::new(scope, props, {
            let measure_calls = Rc::clone(&measure_calls);
            move |view: &FakeView, known, available| {
                measure_calls.borrow_mut().push((view.id, known, available));
                view.measure(known, available)
            }
        });
        tree.set_root(FakeView::fixed(0, 0.0, 0.0), modifier, root.component_id());

        Self {
            root,
            tree,
            measure_calls,
        }
    }

    /// Adds a child component under the flex root, in component order, and
    /// returns it without inserting a view for it.
    fn new_component(&self) -> SetupContext {
        self.root.new_child()
    }

    /// Inserts a view and returns the id of the view it lands before.
    fn insert(
        &mut self,
        component: &SetupContext,
        view: FakeView,
        modifier: Modifier,
    ) -> Option<u32> {
        self.tree
            .insert_child(view, modifier, component.component_id())
            .map(|next| next.id)
    }

    /// Lays out into a container of the given size, as a platform view's
    /// layout pass does.
    fn layout(&mut self, width: f32, height: f32) -> LayoutOutput {
        self.tree.compute_layout(
            RunMode::PerformLayout,
            Size {
                width: Some(width),
                height: Some(height),
            },
            Size {
                width: AvailableSpace::Definite(width),
                height: AvailableSpace::Definite(height),
            },
            RequestedAxis::Both,
        )
    }

    /// Measures the container, as a platform view's size query does.
    fn measure(&mut self, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
        self.measure_calls.borrow_mut().clear();
        self.tree
            .compute_layout(RunMode::ComputeSize, known, available, RequestedAxis::Both)
            .size
    }

    fn ids(&self) -> Vec<u32> {
        self.tree.iter().map(|(view, _)| view.id).collect()
    }

    fn frames(&self) -> Vec<Frame> {
        self.tree
            .iter()
            .map(|(view, layout)| {
                let layout = layout.expect("child was not laid out");
                frame(
                    view.id,
                    layout.location.x,
                    layout.location.y,
                    layout.size.width,
                    layout.size.height,
                )
            })
            .collect()
    }
}

fn row() -> FlexProps {
    FlexProps::default()
}

fn column() -> FlexProps {
    FlexProps {
        direction: FlexDirection::Column,
        ..Default::default()
    }
}

fn unconstrained() -> Size<Option<f32>> {
    Size {
        width: None,
        height: None,
    }
}

// Ordering

#[test]
fn children_are_kept_in_component_order_whatever_the_insertion_order() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();

    h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new());
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    assert_eq!(h.ids(), [1, 2, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 10.0, 0.0, 10.0, 10.0),
            frame(3, 20.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn a_view_from_a_nested_component_sorts_by_its_ancestor() {
    // Show/Switch put their content one or more components below the flex
    // child, so the view's component is a descendant of the flex child.
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    let b_content = b.new_child().new_child();

    assert_eq!(
        h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new()),
        None
    );
    assert_eq!(
        h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new()),
        None
    );
    assert_eq!(
        h.insert(&b_content, FakeView::fixed(2, 10.0, 10.0), Modifier::new()),
        Some(3)
    );

    assert_eq!(h.ids(), [1, 2, 3]);
}

#[test]
fn removed_then_reinserted_child_returns_to_its_slot() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    let view_b = FakeView::fixed(2, 20.0, 10.0);

    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, view_b, Modifier::new());
    h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new());

    assert!(h.tree.remove_child(&view_b));
    assert!(!h.tree.remove_child(&view_b));
    assert_eq!(h.ids(), [1, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(3, 10.0, 0.0, 10.0, 10.0),
        ]
    );

    // The backend places the native view before the returned sibling.
    assert_eq!(h.insert(&b, view_b, Modifier::new()), Some(3));
    assert_eq!(h.ids(), [1, 2, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 10.0, 0.0, 20.0, 10.0),
            frame(3, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn inserting_for_an_existing_component_replaces_its_view_and_modifier() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();

    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());
    h.layout(100.0, 10.0);

    assert_eq!(
        h.insert(
            &a,
            FakeView::fixed(4, 10.0, 10.0),
            Modifier::new().width(30usize),
        ),
        Some(2)
    );
    assert_eq!(h.ids(), [4, 2]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(4, 0.0, 0.0, 30.0, 10.0),
            frame(2, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

// Measurement

#[test]
fn intrinsic_size_of_a_row_follows_the_requested_content_size() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(5),
        ..row()
    };
    let mut h = Harness::with_root_modifier(props, Modifier::new().paddings(EdgeInsets::all(2)));
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::text(1, 30.0, 100.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 15.0), Modifier::new());

    // Max-content: each child on one line, side by side.
    let max = h.measure(
        unconstrained(),
        Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(max.width, 2.0 + 100.0 + 5.0 + 20.0 + 2.0);
    assert_eq!(max.height, 2.0 + 15.0 + 2.0);
    assert!(
        h.measure_calls
            .borrow()
            .iter()
            .any(|(id, _, available)| *id == 1 && available.width == AvailableSpace::MaxContent)
    );

    // Min-content: the text wraps to its widest word.
    let min = h.measure(
        unconstrained(),
        Size {
            width: AvailableSpace::MinContent,
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(min.width, 2.0 + 30.0 + 5.0 + 20.0 + 2.0);
    assert!(
        h.measure_calls
            .borrow()
            .iter()
            .any(|(id, _, available)| *id == 1 && available.width == AvailableSpace::MinContent)
    );
}

#[test]
fn height_for_width_of_a_column_wraps_text_to_the_known_width() {
    let mut h = Harness::new(column());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::text(1, 30.0, 100.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 15.0), Modifier::new());

    // A platform asking "how tall are you at 50 wide?" (GTK
    // height-for-width, UIKit sizeThatFits:).
    let size = h.measure(
        Size {
            width: Some(50.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(50.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(size.width, 50.0);
    // 100 wide text at 50 wide takes two lines, then the 15 tall box.
    assert_eq!(size.height, 20.0 + 15.0);
}

#[test]
fn a_fixed_width_modifier_constrains_every_measurement_to_that_width() {
    let mut h = Harness::new(column());
    let a = h.new_component();
    h.insert(
        &a,
        FakeView::text(1, 30.0, 100.0, 10.0),
        Modifier::new().width(25usize),
    );

    h.layout(200.0, 200.0);

    // 100 wide text at 25 wide takes four lines.
    assert_eq!(h.frames(), [frame(1, 0.0, 0.0, 25.0, 40.0)]);
    // Sizing passes give the width as a known dimension. The final layout
    // pass gives none and passes it as definite available space instead,
    // which is how taffy's leaf layout works, so a backend measurer must
    // honour both.
    let calls = h.measure_calls.borrow();
    assert!(!calls.is_empty());
    for (id, known, available) in calls.iter() {
        assert_eq!(*id, 1);
        assert!(
            known.width == Some(25.0) || available.width == AvailableSpace::Definite(25.0),
            "measured without the fixed width: {known:?} {available:?}"
        );
    }
}

#[test]
fn a_fully_sized_child_takes_its_modifier_size_over_its_measured_size() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    h.insert(
        &a,
        FakeView::fixed(1, 10.0, 10.0),
        Modifier::new().sized(30usize, 40usize),
    );

    h.layout(200.0, 200.0);

    assert_eq!(h.frames(), [frame(1, 0.0, 0.0, 30.0, 40.0)]);
}

// Gap and padding

#[test]
fn padding_insets_children_and_gap_separates_them() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(8),
        align_items: AlignItems::Start,
        ..row()
    };
    let padding = EdgeInsets {
        top: 5,
        right: 7,
        bottom: 9,
        left: 11,
    };
    let mut h = Harness::with_root_modifier(props, Modifier::new().paddings(padding));
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());
    h.insert(&c, FakeView::fixed(3, 30.0, 30.0), Modifier::new());

    h.layout(200.0, 100.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 11.0, 5.0, 10.0, 10.0),
            frame(2, 29.0, 5.0, 20.0, 20.0),
            frame(3, 57.0, 5.0, 30.0, 30.0),
        ]
    );
}

#[test]
fn a_percent_gap_resolves_against_the_container() {
    let props = FlexProps {
        gap: FlexUnit::Percent(10),
        ..row()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    h.layout(200.0, 10.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn a_column_stacks_children_and_stretches_them_across() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(4),
        ..column()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());

    h.layout(100.0, 200.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 100.0, 10.0),
            frame(2, 0.0, 14.0, 100.0, 20.0),
        ]
    );
}

// Flex item props

#[test]
fn free_space_is_shared_by_flex_grow() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    h.insert(
        &a,
        FakeView::fixed(1, 20.0, 10.0),
        Modifier::new().with(&KEY_FLEX_GROW, || 1.0f32),
    );
    h.insert(&b, FakeView::fixed(2, 20.0, 10.0), Modifier::new());
    h.insert(
        &c,
        FakeView::fixed(3, 20.0, 10.0),
        Modifier::new().with(&KEY_FLEX_GROW, || 3.0f32),
    );

    h.layout(140.0, 10.0);

    // 80 free: a gets 20, c gets 60.
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 40.0, 10.0),
            frame(2, 40.0, 0.0, 20.0, 10.0),
            frame(3, 60.0, 0.0, 80.0, 10.0),
        ]
    );
}

#[test]
fn children_do_not_shrink_unless_asked_to() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 60.0, 10.0), Modifier::new());
    h.insert(
        &b,
        FakeView::text(2, 20.0, 60.0, 10.0),
        Modifier::new().with(&KEY_FLEX_SHRINK, || 1.0f32),
    );

    h.layout(100.0, 30.0);

    // Only the text gives up space, and wraps to two lines to do it.
    let frames = h.frames();
    assert_eq!(frames[0], frame(1, 0.0, 0.0, 60.0, 30.0));
    assert_eq!((frames[1].x, frames[1].width), (60.0, 40.0));
}

#[test]
fn justify_content_and_align_items_place_children() {
    let props = FlexProps {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::End,
        ..row()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 20.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());

    h.layout(100.0, 50.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 30.0, 40.0, 20.0, 10.0),
            frame(2, 50.0, 30.0, 20.0, 20.0),
        ]
    );
}

#[test]
fn rtl_layout_direction_mirrors_row_order() {
    let mut h = Harness::new(FlexProps {
        align_items: AlignItems::Start,
        ..row()
    });
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 20.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 30.0, 10.0), Modifier::new());

    h.tree.set_direction(crate::widgets::LayoutDirection::Rtl);
    h.layout(100.0, 40.0);

    // In RTL, the first child starts at the right edge (x = 80), followed by the second (x = 50).
    assert_eq!(
        h.frames(),
        [
            frame(1, 80.0, 0.0, 20.0, 10.0),
            frame(2, 50.0, 0.0, 30.0, 10.0),
        ]
    );
}

// Wrap

#[test]
fn wrap_moves_overflowing_children_to_a_new_line() {
    let props = FlexProps {
        wrap: FlexWrap::Wrap,
        gap: FlexUnit::Absolute(5),
        align_items: AlignItems::Start,
        ..row()
    };
    let mut h = Harness::new(props);
    let views = [
        FakeView::fixed(1, 40.0, 20.0),
        FakeView::fixed(2, 40.0, 10.0),
        FakeView::fixed(3, 40.0, 20.0),
    ];
    for view in views {
        let component = h.new_component();
        h.insert(&component, view, Modifier::new());
    }

    let size = h.measure(
        Size {
            width: Some(100.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(100.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(size.height, 20.0 + 5.0 + 20.0);

    h.layout(100.0, size.height);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 40.0, 20.0),
            frame(2, 45.0, 0.0, 40.0, 10.0),
            frame(3, 0.0, 25.0, 40.0, 20.0),
        ]
    );
}

#[test]
fn without_wrap_children_overflow_on_one_line() {
    let mut h = Harness::new(row());
    for id in 1..=3 {
        let component = h.new_component();
        h.insert(&component, FakeView::fixed(id, 40.0, 20.0), Modifier::new());
    }

    h.layout(100.0, 20.0);

    let xs: Vec<f32> = h.frames().iter().map(|f| f.x).collect();
    assert_eq!(xs, [0.0, 40.0, 80.0]);
}

// Props

#[test]
fn changing_props_changes_the_next_layout() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    h.layout(100.0, 100.0);
    assert_eq!(h.frames()[1].x, 10.0);

    h.tree.set_props(FlexProps {
        align_items: AlignItems::Start,
        ..column()
    });
    h.layout(100.0, 100.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 0.0, 10.0, 10.0, 10.0),
        ]
    );
}

// Nesting

/// A Flex nested in another is a leaf of the outer tree, measured by running
/// its own tree. Both trees see its padding: the inner one lays children out
/// inside it, and taffy adds it around the leaf. `measure_as_leaf` measures
/// inside the padding so it counts once.
#[test]
fn a_nested_container_counts_its_padding_once() {
    let padding = Modifier::new().paddings(EdgeInsets::all(10));

    // The inner container: a column (so the text is as wide as it) holding
    // wrapping text that takes 200 on one line.
    let mut inner = Harness::with_root_modifier(column(), padding.clone());
    let text = inner.new_component();
    inner.insert(&text, FakeView::text(1, 20.0, 200.0, 20.0), Modifier::new());
    let inner = Rc::new(RefCell::new(inner.tree));

    // The outer container holds it as a leaf whose measurer runs it.
    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    let mut outer = FlexTaffyContainer::new(scope, column(), {
        let inner = Rc::clone(&inner);
        move |_: &FakeView, known, available| inner.borrow_mut().measure_as_leaf(known, available)
    });
    outer.set_root(
        FakeView::fixed(0, 0.0, 0.0),
        Modifier::new(),
        root.component_id(),
    );
    outer.insert_child(
        FakeView::fixed(9, 0.0, 0.0),
        padding,
        root.new_child().component_id(),
    );

    // At 120 wide the text gets 100, so it wraps onto two lines: 40 high,
    // plus 10 of padding above and below.
    let size = outer.compute_layout(
        RunMode::ComputeSize,
        Size {
            width: Some(120.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(120.0),
            height: AvailableSpace::MaxContent,
        },
        RequestedAxis::Both,
    );
    assert_eq!(
        size.size,
        Size {
            width: 120.0,
            height: 60.0
        }
    );

    // Unconstrained, it is one line: 200 + 20 by 20 + 20.
    let size = outer.compute_layout(
        RunMode::ComputeSize,
        unconstrained(),
        Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
        RequestedAxis::Both,
    );
    assert_eq!(
        size.size,
        Size {
            width: 220.0,
            height: 40.0
        }
    );
}

#[test]
fn flex_basis_zero_with_grow_fills_remaining_viewport_in_both_axes() {
    use taffy::prelude::TaffyMaxContent;
    for (props, expected) in [
        (column(), frame(2, 0., 20., 100., 80.)),
        (row(), frame(2, 20., 0., 80., 100.)),
    ] {
        let mut harness = Harness::new(props);
        let header = harness.new_component();
        let list = harness.new_component();
        harness.insert(&header, FakeView::fixed(1, 20., 20.), Modifier::new());
        harness.insert(
            &list,
            FakeView::fixed(2, 0., 0.),
            Modifier::new()
                .with(&KEY_FLEX_GROW, 1.0_f32)
                .with(&KEY_FLEX_BASIS, || FlexUnit::Absolute(0)),
        );
        let intrinsic = harness.measure(unconstrained(), Size::MAX_CONTENT);
        if matches!(props.direction, FlexDirection::Column) {
            assert_eq!(intrinsic.height, 20.);
        } else {
            assert_eq!(intrinsic.width, 20.);
        }
        harness.layout(100., 100.);
        assert_eq!(harness.frames()[1], expected);
    }
}

#[test]
fn min_width_zero_lets_text_truncate_beside_fixed_siblings() {
    for viewport_width in [320.0_f32, 370.0_f32] {
        let mut harness = Harness::new(FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            gap: FlexUnit::Absolute(8),
            ..Default::default()
        });
        let avatar = harness.new_component();
        let preview = harness.new_component();
        let timestamp = harness.new_component();
        let icon = harness.new_component();

        // Single-line text whose intrinsic min-content equals its full width
        // (matching AppKit/UIKit single-line labels).
        harness.insert(
            &avatar,
            FakeView::fixed(1, 40., 40.),
            Modifier::new().sized(40usize, 40usize),
        );
        harness.insert(
            &preview,
            FakeView::fixed(2, 520., 18.),
            Modifier::new()
                .with(&KEY_FLEX_GROW, 1.0_f32)
                .with(&KEY_FLEX_SHRINK, 1.0_f32)
                .min_width(0usize),
        );
        harness.insert(&timestamp, FakeView::fixed(3, 56., 16.), Modifier::new());
        harness.insert(
            &icon,
            FakeView::fixed(4, 16., 16.),
            Modifier::new().sized(16usize, 16usize),
        );

        harness.layout(viewport_width, 60.);
        let frames = harness.frames();
        let expected_text_width = viewport_width - 40.0 - 56.0 - 16.0 - 3.0 * 8.0;

        assert_eq!(frames[0].width, 40.0);
        assert_eq!(frames[1].width, expected_text_width);
        assert_eq!(frames[2].width, 56.0);
        assert_eq!(frames[3].width, 16.0);
        assert_eq!(frames[3].x + frames[3].width, viewport_width);
    }
}

#[test]
fn max_width_centers_form_at_narrow_exact_and_wide_viewports() {
    let mut harness = Harness::with_root_modifier(
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Start,
            ..Default::default()
        },
        Modifier::new().paddings(EdgeInsets::all(18)),
    );
    let form = harness.new_component();
    harness.insert(
        &form,
        FakeView::text(1, 120., 300., 20.),
        Modifier::new()
            .with(&KEY_FLEX_GROW, 1.0_f32)
            .with(&KEY_FLEX_SHRINK, 1.0_f32)
            .min_width(0usize)
            .max_width(460usize),
    );

    // Narrow phone: 320 - 36 padding = 284 wide, starts at x = 18.
    harness.layout(320., 600.);
    let f320 = harness.frames()[0];
    assert_eq!(f320.x, 18.0);
    assert_eq!(f320.width, 284.0);

    // 460 viewport: 460 - 36 padding = 424 wide, starts at x = 18.
    harness.layout(460., 600.);
    let f460 = harness.frames()[0];
    assert_eq!(f460.x, 18.0);
    assert_eq!(f460.width, 424.0);

    // Wide desktop: capped at 460 and centered inside 1180.
    harness.layout(1180., 600.);
    let f1180 = harness.frames()[0];
    assert_eq!(f1180.width, 460.0);
    assert_eq!(f1180.x, (1180.0 - 460.0) / 2.0);
}

#[test]
fn min_and_max_size_modifiers_merge_axes_independently() {
    use crate::widgets::SizeSpec;
    use kale_core::Signal;

    let m = Modifier::new()
        .min_width(10usize)
        .min_height(20usize)
        .max_width(300usize)
        .max_height(400usize);
    assert_eq!(
        m.get_min_size().read(),
        (SizeSpec::Fixed(10), SizeSpec::Fixed(20))
    );
    assert_eq!(
        m.get_max_size().read(),
        (SizeSpec::Fixed(300), SizeSpec::Fixed(400))
    );
}

#[test]
fn nested_flex_with_padding_and_max_width_lays_out_at_exact_max_width() {
    let form_modifier = Modifier::new()
        .paddings(EdgeInsets::all(16))
        .with(&KEY_FLEX_GROW, 1.0_f32)
        .with(&KEY_FLEX_SHRINK, 1.0_f32)
        .min_width(0usize)
        .max_width(460usize);

    let mut inner = Harness::with_root_modifier(column(), form_modifier.clone());
    let field = inner.new_component();
    inner.insert(
        &field,
        FakeView::text(1, 80.0, 500.0, 20.0),
        Modifier::new(),
    );
    let inner = Rc::new(RefCell::new(inner.tree));

    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    let mut outer = FlexTaffyContainer::new(
        scope,
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Start,
            ..Default::default()
        },
        {
            let inner = Rc::clone(&inner);
            move |_: &FakeView, known, available| {
                inner.borrow_mut().measure_as_leaf(known, available)
            }
        },
    );
    outer.set_root(
        FakeView::fixed(0, 0.0, 0.0),
        Modifier::new().paddings(EdgeInsets::all(18)),
        root.component_id(),
    );
    let child_ctx = root.new_child();
    outer.insert_child(
        FakeView::fixed(9, 0.0, 0.0),
        form_modifier,
        child_ctx.component_id(),
    );

    let layout_child = |outer: &mut FlexTaffyContainer<FakeView>, width: f32| {
        outer.compute_layout(
            RunMode::PerformLayout,
            Size {
                width: Some(width),
                height: Some(600.0),
            },
            Size {
                width: AvailableSpace::Definite(width),
                height: AvailableSpace::Definite(600.0),
            },
            RequestedAxis::Both,
        );
        outer
            .iter()
            .next()
            .and_then(|(_, layout)| layout.cloned())
            .expect("child layout")
    };

    // Wide viewport: nested Flex with padding + max_width(460) is exactly 460 wide and centered.
    let wide = layout_child(&mut outer, 1180.0);
    assert_eq!(wide.size.width, 460.0);
    assert_eq!(wide.location.x, (1180.0 - 460.0) / 2.0);

    // Narrow viewport: shrinks inside the outer 18px padding without clipping.
    let narrow = layout_child(&mut outer, 320.0);
    assert_eq!(narrow.size.width, 284.0);
    assert_eq!(narrow.location.x, 18.0);
}

#[test]
fn reactive_min_and_max_width_signals_invalidate_function_tracker() {
    use std::cell::Cell;
    use std::task::{Context, Waker};

    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    let max_w = root.create_signal(460usize);
    let min_w = root.create_signal(0usize);
    let invalidations = Rc::new(Cell::new(0usize));
    let tracker = root.create_fn_tracking({
        let invalidations = Rc::clone(&invalidations);
        move || invalidations.set(invalidations.get() + 1)
    });

    let mut tree = FlexTaffyContainer::new(
        scope.clone(),
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Start,
            ..Default::default()
        },
        |view: &FakeView, known, available| view.measure(known, available),
    );
    tree.set_root(
        FakeView::fixed(0, 0.0, 0.0),
        Modifier::new(),
        root.component_id(),
    );
    let child_ctx = root.new_child();
    tree.insert_child(
        FakeView::text(1, 100.0, 600.0, 20.0),
        Modifier::new()
            .with(&KEY_FLEX_GROW, 1.0_f32)
            .with(&KEY_FLEX_SHRINK, 1.0_f32)
            .min_width(min_w.clone())
            .max_width(max_w.clone()),
        child_ctx.component_id(),
    );

    let run_layout = |tree: &mut FlexTaffyContainer<FakeView>, width: f32| {
        tracker.run_tracking(|| {
            tree.compute_layout(
                RunMode::PerformLayout,
                Size {
                    width: Some(width),
                    height: Some(200.0),
                },
                Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::Definite(200.0),
                },
                RequestedAxis::Both,
            );
        });
        tree.iter().next().unwrap().1.unwrap().size.width
    };

    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(run_layout(&mut tree, 1000.0), 460.0);
    assert_eq!(invalidations.get(), 0);

    // Updating max_width invalidates the tracker and changes the next layout.
    max_w.update_if_changes(300);
    scope.tick(&mut cx);
    assert_eq!(invalidations.get(), 1);
    tree.clear_cache();
    assert_eq!(run_layout(&mut tree, 1000.0), 300.0);

    // Updating min_width also invalidates the tracker and overrides max_width.
    min_w.update_if_changes(350);
    scope.tick(&mut cx);
    assert_eq!(invalidations.get(), 2);
    tree.clear_cache();
    assert_eq!(run_layout(&mut tree, 1000.0), 350.0);
}

#[test]
fn compute_clamped_layout_shrinks_overflowing_auto_container_in_both_axes() {
    // Auto-width centered Row inside a 304px vertical ScrollView: natural width
    // of the child is 460 + 36 padding = 496, so `compute_clamped_layout` clamps
    // to 304 and shrinks the child to 268.
    let mut row = Harness::with_root_modifier(
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Start,
            ..Default::default()
        },
        Modifier::new().paddings(EdgeInsets::all(18)),
    );
    let form = row.new_component();
    row.insert(
        &form,
        FakeView::text(1, 80.0, 500.0, 20.0),
        Modifier::new()
            .with(&KEY_FLEX_GROW, 1.0_f32)
            .with(&KEY_FLEX_SHRINK, 1.0_f32)
            .min_width(0usize)
            .max_width(460usize),
    );
    let resolved = row.tree.compute_clamped_layout(
        Size::NONE,
        Size {
            width: AvailableSpace::Definite(304.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(resolved.width, 304.0);
    assert_eq!(row.frames()[0].width, 268.0);
    assert_eq!(row.frames()[0].x, 18.0);

    // Fixed known width larger than definite available space is also clamped,
    // matching Android's `AT_MOST` `resolve_size`.
    let clamped_known = row.tree.compute_clamped_layout(
        Size {
            width: Some(500.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(320.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(clamped_known.width, 320.0);

    // Auto-height Column taller than a finite 100px viewport: clamps height to
    // 100 and shrinks its flex child to fit.
    let mut col = Harness::new(column());
    let body = col.new_component();
    col.insert(
        &body,
        FakeView::fixed(2, 100.0, 240.0),
        Modifier::new()
            .with(&KEY_FLEX_SHRINK, 1.0_f32)
            .min_height(0usize),
    );
    let resolved = col.tree.compute_clamped_layout(
        Size::NONE,
        Size {
            width: AvailableSpace::Definite(100.0),
            height: AvailableSpace::Definite(100.0),
        },
    );
    assert_eq!(resolved.height, 100.0);
    assert_eq!(col.frames()[0].height, 100.0);
}

#[test]
fn max_width_clamps_child_contribution_to_parent_intrinsic_width() {
    let make_row = |flex_shrink: f32, child_padding: usize| {
        let mut h = Harness::with_root_modifier(
            FlexProps {
                direction: FlexDirection::Row,
                ..Default::default()
            },
            Modifier::new().paddings(EdgeInsets::all(18)),
        );
        let child = h.new_component();
        let mut modifier = Modifier::new()
            .with(&KEY_FLEX_GROW, 1.0_f32)
            .with(&KEY_FLEX_SHRINK, flex_shrink)
            .max_width(460usize);
        if child_padding > 0 {
            modifier = modifier.paddings(EdgeInsets::all(child_padding));
        }
        h.insert(&child, FakeView::text(1, 80.0, 500.0, 20.0), modifier);
        h
    };

    let mut shrinkable = make_row(1.0, 0);
    assert_eq!(
        shrinkable
            .measure(
                unconstrained(),
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                }
            )
            .width,
        496.0
    );
    assert_eq!(
        shrinkable
            .measure(
                unconstrained(),
                Size {
                    width: AvailableSpace::Definite(2000.0),
                    height: AvailableSpace::MaxContent,
                }
            )
            .width,
        496.0
    );

    let mut non_shrinkable = make_row(0.0, 0);
    assert_eq!(
        non_shrinkable
            .measure(
                unconstrained(),
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                }
            )
            .width,
        496.0
    );

    // A padded leaf with max_width(460) also contributes 460 (border-box), not 460 + padding.
    let mut padded_leaf = make_row(0.0, 16);
    assert_eq!(
        padded_leaf
            .measure(
                unconstrained(),
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                }
            )
            .width,
        496.0
    );

    // A nested FlexTaffyContainer child with padding + max_width(460) measured
    // at MaxContent also contributes 460 + 36 = 496 (no double-subtracted padding).
    let nested_modifier = Modifier::new()
        .paddings(EdgeInsets::all(16))
        .with(&KEY_FLEX_GROW, 1.0_f32)
        .max_width(460usize);
    let mut inner = Harness::with_root_modifier(column(), nested_modifier.clone());
    let text = inner.new_component();
    inner.insert(&text, FakeView::text(1, 80.0, 500.0, 20.0), Modifier::new());
    let inner = Rc::new(RefCell::new(inner.tree));

    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    let mut outer = FlexTaffyContainer::new(
        scope,
        FlexProps {
            direction: FlexDirection::Row,
            ..Default::default()
        },
        {
            let inner = Rc::clone(&inner);
            move |_: &FakeView, known, available| {
                inner.borrow_mut().measure_as_leaf(known, available)
            }
        },
    );
    outer.set_root(
        FakeView::fixed(0, 0.0, 0.0),
        Modifier::new().paddings(EdgeInsets::all(18)),
        root.component_id(),
    );
    let child_ctx = root.new_child();
    outer.insert_child(
        FakeView::fixed(9, 0.0, 0.0),
        nested_modifier,
        child_ctx.component_id(),
    );
    let nested_measured = outer.compute_layout(
        RunMode::ComputeSize,
        unconstrained(),
        Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
        RequestedAxis::Both,
    );
    assert_eq!(nested_measured.size.width, 496.0);
}

#[test]
fn updating_tooltip_modifier_does_not_trigger_taffy_relayout() {
    use std::cell::Cell;
    use std::task::{Context, Waker};

    let mut h = Harness::new(row());
    let tooltip = h.root.create_signal("Initial tooltip".to_string());
    let width = h.root.create_signal(80usize);
    let invalidations = Rc::new(Cell::new(0usize));
    let tracker = h.root.create_fn_tracking({
        let invalidations = Rc::clone(&invalidations);
        move || invalidations.set(invalidations.get() + 1)
    });

    let child = h.new_component();
    h.insert(
        &child,
        FakeView::fixed(1, 40.0, 24.0),
        Modifier::new()
            .width(width.clone())
            .tooltip(tooltip.clone()),
    );

    tracker.run_tracking(|| {
        h.tree.compute_layout(
            RunMode::PerformLayout,
            Size {
                width: Some(200.0),
                height: Some(100.0),
            },
            Size {
                width: AvailableSpace::Definite(200.0),
                height: AvailableSpace::Definite(100.0),
            },
            RequestedAxis::Both,
        );
    });

    let scope = h.root.scope();
    let mut cx = Context::from_waker(Waker::noop());

    // Updating the tooltip signal must not dirty layout tracking.
    tooltip.update("Updated tooltip".to_string());
    scope.tick(&mut cx);
    assert_eq!(invalidations.get(), 0);

    // Clearing the tooltip via empty string also must not dirty layout tracking.
    tooltip.update(String::new());
    scope.tick(&mut cx);
    assert_eq!(invalidations.get(), 0);

    // By contrast, updating a layout modifier DOES trigger relayout.
    width.update(120usize);
    scope.tick(&mut cx);
    assert_eq!(invalidations.get(), 1);
}
