use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, FontFamily, NativeView, TextEditor};
use kale_core::Signal;
use naui_winui3::Microsoft::UI::Xaml::{
    Controls::{Control, PasswordBox},
    RoutedEventHandler,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_core::Interface;

pub type SecureInput = NativeView<super::NativeViewHandle, PasswordBox>;

static PLACEHOLDER: Prop<SecureInput, PasswordBox, String> =
    Prop::new(|view, text| super::ignore_error(view.SetPlaceholderText(&super::hstring(&text))));

static PROP_FONT_FAMILY: Prop<SecureInput, PasswordBox, FontFamily> = Prop::new(|view, family| {
    if let Ok(prop) = Control::FontFamilyProperty() {
        match family {
            FontFamily::System => super::ignore_error(view.ClearValue(&prop)),
            FontFamily::Monospace => {
                if let Ok(font) = super::label::monospace_font_family() {
                    super::ignore_error(view.SetValue(&prop, &font));
                }
            }
        }
    }
    super::ignore_error(view.InvalidateMeasure());
});

thread_local! {
    static MODELS: RefCell<HashMap<usize, Rc<SecureModel>>> = RefCell::new(HashMap::new());
}
static NEXT_MODEL: AtomicUsize = AtomicUsize::new(0);

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = PasswordBox::new().expect("failed to create WinUI PasswordBox");
                let model = Rc::new(SecureModel::new(editor));
                let id = NEXT_MODEL.fetch_add(1, Ordering::Relaxed);
                MODELS.with(|models| models.borrow_mut().insert(id, model.clone()));
                let token = view.PasswordChanged(&RoutedEventHandler::new(move |sender, _| {
                    if let Some(sender) = sender.as_ref()
                        && let Ok(view) = sender.cast::<PasswordBox>()
                        && let Ok(value) = view.Password()
                        && let Some(model) = MODELS.with(|models| models.borrow().get(&id).cloned())
                    {
                        model.changed(value.to_string_lossy(), |value| set(&view, value));
                    }
                    Ok(())
                }));
                let cleanup = view.clone();
                ctx.on_cleanup(move || {
                    if let Ok(token) = token {
                        super::ignore_error(cleanup.RemovePasswordChanged(token));
                    }
                    MODELS.with(|models| models.borrow_mut().remove(&id));
                });
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    model.sync(
                        || {
                            native
                                .Password()
                                .map(|value| value.to_string_lossy())
                                .unwrap_or_default()
                        },
                        |value| set(&native, value),
                    )
                });
                view
            },
            |view| super::to_element(&view),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PLACEHOLDER, placeholder)
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        self.bind_keyed("font_family", move |view, ctx| {
            PROP_FONT_FAMILY.bind_if_changed(ctx, view, family);
        })
    }
}

fn set(view: &PasswordBox, value: &str) {
    super::ignore_error(view.SetPassword(&super::hstring(value)));
}
