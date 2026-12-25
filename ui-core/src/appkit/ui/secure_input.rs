use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{
    self, Color, FocusHandle, FontFamily, FontWeight, NativeView, ReturnKey, TextEditor,
};
use kale_core::Signal;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControl, NSControlTextEditingDelegate, NSFont,
    NSForegroundColorAttributeName, NSSecureTextField, NSTextField, NSTextFieldDelegate,
    NSTextView, NSView,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNotification, NSObjectProtocol, NSSize, NSString,
};
use std::cell::{Cell, OnceCell, RefCell};

pub type SecureInput = NativeView<Retained<NSView>, Retained<PasswordField>>;

// AppKit uses different field editors for secure and plain text. Keep the
// registered host stable and transfer the responder between its two fields.
pub struct State {
    model: SecureModel,
    text_color: Cell<Option<Color>>,
    placeholder: RefCell<Option<String>>,
    placeholder_color: Cell<Option<Color>>,
    masked: Retained<NSTextField>,
    plain: Retained<NSTextField>,
    revealed: Cell<bool>,
    switching: Cell<bool>,
    report: OnceCell<Box<dyn Fn(bool)>>,
    submit: OnceCell<Box<dyn Fn()>>,
}

define_class!(
    #[unsafe(super(NSSecureTextField))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSecureMaskedField"]
    struct MaskedField;

    unsafe impl NSObjectProtocol for MaskedField {}

    impl MaskedField {
        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            if focused
                && let Some(host) = unsafe { self.superview() }
                    .and_then(|view| view.downcast::<PasswordField>().ok())
            {
                host.did_focus();
            }
            focused
        }
    }
);

define_class!(
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSecurePlainField"]
    struct PlainField;

    unsafe impl NSObjectProtocol for PlainField {}

    impl PlainField {
        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            if focused
                && let Some(host) = unsafe { self.superview() }
                    .and_then(|view| view.downcast::<PasswordField>().ok())
            {
                host.did_focus();
            }
            focused
        }
    }
);

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    #[name = "KaleSecureInput"]
    pub struct PasswordField;

    unsafe impl NSObjectProtocol for PasswordField {}
    unsafe impl NSTextFieldDelegate for PasswordField {}
    unsafe impl NSControlTextEditingDelegate for PasswordField {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _: &NSNotification) {
            if !self.ivars().switching.get() {
                self.ivars().model.changed(self.text(), |value| self.set_text(value));
            }
        }

        #[unsafe(method(controlTextDidBeginEditing:))]
        fn began(&self, _: &NSNotification) {
            self.did_focus();
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn ended(&self, _: &NSNotification) {
            self.report(false);
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        unsafe fn command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> bool {
            if command == sel!(insertNewline:) && self.active().isEnabled()
                && let Some(submit) = self.ivars().submit.get()
            {
                submit();
                return true.into();
            }
            false
        }
    }

    impl PasswordField {
        #[unsafe(method(fittingSize))]
        fn fitting_size(&self) -> NSSize {
            self.active().fittingSize()
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            self.active().intrinsicContentSize()
        }
    }
);

impl PasswordField {
    fn did_focus(&self) {
        self.configure_editor();
        self.report(true);
    }

    fn configure_editor(&self) {
        if let Some(editor) = self
            .active()
            .currentEditor()
            .and_then(|editor| editor.downcast::<NSTextView>().ok())
        {
            editor.setAllowsUndo(false);
            editor.setContinuousSpellCheckingEnabled(false);
            editor.setAutomaticSpellingCorrectionEnabled(false);
            editor.setAutomaticQuoteSubstitutionEnabled(false);
            editor.setAutomaticDashSubstitutionEnabled(false);
            editor.setAutomaticTextReplacementEnabled(false);
            editor.setAutomaticTextCompletionEnabled(false);
            if let Some(color) = self.ivars().text_color.get() {
                editor.setInsertionPointColor(Some(&super::label::native_color(color)));
            }
        }
    }

    fn apply_placeholder(&self) {
        let placeholder = self.ivars().placeholder.borrow();
        let Some(text) = placeholder.as_deref() else {
            return;
        };
        if let Some(color) = self.ivars().placeholder_color.get() {
            let color = super::label::native_color(color);
            let attributes = unsafe {
                NSDictionary::from_slices(
                    &[NSForegroundColorAttributeName],
                    &[&*color as &AnyObject],
                )
            };
            let hint = unsafe {
                NSAttributedString::initWithString_attributes(
                    NSAttributedString::alloc(),
                    &NSString::from_str(text),
                    Some(&attributes),
                )
            };
            for field in self.fields() {
                field.setPlaceholderAttributedString(Some(&hint));
            }
        } else {
            let hint = NSString::from_str(text);
            for field in self.fields() {
                field.setPlaceholderString(Some(&hint));
            }
        }
    }

    fn fields(&self) -> [&NSTextField; 2] {
        [&self.ivars().masked, &self.ivars().plain]
    }

    fn active(&self) -> &NSTextField {
        if self.ivars().revealed.get() {
            &self.ivars().plain
        } else {
            &self.ivars().masked
        }
    }

    fn report(&self, focused: bool) {
        if !self.ivars().switching.get()
            && let Some(report) = self.ivars().report.get()
        {
            report(focused);
        }
    }

    fn text(&self) -> String {
        let field = self.active();
        field.currentEditor().map_or_else(
            || field.stringValue().to_string(),
            |editor| editor.string().to_string(),
        )
    }

