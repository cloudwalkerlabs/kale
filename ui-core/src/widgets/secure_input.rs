use super::{Color, FocusHandle, FontFamily, ReturnKey, TextEditor, WithModifier};
use kale_core::{Component, Signal};

/// A single-line native password field. The editor owns its text and edit
/// filter. The native secure control manages the caret and selection.
pub trait SecureInput: Component + WithModifier + Sized + 'static {
    fn new(editor: TextEditor) -> Self;
    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self;
    /// Connects app-owned keyboard focus to this field.
    fn focus(self, focus: FocusHandle) -> Self;
    /// Submits on Return or the corresponding soft keyboard action.
    fn return_key(self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self;
    /// Enables interaction. Disabled fields relinquish focus.
    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;
    /// Overrides the theme's primary text color.
    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;
    /// Overrides the theme's secondary text color.
    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self;
    /// Shows the text while true. The default is masked.
    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self;
    /// Selects the typeface family (`System` or `Monospace`).
    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self;
}

#[cfg(any(
    test,
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
pub struct SecureModel {
    editor: TextEditor,
    applying: std::cell::Cell<bool>,
    synced: std::cell::Cell<Option<u64>>,
}

#[cfg(any(
    test,
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
impl SecureModel {
    pub(crate) fn new(editor: TextEditor) -> Self {
        Self {
            editor,
            applying: std::cell::Cell::new(false),
            synced: std::cell::Cell::new(None),
        }
    }

    pub(crate) fn sync(&self, native: impl FnOnce() -> String, set: impl FnOnce(&str)) {
        let (revision, model) = self
            .editor
            .with_state(|state| (state.revision, state.text.clone()));
        self.synced.set(Some(revision));
        if model != native() {
            self.apply(&model, set);
        }
    }

    pub(crate) fn changed(&self, native: String, set: impl FnOnce(&str)) {
        if self.applying.get() {
            return;
        }
        let before = self.editor.with_state_untracked(|state| state.text.clone());
        if self.synced.get() != Some(self.editor.revision()) {
            self.synced.set(Some(self.editor.revision()));
            self.apply(&before, set);
        } else if let Some(edit) = super::Edit::between(&before, &native) {
            if !super::text_input::contains_line_break(&edit.text) {
                self.editor.propose_edit(edit, super::EditOrigin::User);
            }
            let current = self.editor.with_state_untracked(|state| state.text.clone());
            self.synced.set(Some(self.editor.revision()));
            if current != native {
                self.apply(&current, set);
            }
        }
    }

    fn apply(&self, text: &str, set: impl FnOnce(&str)) {
        let was_applying = self.applying.replace(true);
        set(text);
        self.applying.set(was_applying);
    }
}

#[cfg(test)]
#[test]
fn secure_native_events_preserve_pending_app_edits_and_reject_filtered_input() {
    use crate::widgets::EditDecision;
    use kale_core::{ReactiveScope, SetupContext};

    let scope = ReactiveScope::new();
    let ctx = SetupContext::new_root(&scope);
    let editor = TextEditor::new(&ctx, "sample").with_edit_filter(|_, edit| {
        if edit.text.contains('!') {
            EditDecision::Reject
        } else {
            EditDecision::Accept
        }
    });
    let view = SecureModel::new(editor.clone());
    let mut text = String::new();
    view.sync(String::new, |value| text = value.to_string());
    assert_eq!(text, "sample");

    editor.set_text("app");
    view.changed("sampled".to_string(), |value| text = value.to_string());
    assert_eq!(text, "app");

    view.changed("app!".to_string(), |value| text = value.to_string());
    assert_eq!(text, "app");
    view.changed("append".to_string(), |_| {
        panic!("accepted text should remain native")
    });
    assert_eq!(editor.text(), "append");
}
