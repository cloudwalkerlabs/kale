use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, FontFamily, NativeView, TextEditor};
use gtk4::prelude::*;
use kale_core::Signal;
use std::rc::Rc;

pub type SecureInput = NativeView<gtk4::Widget, gtk4::PasswordEntry>;

static PLACEHOLDER: Prop<SecureInput, gtk4::PasswordEntry, String> =
    Prop::new(|view, value| view.set_placeholder_text(Some(&value)));

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::PasswordEntry::new();
                let model = Rc::new(SecureModel::new(editor));
                let handler = view.connect_changed({
                    let model = model.clone();
                    move |view| model.changed(view.text().to_string(), |value| view.set_text(value))
                });
                let cleanup = view.clone();
                ctx.on_cleanup(move || cleanup.disconnect(handler));
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    model.sync(|| native.text().to_string(), |value| native.set_text(value))
                });
                view
            },
            |view| view.upcast(),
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
            let provider = gtk4::CssProvider::new();
            #[allow(deprecated)]
            view.style_context()
                .add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            if let Some(child) = view.first_child() {
                #[allow(deprecated)]
                child
                    .style_context()
                    .add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
            ctx.create_effect(move |_, prev: Option<FontFamily>| {
                let next = family.read();
                if prev != Some(next) {
                    let css = match next {
                        FontFamily::System => "",
                        FontFamily::Monospace => {
                            "entry, passwordentry, text { font-family: monospace; }"
                        }
                    };
                    provider.load_from_string(css);
                }
                next
            });
        })
    }
}
