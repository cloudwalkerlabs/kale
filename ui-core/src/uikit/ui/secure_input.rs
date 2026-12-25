use super::flex::invalidate_layout;
use crate::Prop;

use crate::widgets::secure_input::SecureModel;
use crate::widgets::{
    self, Color, FocusHandle, FontFamily, FontWeight, NativeView, ReturnKey, TextEditor,
};
use kale_core::Signal;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSAttributedString, NSDictionary, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSForegroundColorAttributeName, UIFont, UITextAutocapitalizationType, UITextAutocorrectionType,
    UITextField, UITextFieldDelegate, UITextInlinePredictionType, UITextInput, UITextInputTraits,
    UITextSmartDashesType, UITextSmartInsertDeleteType, UITextSmartQuotesType,
    UITextSpellCheckingType, UIView,
};
use std::cell::{Cell, OnceCell};

pub type SecureInput = NativeView<Retained<UIView>, Retained<PasswordField>>;

pub struct State {
    model: SecureModel,
    placeholder_color: Cell<Option<Color>>,
    report: OnceCell<Box<dyn Fn(bool)>>,
    submit: OnceCell<Box<dyn Fn()>>,
    return_key: Cell<objc2_ui_kit::UIReturnKeyType>,
}

define_class!(
    #[unsafe(super(UITextField))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    #[name = "KaleSecureInput"]
    pub struct PasswordField;

    unsafe impl NSObjectProtocol for PasswordField {}
    unsafe impl UITextFieldDelegate for PasswordField {
        #[unsafe(method(textFieldShouldReturn:))]
        fn submit(&self, _: &UITextField) -> bool {
            if self.isEnabled() && let Some(submit) = self.ivars().submit.get() {
                submit();
                return false.into();
            }
            true
        }
    }

    impl PasswordField {
        // UIKit queries these traits when it creates the input session.
        #[unsafe(method(returnKeyType))]
        fn return_key_type(&self) -> objc2_ui_kit::UIReturnKeyType {
            self.ivars().return_key.get()
        }

        #[unsafe(method(autocorrectionType))]
        fn autocorrection_type(&self) -> UITextAutocorrectionType {
            UITextAutocorrectionType::No
        }

        #[unsafe(method(autocapitalizationType))]
        fn autocapitalization_type(&self) -> UITextAutocapitalizationType {
            UITextAutocapitalizationType::None
        }

        #[unsafe(method(spellCheckingType))]
        fn spell_checking_type(&self) -> UITextSpellCheckingType {
            UITextSpellCheckingType::No
        }

        #[unsafe(method(smartQuotesType))]
        fn smart_quotes_type(&self) -> UITextSmartQuotesType {
            UITextSmartQuotesType::No
        }

        #[unsafe(method(smartDashesType))]
        fn smart_dashes_type(&self) -> UITextSmartDashesType {
            UITextSmartDashesType::No
        }

        #[unsafe(method(smartInsertDeleteType))]
        fn smart_insert_delete_type(&self) -> UITextSmartInsertDeleteType {
            UITextSmartInsertDeleteType::No
        }

        #[unsafe(method(inlinePredictionType))]
        fn inline_prediction_type(&self) -> UITextInlinePredictionType {
            UITextInlinePredictionType::No
        }

        #[unsafe(method_id(textContentType))]
        fn text_content_type(&self) -> Retained<NSString> {
            NSString::from_str("")
        }

        #[unsafe(method(editingChanged:))]
        fn changed(&self, _: &UITextField) {
            self.ivars().model.changed(text(self), |value| self.setText(Some(&NSString::from_str(value))));
        }

        #[unsafe(method(becomeFirstResponder))]
        fn gain_focus(&self) -> bool {
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            if focused && let Some(report) = self.ivars().report.get() {
                report(true);
            }
            focused
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign(&self) -> bool {
            let resigned = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned && let Some(report) = self.ivars().report.get() {
                report(false);
            }
            resigned
        }

        #[unsafe(method(undoManager))]
        fn undo_manager(&self) -> *mut AnyObject {
            std::ptr::null_mut()
        }
    }
);

static COLOR: Prop<SecureInput, Retained<PasswordField>, Color> = Prop::new(|view, color| {
    view.setTextColor(Some(&super::label::native_color(color)));
});

static PLACEHOLDER_COLOR: Prop<SecureInput, Retained<PasswordField>, Color> =
    Prop::new(|view, color| {
        view.ivars().placeholder_color.set(Some(color));
        let Some(placeholder) = view
            .placeholder()
            .or_else(|| view.attributedPlaceholder().map(|hint| hint.string()))
        else {
            return;
        };
        let color = super::label::native_color(color);
        let attributes = unsafe {
            NSDictionary::from_slices(&[NSForegroundColorAttributeName], &[&*color as &AnyObject])
        };
        let hint = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &placeholder,
                Some(&attributes),
            )
        };
        view.setAttributedPlaceholder(Some(&hint));
    });

