use kale_core::{SetupContext, Signal};
use std::rc::Rc;

/// Semantic role reported to assistive technologies (VoiceOver, TalkBack,
/// AT-SPI, UI Automation).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessibilityRole {
    Button,
    Header,
    Image,
    Link,
    StaticText,
    SearchField,
    Summary,
}

/// Semantic metadata attached to a native view via [`crate::widgets::CommonModifiers::accessibility`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Accessibility {
    pub label: Option<String>,
    pub hint: Option<String>,
    pub role: Option<AccessibilityRole>,
    pub hidden: bool,
}

impl Accessibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn role(mut self, role: AccessibilityRole) -> Self {
        self.role = Some(role);
        self
    }

    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
}

impl Signal for Accessibility {
    type Value = Self;

    fn read(&self) -> Self::Value {
        self.clone()
    }
}

/// Platform hook invoked by [`crate::widgets::NativeView`] when a view carries
/// an [`Accessibility`] or tooltip modifier.
pub trait NativeAccessibility: Sized {
    fn bind_accessibility(
        _ctx: &SetupContext,
        _view: Self,
        _value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
    }

    /// Binds a desktop hover tooltip without triggering layout invalidation.
    /// Defaults to a no-op on mobile and synthetic test views.
    fn bind_tooltip(_ctx: &SetupContext, _view: Self, _value: Rc<dyn Signal<Value = String>>) {}
}

impl NativeAccessibility for () {}

#[cfg(any(
    test,
    feature = "appkit",
    feature = "uikit",
    feature = "gtk",
    feature = "winui",
    feature = "android"
))]
pub(crate) fn observe_status(
    ctx: &SetupContext,
    status: impl Signal<Value = crate::widgets::StatusText> + 'static,
    mut publish: impl FnMut(String) + 'static,
) {
    ctx.create_effect(move |_, previous: Option<u64>| {
        let next = status.read();
        if previous != Some(next.revision) {
            publish(next.text);
        }
        next.revision
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::StatusText;
    use kale_core::ReactiveScope;
    use std::cell::RefCell;
    use std::task::{Context, Waker};

    #[test]
    fn repeated_status_text_is_published_once_per_revision() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let status = ctx.create_signal(StatusText {
            revision: 1,
            text: "Archived".into(),
        });
        let published = Rc::new(RefCell::new(Vec::new()));
        observe_status(&ctx, status.clone(), {
            let published = published.clone();
            move |text| published.borrow_mut().push(text)
        });
        status.update(status.read());
        scope.tick(&mut Context::from_waker(Waker::noop()));
        status.update(StatusText {
            revision: 2,
            text: "Archived".into(),
        });
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(*published.borrow(), ["Archived", "Archived"]);
    }
}
