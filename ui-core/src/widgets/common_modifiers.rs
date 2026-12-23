use crate::widgets::accessibility::Accessibility;
use crate::widgets::modifier::{Modifier, ModifierKey};
use kale_core::{Signal, SignalExt};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgeInsets {
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
    pub left: usize,
}

impl EdgeInsets {
    pub fn all(v: usize) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub fn symmetric(vertical: usize, horizontal: usize) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    pub fn plus(mut self, insets: &EdgeInsets) -> Self {
        self.top += insets.top;
        self.right += insets.right;
        self.bottom += insets.bottom;
        self.left += insets.left;

        self
    }
}

impl Signal for EdgeInsets {
    type Value = Self;

    fn read(&self) -> Self::Value {
        *self
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum SizeSpec {
    Fixed(usize),
    #[default]
    Unspecified,
}

impl From<usize> for SizeSpec {
    fn from(value: usize) -> Self {
        SizeSpec::Fixed(value)
    }
}

impl SizeSpec {
    pub fn plus(self, new: Self) -> Self {
        match (self, new) {
            (SizeSpec::Unspecified, _) | (_, SizeSpec::Fixed(_)) => new,
            (SizeSpec::Fixed(old), SizeSpec::Unspecified) => SizeSpec::Fixed(old),
        }
    }
}

pub trait CommonModifiers {
    fn paddings(self, edge_insets: impl Signal<Value = EdgeInsets> + 'static) -> Self;
    fn get_paddings(&self) -> impl Signal<Value = Option<EdgeInsets>> + 'static;

    fn width(self, width: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.sized(width, || SizeSpec::Unspecified)
    }

    fn height(self, height: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.sized(|| SizeSpec::Unspecified, height)
    }

    fn sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>;

    fn get_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static;

    fn min_width(self, width: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.min_sized(width, || SizeSpec::Unspecified)
    }

    fn min_height(self, height: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.min_sized(|| SizeSpec::Unspecified, height)
    }

    fn min_sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>;

    fn get_min_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static;

    fn max_width(self, width: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.max_sized(width, || SizeSpec::Unspecified)
    }

    fn max_height(self, height: impl Signal<Value = usize> + 'static) -> Self
    where
        Self: Sized,
    {
        self.max_sized(|| SizeSpec::Unspecified, height)
    }

    fn max_sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>;

    fn get_max_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static;

    fn accessibility(self, value: impl Signal<Value = Accessibility> + 'static) -> Self;
    fn get_accessibility(&self) -> Option<std::rc::Rc<dyn Signal<Value = Accessibility>>>;

    /// Attaches a native hover tooltip on desktop platforms (AppKit, GTK 4,
    /// WinUI 3). Empty strings clear the tooltip. No-op on mobile platforms.
    /// Updating the tooltip signal does not trigger relayout.
    fn tooltip(self, text: impl Signal<Value = String> + 'static) -> Self;
    fn get_tooltip(&self) -> Option<std::rc::Rc<dyn Signal<Value = String>>>;
}

fn merge_size_pair(
    old_signal: &dyn Signal<Value = (SizeSpec, SizeSpec)>,
    (new_width, new_height): (SizeSpec, SizeSpec),
) -> (SizeSpec, SizeSpec) {
    let (old_width, old_height) = old_signal.read();
    (old_width.plus(new_width), old_height.plus(new_height))
}

pub(crate) static PADDINGS_KEY: ModifierKey<EdgeInsets> =
    ModifierKey::with_merger(|old_signal, new_value| old_signal.read().plus(&new_value));

static SIZES_KEY: ModifierKey<(SizeSpec, SizeSpec)> = ModifierKey::with_merger(merge_size_pair);

static MIN_SIZES_KEY: ModifierKey<(SizeSpec, SizeSpec)> = ModifierKey::with_merger(merge_size_pair);

static MAX_SIZES_KEY: ModifierKey<(SizeSpec, SizeSpec)> = ModifierKey::with_merger(merge_size_pair);

static ACCESSIBILITY_KEY: ModifierKey<Accessibility> = ModifierKey::new();

static TOOLTIP_KEY: ModifierKey<String> = ModifierKey::new();

impl CommonModifiers for Modifier {
    fn paddings(self, edge_insets: impl Signal<Value = EdgeInsets> + 'static) -> Self {
        self.with(&PADDINGS_KEY, edge_insets)
    }

    fn get_paddings(&self) -> impl Signal<Value = Option<EdgeInsets>> + 'static {
        self.get(&PADDINGS_KEY)
    }

    fn sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>,
    {
        self.with(&SIZES_KEY, move || {
            (width.read().into(), height.read().into())
        })
    }

    fn get_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static {
        self.get(&SIZES_KEY).map_value(|v| v.unwrap_or_default())
    }

    fn min_sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>,
    {
        self.with(&MIN_SIZES_KEY, move || {
            (width.read().into(), height.read().into())
        })
    }

    fn get_min_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static {
        self.get(&MIN_SIZES_KEY)
            .map_value(|v| v.unwrap_or_default())
    }

    fn max_sized<W, H>(
        self,
        width: impl Signal<Value = W> + 'static,
        height: impl Signal<Value = H> + 'static,
    ) -> Self
    where
        W: Into<SizeSpec>,
        H: Into<SizeSpec>,
    {
        self.with(&MAX_SIZES_KEY, move || {
            (width.read().into(), height.read().into())
        })
    }

    fn get_max_size(&self) -> impl Signal<Value = (SizeSpec, SizeSpec)> + 'static {
        self.get(&MAX_SIZES_KEY)
            .map_value(|v| v.unwrap_or_default())
    }

    fn accessibility(self, value: impl Signal<Value = Accessibility> + 'static) -> Self {
        self.with(&ACCESSIBILITY_KEY, value)
    }

    fn get_accessibility(&self) -> Option<std::rc::Rc<dyn Signal<Value = Accessibility>>> {
        self.get(&ACCESSIBILITY_KEY)
    }

    fn tooltip(self, text: impl Signal<Value = String> + 'static) -> Self {
        self.with(&TOOLTIP_KEY, text)
    }

    fn get_tooltip(&self) -> Option<std::rc::Rc<dyn Signal<Value = String>>> {
        self.get(&TOOLTIP_KEY)
    }
}
