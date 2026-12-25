use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, Color, FocusHandle, FontFamily, NativeView, ReturnKey, TextEditor};
use gtk4::prelude::*;
use kale_core::Signal;
use std::rc::Rc;

pub type SecureInput = NativeView<gtk4::Widget, gtk4::PasswordEntry>;

static PLACEHOLDER: Prop<SecureInput, gtk4::PasswordEntry, String> =
    Prop::new(|view, value| view.set_placeholder_text(Some(&value)));

fn text_widget(view: &gtk4::PasswordEntry) -> gtk4::Text {
    view.first_child()
        .and_downcast::<gtk4::Text>()
        .expect("GtkPasswordEntry contains a GtkText")
}

fn css(view: &gtk4::PasswordEntry) -> gtk4::CssProvider {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    text_widget(view)
        .style_context()
        .add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    provider
}

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::PasswordEntry::new();
                let text = text_widget(&view);
                text.set_input_purpose(gtk4::InputPurpose::Password);
                text.set_input_hints(
                    gtk4::InputHints::PRIVATE
                        | gtk4::InputHints::NO_SPELLCHECK
                        | gtk4::InputHints::NO_EMOJI,
                );
                text.set_enable_undo(false);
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
        .bind_theme_default("color", |view, ctx, theme| {
            bind_color(view, ctx, move || theme.read().colors.text_primary, false);
        })
        .bind_theme_default("placeholder_color", |view, ctx, theme| {
            bind_color(view, ctx, move || theme.read().colors.text_secondary, true);
        })
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            bind_color(view, ctx, color, false)
        })
    }

    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("placeholder_color", move |view, ctx| {
            bind_color(view, ctx, color, true)
        })
    }

    fn focus(self, focus: FocusHandle) -> Self {
        self.bind_setup(move |view, ctx| {
            super::text_input::bind_focus(ctx, text_widget(&view).upcast_ref(), focus);
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_first(
            Prop::<Self, _, bool>::new(|view: &gtk4::PasswordEntry, enabled| {
                view.set_sensitive(enabled);
            }),
            enabled,
        )
    }

    fn return_key(self, _: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            let handler = view.connect_activate(move |view| {
                if view.is_sensitive() {
                    on_submit();
                }
            });
            ctx.on_cleanup(move || view.disconnect(handler));
        })
    }

    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            let text = text_widget(&view);
            ctx.create_effect(move |_, prev: Option<bool>| {
                let next = revealed.read();
                if prev.unwrap_or(false) != next {
                    text.set_visibility(next);
                }
                next
            });
        })
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PLACEHOLDER, placeholder)
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        self.bind_keyed("font_family", move |view, ctx| {
            let provider = css(&view);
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

fn bind_color(
    view: gtk4::PasswordEntry,
    ctx: &mut kale_core::SetupContext,
    color: impl Signal<Value = Color> + 'static,
    placeholder: bool,
) {
    let provider = css(&view);
    ctx.create_effect(move |_, prev: Option<Color>| {
        let next = color.read();
        if prev != Some(next) {
            let value = super::label::css_color(next);
            let css = if placeholder {
                format!("text placeholder {{ color: {value}; }}")
            } else {
                format!("text {{ color: {value}; caret-color: {value}; }}")
            };
            provider.load_from_string(&css);
        }
        next
    });
}
