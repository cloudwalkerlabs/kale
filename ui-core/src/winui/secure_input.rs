use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, Color, FocusHandle, FontFamily, NativeView, ReturnKey, TextEditor};
use kale_core::Signal;
use naui_winui3::Microsoft::UI::Xaml::{
    Controls::{Control, PasswordBox},
    FocusState,
    Input::KeyEventHandler,
    Markup::XamlReader,
    RoutedEventHandler,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows_core::Interface;

pub type SecureInput = NativeView<super::NativeViewHandle, PasswordBox>;

static COLOR: Prop<SecureInput, PasswordBox, Color> = Prop::new(|view, color| {
    if let Ok(brush) = super::label::color_brush(color) {
        if let Ok(resources) = view.Resources() {
            for key in [
                "TextControlForeground",
                "TextControlForegroundPointerOver",
                "TextControlForegroundFocused",
            ] {
                super::button::set_resource_brush(&resources, key, &brush);
            }
        }
        super::ignore_error(view.SetForeground(&brush));
    }
});

static PLACEHOLDER_COLOR: Prop<SecureInput, PasswordBox, Color> = Prop::new(|view, color| {
    if let Ok(brush) = super::label::color_brush(color)
        && let Ok(resources) = view.Resources()
    {
        for key in [
            "TextControlPlaceholderForeground",
            "TextControlPlaceholderForegroundPointerOver",
            "TextControlPlaceholderForegroundFocused",
        ] {
            super::button::set_resource_brush(&resources, key, &brush);
        }
    }
});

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
    static STATES: RefCell<HashMap<usize, State>> = RefCell::new(HashMap::new());
}
struct State {
    model: Rc<SecureModel>,
    report: Option<Rc<dyn Fn(bool)>>,
    submit: Option<Rc<dyn Fn()>>,
}

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = PasswordBox::new().expect("failed to create WinUI PasswordBox");
                super::ignore_error(view.SetIsPasswordRevealButtonEnabled(false));
                let model = Rc::new(SecureModel::new(editor));
                let id = super::com_identity(&view);
                STATES.with(|states| {
                    states.borrow_mut().insert(
                        id,
                        State {
                            model: model.clone(),
                            report: None,
                            submit: None,
                        },
                    )
                });
                let token = view.PasswordChanged(&RoutedEventHandler::new(move |sender, _| {
                    if let Some(sender) = sender.as_ref()
                        && let Ok(view) = sender.cast::<PasswordBox>()
                        && let Ok(value) = view.Password()
                        && let Some(model) = STATES.with(|states| {
                            states.borrow().get(&id).map(|state| state.model.clone())
                        })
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
                    STATES.with(|states| states.borrow_mut().remove(&id));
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
        .input_colors(COLOR, PLACEHOLDER_COLOR)
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            COLOR.bind_if_changed(ctx, view, color)
        })
    }

    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("placeholder_color", move |view, ctx| {
            PLACEHOLDER_COLOR.bind_if_changed(ctx, view, color)
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_first(
            Prop::<Self, _, bool>::new(|view: &PasswordBox, enabled| {
                super::ignore_error(view.SetIsEnabled(enabled));
            }),
            enabled,
        )
    }

    fn focus(self, focus: FocusHandle) -> Self {
        self.bind_setup(move |view, ctx| {
            let target = view.clone();
            let Some(report) = focus.bind(ctx, move |focused| {
                if focused {
                    super::ignore_error(target.Focus(FocusState::Programmatic));
                } else if target
                    .FocusState()
                    .is_ok_and(|state| state != FocusState::Unfocused)
                    && target.IsEnabled().unwrap_or(false)
                {
                    // XAML moves focus when the current control becomes disabled.
                    super::ignore_error(target.SetIsEnabled(false));
                    super::ignore_error(target.SetIsEnabled(true));
                }
            }) else {
                return;
            };
            report(
                view.FocusState()
                    .is_ok_and(|state| state != FocusState::Unfocused),
            );
            let id = super::com_identity(&view);
            STATES.with(|states| {
                if let Some(state) = states.borrow_mut().get_mut(&id) {
                    state.report = Some(Rc::new(report));
                }
            });
            let got = view.GotFocus(&RoutedEventHandler::new(move |_, _| {
                notify(id, true);
                Ok(())
            }));
            let lost = view.LostFocus(&RoutedEventHandler::new(move |_, _| {
                notify(id, false);
                Ok(())
            }));
            ctx.on_cleanup(move || {
                if let Ok(token) = got {
                    super::ignore_error(view.RemoveGotFocus(token));
                }
                if let Ok(token) = lost {
                    super::ignore_error(view.RemoveLostFocus(token));
                }
            });
        })
    }

    fn return_key(self, _: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            let id = super::com_identity(&view);
            STATES.with(|states| {
                if let Some(state) = states.borrow_mut().get_mut(&id) {
                    state.submit = Some(Rc::new(on_submit));
                }
            });
            let token = view.PreviewKeyDown(&KeyEventHandler::new(move |sender, args| {
                if let Some(args) = args.as_ref()
                    && args
                        .Key()
                        .is_ok_and(|key| key == windows::System::VirtualKey::Enter)
                    && let Some(sender) = sender.as_ref()
                    && let Ok(view) = sender.cast::<PasswordBox>()
                    && view.IsEnabled().unwrap_or(false)
                    && let Some(callback) = STATES.with(|states| {
                        states
                            .borrow()
                            .get(&id)
                            .and_then(|state| state.submit.clone())
                    })
                {
                    super::ignore_error(args.SetHandled(true));
                    callback();
                }
                Ok(())
            }));
            ctx.on_cleanup(move || {
                if let Ok(token) = token {
                    super::ignore_error(view.RemovePreviewKeyDown(token));
                }
            });
        })
    }

    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<bool>| {
                let next = revealed.read();
                if prev != Some(next) {
                    super::ignore_error(set_reveal_mode(&view, next));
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
            PROP_FONT_FAMILY.bind_if_changed(ctx, view, family);
        })
    }
}

fn set(view: &PasswordBox, value: &str) {
    super::ignore_error(view.SetPassword(&super::hstring(value)));
}

fn notify(id: usize, focused: bool) {
    if let Some(report) = STATES.with(|states| {
        states
            .borrow()
            .get(&id)
            .and_then(|state| state.report.clone())
    }) {
        report(focused);
    }
}

fn set_reveal_mode(view: &PasswordBox, revealed: bool) -> windows_core::Result<()> {
    // naui exposes the dependency property but omits the enum setter.
    // Let XAML box the WinUI enum so SetValue receives the correct type.
    let mode = if revealed { "Visible" } else { "Hidden" };
    let xaml = format!(
        r#"<PasswordBox xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" PasswordRevealMode="{mode}"/>"#
    );
    let source: PasswordBox = XamlReader::Load(&super::hstring(xaml))?.cast()?;
    let property = PasswordBox::PasswordRevealModeProperty()?;
    view.SetValue(&property, &source.GetValue(&property)?)
}