static PLACEHOLDER: Prop<SecureInput, Retained<PasswordField>, String> = Prop::new(|view, text| {
    view.setPlaceholder(Some(&NSString::from_str(&text)));
    if let Some(color) = view.ivars().placeholder_color.get() {
        PLACEHOLDER_COLOR.call(view, color);
    }
    invalidate_layout(view);
});

static PROP_FONT_FAMILY: Prop<SecureInput, Retained<PasswordField>, FontFamily> =
    Prop::new(|view, family| {
        let size = view
            .font()
            .map_or_else(UIFont::systemFontSize, |font| unsafe { font.pointSize() });
        let font = super::label::rich_font(size, FontWeight::Regular, family);
        view.setFont(Some(&font));
        invalidate_layout(view);
    });

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = PasswordField::alloc(mtm).set_ivars(State {
                    model: SecureModel::new(editor),
                    placeholder_color: Cell::new(None),
                    report: OnceCell::new(),
                    submit: OnceCell::new(),
                    return_key: Cell::new(objc2_ui_kit::UIReturnKeyType::Default),
                });
                let view: Retained<PasswordField> = unsafe { msg_send![super(view), init] };
                view.setSecureTextEntry(true);
                view.setDelegate(Some(ProtocolObject::from_ref(&*view)));
                unsafe {
                    view.addTarget_action_forControlEvents(
                        Some(&view),
                        objc2::sel!(editingChanged:),
                        objc2_ui_kit::UIControlEvents::EditingChanged,
                    );
                }
                let cleanup = view.clone();
                ctx.on_cleanup(move || cleanup.setDelegate(None));
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    native.ivars().model.sync(
                        || text(&native),
                        |value| native.setText(Some(&NSString::from_str(value))),
                    )
                });
                view
            },
            |view| view.into_super().into_super().into_super(),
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

    fn focus(self, focus: FocusHandle) -> Self {
        self.bind_setup(move |view, ctx| {
            let target = view.clone();
            if let Some(report) = focus.bind(ctx, move |focused| {
                if focused && target.isEnabled() {
                    target.becomeFirstResponder();
                } else if !focused && target.isFirstResponder() {
                    target.resignFirstResponder();
                }
            }) {
                report(view.isFirstResponder());
                let _ = view.ivars().report.set(Box::new(report));
            }
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_first(
            Prop::<Self, _, bool>::new(|view: &Retained<PasswordField>, enabled| {
                if !enabled && view.isFirstResponder() {
                    view.resignFirstResponder();
                }
                view.setEnabled(enabled);
            }),
            enabled,
        )
    }

    fn return_key(self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.bind_setup(move |view, _| {
            view.ivars()
                .return_key
                .set(super::text_view::native_return_key(key));
            let _ = view.ivars().submit.set(Box::new(on_submit));
        })
    }

    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<bool>| {
                let secure = !revealed.read();
                if prev.unwrap_or(true) == secure {
                    return secure;
                }
                let start = view.beginningOfDocument();
                let selection = view.selectedTextRange().map(|range| {
                    (
                        view.offsetFromPosition_toPosition(&start, &range.start()),
                        view.offsetFromPosition_toPosition(&start, &range.end()),
                    )
                });
                let font = view.font();
                let text = view.text();
                view.setSecureTextEntry(secure);
                // UIKit can clear secure text on the first edit after a toggle;
                // clearing first prevents `setText:` from short-circuiting on equal text.
                view.setText(None);
                view.setText(text.as_deref());
                view.setFont(font.as_deref());
                if let Some((a, b)) = selection {
                    let start = view.beginningOfDocument();
                    if let (Some(a), Some(b)) = (
                        view.positionFromPosition_offset(&start, a),
                        view.positionFromPosition_offset(&start, b),
                    ) {
                        view.setSelectedTextRange(
                            view.textRangeFromPosition_toPosition(&a, &b).as_deref(),
                        );
                    }
                }
                secure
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

fn text(view: &UITextField) -> String {
    view.text()
        .map(|value| value.to_string())
        .unwrap_or_default()
}