    fn set_text(&self, value: &str) {
        let value = NSString::from_str(value);
        if let Some(editor) = self.active().currentEditor() {
            editor.setString(&value);
        } else {
            self.active().setStringValue(&value);
        }
    }

    fn set_focus(&self, focused: bool) {
        if let Some(window) = self.window() {
            if focused && self.active().isEnabled() {
                window.makeFirstResponder(Some(self.active()));
                self.configure_editor();
            } else if !focused && self.active().currentEditor().is_some() {
                window.makeFirstResponder(None);
            }
            self.report(self.active().currentEditor().is_some());
        }
    }

    fn reveal(&self, revealed: bool) {
        let state = self.ivars();
        if revealed == state.revealed.get() {
            return;
        }
        let old = self.active();
        let selection = old.currentEditor().map(|editor| editor.selectedRange());
        let text = self.text();
        state.switching.set(true);
        self.set_focus(false);
        old.setHidden(true);
        old.setStringValue(&NSString::from_str(""));
        state.revealed.set(revealed);
        let field = self.active();
        field.setStringValue(&NSString::from_str(&text));
        field.setHidden(false);
        if let Some(selection) = selection {
            self.set_focus(true);
            if let Some(editor) = field.currentEditor() {
                editor.setSelectedRange(selection);
            }
        }
        state.switching.set(false);
        self.report(field.currentEditor().is_some());
        invalidate_layout(self);
    }
}

static COLOR: Prop<SecureInput, Retained<PasswordField>, Color> = Prop::new(|view, color| {
    view.ivars().text_color.set(Some(color));
    let color = super::label::native_color(color);
    for field in view.fields() {
        field.setTextColor(Some(&color));
    }
    if let Some(editor) = view
        .active()
        .currentEditor()
        .and_then(|editor| editor.downcast::<NSTextView>().ok())
    {
        editor.setInsertionPointColor(Some(&color));
    }
});

static PLACEHOLDER_COLOR: Prop<SecureInput, Retained<PasswordField>, Color> =
    Prop::new(|view, color| {
        view.ivars().placeholder_color.set(Some(color));
        view.apply_placeholder();
    });

static PLACEHOLDER: Prop<SecureInput, Retained<PasswordField>, String> = Prop::new(|view, text| {
    *view.ivars().placeholder.borrow_mut() = Some(text);
    view.apply_placeholder();
    invalidate_layout(view);
});

static PROP_FONT_FAMILY: Prop<SecureInput, Retained<PasswordField>, FontFamily> =
    Prop::new(|view, family| {
        let size = view
            .active()
            .font()
            .map_or_else(NSFont::systemFontSize, |font| font.pointSize());
        let font = super::label::rich_font(size, FontWeight::Regular, family);
        for field in view.fields() {
            field.setFont(Some(&font));
        }
        invalidate_layout(view);
    });

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let masked: Retained<MaskedField> =
                    unsafe { msg_send![MaskedField::alloc(mtm), init] };
                let plain: Retained<PlainField> =
                    unsafe { msg_send![PlainField::alloc(mtm), init] };
                let view = PasswordField::alloc(mtm).set_ivars(State {
                    model: SecureModel::new(editor),
                    text_color: Cell::new(None),
                    placeholder: RefCell::new(None),
                    placeholder_color: Cell::new(None),
                    masked: masked.into_super().into_super(),
                    plain: plain.into_super(),
                    revealed: Cell::new(false),
                    switching: Cell::new(false),
                    report: OnceCell::new(),
                    submit: OnceCell::new(),
                });
                let view: Retained<PasswordField> = unsafe { msg_send![super(view), init] };
                view.ivars().plain.setHidden(true);
                for field in view.fields() {
                    field.setFrame(view.bounds());
                    field.setAutoresizingMask(
                        NSAutoresizingMaskOptions::ViewWidthSizable
                            | NSAutoresizingMaskOptions::ViewHeightSizable,
                    );
                    if let Some(cell) = field.cell() {
                        cell.setUsesSingleLineMode(true);
                        cell.setAllowsUndo(false);
                    }
                    field.setAutomaticTextCompletionEnabled(false);
                    if field.respondsToSelector(sel!(setAllowsWritingTools:)) {
                        field.setAllowsWritingTools(false);
                    }
                    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*view))) };
                    view.addSubview(field);
                }
                let cleanup = view.clone();
                ctx.on_cleanup(move || {
                    for field in cleanup.fields() {
                        unsafe { field.setDelegate(None) };
                    }
                });
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    native
                        .ivars()
                        .model
                        .sync(|| native.text(), |value| native.set_text(value))
                });
                view
            },
            |view| view.into_super(),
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
            if let Some(report) = focus.bind(ctx, move |focused| target.set_focus(focused)) {
                report(view.active().currentEditor().is_some());
                let _ = view.ivars().report.set(Box::new(report));
            }
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_first(
            Prop::<Self, _, bool>::new(|view: &Retained<PasswordField>, enabled| {
                if !enabled {
                    view.set_focus(false);
                }
                for field in view.fields() {
                    field.setEnabled(enabled);
                }
            }),
            enabled,
        )
    }

    fn return_key(self, _: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.bind_setup(move |view, _| {
            let _ = view.ivars().submit.set(Box::new(on_submit));
        })
    }

    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| view.reveal(revealed.read()));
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
