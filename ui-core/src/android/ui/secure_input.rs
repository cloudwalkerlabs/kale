use super::text_input::TextInput;
use crate::widgets::{self, FontFamily, Modifier, TextEditor, TextInput as _, WithModifier};
use kale_core::{Component, SetupContext, Signal};

pub struct SecureInput(TextInput);

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        Self(TextInput::new(editor).single_line(true).secure())
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        Self(self.0.placeholder(placeholder))
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        Self(self.0.font_family(family))
    }
}

impl WithModifier for SecureInput {
    fn modifier(self, modifier: Modifier) -> Self {
        Self(self.0.modifier(modifier))
    }
}

impl Component for SecureInput {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        Box::new(self.0).setup(ctx);
    }
}
