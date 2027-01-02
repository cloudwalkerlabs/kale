//! `TextInput` on AppKit: an `NSTextView` that projects a [`TextEditor`].
//!
//! The view is its own delegate. Every edit reaches
//! `textView:shouldChangeTextInRange:replacementString:` before it lands, where
//! the editor accepts, rejects or replaces it; every selection change reaches
//! `textView:willChangeSelectionFromCharacterRange:toCharacterRange:`, where
//! the editor picks the selection to show. Marked text is proposed as a
//! composition (the `setMarkedText:` override flags it), and the editor's
//! verdict on the whole composition is applied once it is committed.
//!
//! Changes the app makes to the editor are replayed into the view as range
//! edits by an effect. Native undo is off.

use super::flex::invalidate_layout;
use crate::encoding::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::widgets::text_input::contains_line_break;
use crate::widgets::{
    Color, Edit, EditOrigin, FocusHandle, FontFamily, FontWeight, Modifier, NativeView, ReturnKey,
    RichText, RichTextStyle, Selection, TextEditor, WithModifier,
};
use kale_core::{Component, SetupContext, Signal};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAttributedStringNSExtendedStringDrawing, NSColor, NSFont, NSFontAttributeName, NSFontManager,
    NSFontTraitMask, NSForegroundColorAttributeName, NSStringDrawingOptions,
    NSStringNSExtendedStringDrawing, NSTextDelegate, NSTextInputClient, NSTextView,
    NSTextViewDelegate, NSUnderlineStyleAttributeName, NSView,
};
use objc2_foundation::{
    NSDictionary, NSMutableAttributedString, NSNotification, NSNumber, NSObjectProtocol, NSRange,
    NSRect, NSSize, NSString,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::rc::Rc;

type Setup = Box<dyn FnOnce(&mut SetupContext, &Retained<NSTextView>)>;

pub struct TextInput {
    setup: Vec<Setup>,
    editor: TextEditor,
    font_size: Option<Box<dyn Signal<Value = f64>>>,
    font_family: Option<Box<dyn Signal<Value = FontFamily>>>,
    color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    placeholder_color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    focus: Option<FocusHandle>,
    single_line: bool,
    submit: Option<(ReturnKey, Box<dyn Fn()>)>,
    placeholder: Option<Box<dyn Signal<Value = String>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
    read_only: Option<Box<dyn Signal<Value = bool>>>,
    formatting: Option<Box<dyn Signal<Value = (RichText, RichTextStyle)>>>,
    modifier: Modifier,
}

pub type TextView = TextInput;

impl TextInput {
    /// Runs once per mount on the UI thread, after Kale creates the
    /// `NSTextView`, installs its delegate, binds properties, and syncs the
    /// initial [`TextEditor`] state.
    ///
    /// Callbacks run in registration order and receive the live `NSTextView`
    /// backing this widget. Layout may still be pending when setup runs.
    /// Keep Kale's delegate intact so typing, selection, edit filtering, and
    /// IME composition continue to go through [`TextEditor`]. Register any
    /// observer removal with [`SetupContext::on_cleanup`], cloning the handle
    /// only if removal requires it.
    pub fn on_setup(
        mut self,
        setup: impl FnOnce(&mut SetupContext, &Retained<NSTextView>) + 'static,
    ) -> Self {
        self.setup.push(Box::new(setup));
        self
    }

    /// Experimental AppKit projection of a committed rich-text snapshot and
    /// the active typing style. The snapshot must match the editor's text once
    /// composition has ended.
    #[doc(hidden)]
    pub fn experimental_formatting(
        mut self,
        formatting: impl Signal<Value = (RichText, RichTextStyle)> + 'static,
    ) -> Self {
        self.formatting = Some(Box::new(formatting));
        self
    }
}

struct Shared {
    editor: TextEditor,
    single_line: bool,
    submit: Option<Box<dyn Fn()>>,
    /// The editor revision the view shows. `None` until the first sync.
    synced: Cell<Option<u64>>,
    /// Set while we change the view ourselves, so its callbacks stay quiet.
    applying: Cell<bool>,
    /// Set while the input method is setting marked text.
    marking: Cell<bool>,
    /// Set once the component is disposed so a retained old view cannot touch
    /// the shared [`TextEditor`].
    disposed: Cell<bool>,
    rich: bool,
    formatting_dirty: Cell<bool>,
}

#[derive(Default)]
struct Ivars {
    shared: OnceCell<Shared>,
    report_focus: OnceCell<Box<dyn Fn(bool)>>,
    placeholder: RefCell<Option<Retained<NSString>>>,
    placeholder_color: RefCell<Option<Retained<NSColor>>>,
    placeholder_font: RefCell<Option<Retained<NSFont>>>,
    reveal_selection: OnceCell<Rc<dyn Fn()>>,
}

define_class!(
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    #[name = "KaleTextView"]
    struct KaleTextView;

    unsafe impl NSObjectProtocol for KaleTextView {}

    impl KaleTextView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, rect: NSRect) {
            unsafe { let _: () = msg_send![super(self), drawRect: rect]; }
            let placeholder = self.ivars().placeholder.borrow();
            if let Some(placeholder) = placeholder.as_ref()
                && self.string().is_empty()
            {
                let mut point = self.textContainerOrigin();
                if let Some(container) = unsafe { self.textContainer() } {
                    point.x += container.lineFragmentPadding();
                }
                let color = self
                    .ivars()
                    .placeholder_color
                    .borrow()
                    .clone()
                    .unwrap_or_else(NSColor::placeholderTextColor);
                let font = self
                    .ivars()
                    .placeholder_font
                    .borrow()
                    .clone()
                    .or_else(|| self.font())
                    .unwrap_or_else(|| NSFont::systemFontOfSize(NSFont::systemFontSize()));
                let attrs = unsafe {
                    NSDictionary::from_slices(
                        &[NSForegroundColorAttributeName, NSFontAttributeName],
                        &[&*color as &AnyObject, &*font as &AnyObject],
                    )
                };
                unsafe { let _: () = msg_send![placeholder, drawAtPoint: point, withAttributes: &*attrs]; }
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            if focused && let Some(report) = self.ivars().report_focus.get() {
                report(true);
            }
            focused
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let resigned = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned && let Some(report) = self.ivars().report_focus.get() {
                report(false);
            }
            resigned
        }


        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        unsafe fn set_marked_text(
            &self,
            string: &AnyObject,
            selected: NSRange,
            replacement: NSRange,
        ) {
            let shared = self.shared();
            let was_marking = shared.marking.replace(true);
            unsafe {
                let _: () = msg_send![
                    super(self),
                    setMarkedText: string,
                    selectedRange: selected,
                    replacementRange: replacement
                ];
            }
            shared.marking.set(was_marking);
            // Setting empty marked text cancels the composition without a
            // text change, so there is no `textDidChange:` to end it.
            if !self.hasMarkedText() {
                self.end_composition();
            }
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
            self.end_composition();
        }

        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            unsafe {
                if self.shared().rich {
                    self.pasteAsPlainText(sender);
                } else {
                    let _: () = msg_send![super(self), paste: sender];
                }
            }
        }
    }

    unsafe impl NSTextDelegate for KaleTextView {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            if self.shared().rich {
                self.shared().formatting_dirty.set(true);
            }
            self.text_layout_changed();
            if !self.hasMarkedText() {
                self.end_composition();
            }
        }
    }

    unsafe impl NSTextViewDelegate for KaleTextView {
        #[unsafe(method(textView:shouldChangeTextInRange:replacementString:))]
        fn should_change_text(
            &self,
            _text_view: &NSTextView,
            range: NSRange,
            replacement: Option<&NSString>,
        ) -> bool {
            self.propose_edit(range, replacement)
        }

        #[unsafe(method(textView:doCommandBySelector:))]
        fn do_command(&self, _view: &NSTextView, command: Sel) -> bool {
            let shared = self.shared();
            if !shared.single_line || self.hasMarkedText() || !self.isEditable() {
                false
            } else if command == sel!(insertNewline:) {
                if let Some(submit) = &shared.submit {
                    submit();
                }
                true
            } else {
                command == sel!(insertNewlineIgnoringFieldEditor:)
                    || command == sel!(insertLineBreak:)
            }
        }

        #[unsafe(method(textView:willChangeSelectionFromCharacterRange:toCharacterRange:))]
        fn will_change_selection(
            &self,
            _text_view: &NSTextView,
            _old: NSRange,
            new: NSRange,
        ) -> NSRange {
            let shared = self.shared();
            if shared.applying.get() {
                return new;
            }
            if self.sync() {
                return self.model_selection();
            }
            let editor = &shared.editor;
            let proposed = editor.with_state_untracked(|state| {
                let range = byte_range(&state.text, new);
                Selection::new(range.start, range.end)
            });
            let decided = editor.propose_selection(proposed);
            shared.synced.set(Some(editor.revision()));
            editor.with_state_untracked(|state| utf16_range(&state.text, decided.range()))
        }
    }
);

impl KaleTextView {
    fn new(
        mtm: MainThreadMarker,
        editor: TextEditor,
        single_line: bool,
        submit: Option<Box<dyn Fn()>>,
        rich: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().shared.set(Shared {
            editor,
            single_line,
            submit,
            synced: Cell::new(None),
            applying: Cell::new(false),
            marking: Cell::new(false),
            disposed: Cell::new(false),
            rich,
            formatting_dirty: Cell::new(rich),
        });
        if single_line && let Some(container) = unsafe { this.textContainer() } {
            container.setMaximumNumberOfLines(1);
        }
        if !single_line {
            let weak = Weak::new(&*this);
            let reveal = crate::apple::app_loop::after_native_callback(mtm, move || {
                if let Some(view) = weak.load()
                    && view.has_keyboard_focus()
                {
                    if let Some(scroll) = view.enclosingScrollView() {
                        scroll.layoutSubtreeIfNeeded();
                        view.scrollRangeToVisible(view.selectedRange());
                    }
                }
            });
            let _ = this.ivars().reveal_selection.set(reveal);
        }
        this.setRichText(rich);
        if rich {
            this.setUsesFontPanel(false);
            this.setUsesRuler(false);
            this.setImportsGraphics(false);
        }
        this.setAllowsUndo(false);
        this.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this
    }

    fn text_layout_changed(&self) {
        if let Some(reveal) = self.ivars().reveal_selection.get() {
            invalidate_layout(self);
            if self.has_keyboard_focus() {
                reveal();
            }
        }
    }

    fn measure_multiline(&self, width: f64) -> Option<NSSize> {
        if self.shared().single_line {
            return None;
        }
        let inset = self.textContainerInset();
        let line_padding = unsafe { self.textContainer() }
            .map_or(0.0, |container| container.lineFragmentPadding());
        let horizontal_padding = 2.0 * (inset.width + line_padding);
        let font = self
            .font()
            .unwrap_or_else(|| NSFont::systemFontOfSize(NSFont::systemFontSize()));
        let attributes =
            unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
        let mut text = self.string().to_string();
        let has_empty_line =
            text.is_empty() || text.ends_with(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}']);
        let bounds = NSSize::new(
            (width.min(f64::MAX) - horizontal_padding).max(1.0),
            f64::MAX,
        );
        let options = NSStringDrawingOptions::UsesLineFragmentOrigin
            | NSStringDrawingOptions::UsesFontLeading;
        let measured = if self.shared().rich
            && let Some(storage) = unsafe { self.textStorage() }
        {
            let measured_text = NSMutableAttributedString::initWithAttributedString(
                NSMutableAttributedString::alloc(),
                &storage,
            );
            if has_empty_line {
                let end = unsafe {
                    NSMutableAttributedString::initWithString_attributes(
                        NSMutableAttributedString::alloc(),
                        &NSString::from_str("\u{200b}"),
                        Some(&self.typingAttributes()),
                    )
                };
                measured_text.appendAttributedString(&end);
            }
            measured_text.boundingRectWithSize_options_context(bounds, options, None)
        } else {
            if has_empty_line {
                text.push('\u{200b}');
            }
            unsafe {
                NSString::from_str(&text).boundingRectWithSize_options_attributes_context(
                    bounds,
                    options,
                    Some(&attributes),
                    None,
                )
            }
        };
        Some(NSSize::new(
            (measured.size.width + horizontal_padding).ceil(),
            (measured.size.height + 2.0 * inset.height).ceil(),
        ))
    }

    fn has_keyboard_focus(&self) -> bool {
        self.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| Retained::as_ptr(&responder).cast::<Self>() == self)
    }

    fn propose_edit(&self, range: NSRange, replacement: Option<&NSString>) -> bool {
        let shared = self.shared();
        if shared.applying.get() {
            return true;
        }
        // Attribute-only changes have no replacement string.
        let Some(replacement) = replacement else {
            return !shared.rich;
        };
        if shared.single_line && contains_line_break(&replacement.to_string()) {
            return false;
        }
        // An app edit the effect has not shown yet: show it, and drop
        // this edit, whose range refers to the old text.
        if self.sync() {
            return false;
        }

        let editor = &shared.editor;
        let proposed = editor.with_state_untracked(|state| {
            Edit::new(byte_range(&state.text, range), replacement.to_string())
        });
        let origin = if shared.marking.get() || self.hasMarkedText() {
            EditOrigin::Composition
        } else {
            EditOrigin::User
        };

        // The text before the edit, in case we apply a different one.
        let before = self.string().to_string();
        let decided = editor.propose_edit(proposed.clone(), origin);
        shared.synced.set(Some(editor.revision()));

        match decided {
            Some(edit) if edit == proposed => true,
            None => false,
            Some(edit) => {
                self.apply_edits(before, [edit]);
                self.show_selection();
                self.text_layout_changed();
                false
            }
        }
    }

    fn shared(&self) -> &Shared {
        self.ivars().shared.get().expect("set in new")
    }

    /// Show the editor's changes since the last sync. Returns whether there
    /// were any.
    fn sync(&self) -> bool {
        let shared = self.shared();
        let editor = &shared.editor;
        let revision = editor.revision();
        if shared.synced.get() == Some(revision) {
            return false;
        }

        let applying = shared.applying.replace(true);
        if self.hasMarkedText() {
            // The app changed the text under a composition: tell the input
            // method before the marked text moves.
            if let Some(context) = self.inputContext() {
                context.discardMarkedText();
            }
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
        }

        match shared.synced.get().and_then(|s| editor.changes_since(s)) {
            Some(edits) if !edits.is_empty() => {
                self.apply_edits(self.string().to_string(), edits);
                shared.formatting_dirty.set(shared.rich);
            }
            Some(_) => {}
            None => {
                let text = editor.with_state_untracked(|state| state.text.clone());
                self.setString(&NSString::from_str(&text));
                shared.formatting_dirty.set(shared.rich);
            }
        }
        shared.applying.set(applying);
        shared.synced.set(Some(revision));
        self.show_selection();
        invalidate_layout(self);
        true
    }

    /// Apply `edits`, whose ranges are byte offsets into `text` as each finds
    /// it, to the native text, which currently reads `text`.
    fn apply_edits(&self, mut text: String, edits: impl IntoIterator<Item = Edit>) {
        let shared = self.shared();
        let applying = shared.applying.replace(true);
        for edit in edits {
            let range = utf16_range(&text, edit.range.clone());
            self.replaceCharactersInRange_withString(range, &NSString::from_str(&edit.text));
            text.replace_range(edit.range, &edit.text);
        }
        shared.applying.set(applying);
    }

    fn model_selection(&self) -> NSRange {
        self.shared()
            .editor
            .with_state_untracked(|state| utf16_range(&state.text, state.selection.range()))
    }

    fn show_selection(&self) {
        let shared = self.shared();
        let range = self.model_selection();
        let applying = shared.applying.replace(true);
        self.setSelectedRange(range);
        shared.applying.set(applying);
    }

    fn end_composition(&self) {
        let shared = self.shared();
        if shared.applying.get() || shared.disposed.get() {
            return;
        }
        // Show any app edit the effect has not shown yet (it may have ended
        // the composition itself), so `synced` below only covers changes the
        // view has applied.
        self.sync();
        let editor = &shared.editor;
        if shared.rich && editor.with_state_untracked(|state| state.composition.is_some()) {
            shared.formatting_dirty.set(true);
        }
        let before = self.string().to_string();
        if let Some(correction) = editor.end_composition() {
            self.apply_edits(before, [correction]);
            self.show_selection();
            self.text_layout_changed();
        }
        shared.synced.set(Some(editor.revision()));
    }

    fn attributes(
        &self,
        style: RichTextStyle,
        size: f64,
        family: FontFamily,
        base_color: Color,
    ) -> Retained<NSDictionary<NSString, AnyObject>> {
        let mut font = super::label::rich_font(size, style.weight.unwrap_or_default(), family);
        if style.italic {
            font = NSFontManager::sharedFontManager(self.mtm())
                .convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask);
        }
        let color = super::label::native_color(style.color.unwrap_or(base_color));
        let underline = NSNumber::new_i32(i32::from(style.underline));
        unsafe {
            NSDictionary::from_slices(
                &[
                    NSFontAttributeName,
                    NSForegroundColorAttributeName,
                    NSUnderlineStyleAttributeName,
                ],
                &[&*font, &*color, &*underline],
            )
        }
    }

    fn show_formatting(
        &self,
        content: &RichText,
        typing: RichTextStyle,
        size: f64,
        family: FontFamily,
        color: Color,
        update_runs: bool,
    ) {
        let shared = self.shared();
        let applying = shared.applying.replace(true);
        if update_runs && let Some(storage) = unsafe { self.textStorage() } {
            let selection = self.selectedRange();
            let base = self.attributes(RichTextStyle::default(), size, family, color);
            storage.beginEditing();
            unsafe {
                storage.setAttributes_range(Some(&base), NSRange::new(0, storage.length()));
                for (range, style) in crate::apple::rich_text::utf16_runs(content) {
                    let attributes = self.attributes(style, size, family, color);
                    storage.setAttributes_range(Some(&attributes), range);
                }
            }
            storage.endEditing();
            if self.selectedRange() != selection {
                self.setSelectedRange(selection);
            }
        }
        unsafe { self.setTypingAttributes(&self.attributes(typing, size, family, color)) };
        shared.applying.set(applying);
        if update_runs {
            invalidate_layout(self);
        }
    }
}

pub(super) fn measure_multiline(view: &NSView, width: f64) -> Option<NSSize> {
    view.downcast_ref::<KaleTextView>()?
        .measure_multiline(width)
}

fn byte_range(text: &str, range: NSRange) -> Range<usize> {
    utf16_to_byte_offset(text, range.location)
        ..utf16_to_byte_offset(text, range.location + range.length)
}

fn utf16_range(text: &str, range: Range<usize>) -> NSRange {
    let start = byte_to_utf16_offset(text, range.start);
    NSRange::new(start, byte_to_utf16_offset(text, range.end) - start)
}

impl Component for TextInput {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            setup,
            editor,
            font_size,
            font_family,
            color,
            placeholder_color,
            focus,
            single_line,
            submit,
            placeholder,
            enabled,
            read_only,
            formatting,
            modifier,
        } = *self;

        let on_submit = submit.map(|(_, callback)| callback);
        let rich = formatting.is_some();
        let text_view = NativeView::from_parts(
            move |ctx| {
                let view = KaleTextView::new(
                    MainThreadMarker::new().unwrap(),
                    editor,
                    single_line,
                    on_submit,
                    rich,
                );
                // Register before NativeView detaches the view and before
                // on_setup callbacks can register their own cleanup.
                let retiring = view.clone();
                ctx.on_cleanup(move || {
                    let shared = retiring.shared();
                    shared.disposed.set(true);
                    retiring.setDelegate(None);
                    // A detached view may never receive unmarkText. Finish
                    // its marked edit in the model so a remount starts clean.
                    if retiring.hasMarkedText() {
                        shared.editor.end_composition();
                    }
                });
                view
            },
            |v| v.into_super().into_super().into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if enabled.is_some() || read_only.is_some() {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let enabled = enabled.as_ref().is_none_or(|signal| signal.read());
                let read_only = read_only.as_ref().is_some_and(|signal| signal.read());
                if !enabled
                    && view.has_keyboard_focus()
                    && let Some(window) = view.window()
                {
                    window.makeFirstResponder(None);
                }
                view.setEditable(enabled && !read_only);
                view.setSelectable(enabled);
            });
        }

        if let Some(focus) = focus {
            let view = text_view.clone();
            let apply = move |focused| {
                if let Some(window) = view.window() {
                    if focused {
                        window.makeFirstResponder(Some(&view));
                    } else if view.has_keyboard_focus() {
                        window.makeFirstResponder(None);
                    }
                }
            };
            if let Some(report) = focus.bind(ctx, apply) {
                report(text_view.has_keyboard_focus());
                let _ = text_view.ivars().report_focus.set(Box::new(report));
            }
        }

        let mut font_size = font_size;
        let mut font_family = font_family;
        if !rich && (font_size.is_some() || font_family.is_some()) {
            let text_view = text_view.clone();
            let font_size = font_size.take();
            let font_family = font_family.take();
            let default_size = text_view
                .font()
                .map_or_else(NSFont::systemFontSize, |font| font.pointSize());
            ctx.create_effect(move |_, prev: Option<(f64, FontFamily)>| {
                let size = font_size.as_ref().map_or(default_size, Signal::read);
                let family = font_family
                    .as_ref()
                    .map_or(FontFamily::System, Signal::read);
                if prev != Some((size, family)) {
                    let font = super::label::rich_font(size, FontWeight::Regular, family);
                    text_view.setFont(Some(&font));
                    text_view.setNeedsDisplay(true);
                    invalidate_layout(&text_view);
                }
                (size, family)
            });
        }

        let theme = crate::widgets::use_theme(ctx);
        let mut color = color;
        if rich {
            text_view.setDrawsBackground(false);
        } else if let Some(color) = color.take() {
            let view = text_view.clone();
            view.setDrawsBackground(false);
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(color.read());
                view.setTextColor(Some(&c));
                view.setInsertionPointColor(Some(&c));
            });
        } else if let Some(theme) = theme.clone() {
            let view = text_view.clone();
            view.setDrawsBackground(false);
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(theme.read().colors.text_primary);
                view.setTextColor(Some(&c));
                view.setInsertionPointColor(Some(&c));
            });
        }

        if let Some(placeholder_color) = placeholder_color {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                *view.ivars().placeholder_color.borrow_mut() =
                    Some(super::label::native_color(placeholder_color.read()));
                view.setNeedsDisplay(true);
            });
        } else if let Some(theme) = theme.clone() {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                *view.ivars().placeholder_color.borrow_mut() = Some(super::label::native_color(
                    theme.read().colors.text_secondary,
                ));
                view.setNeedsDisplay(true);
            });
        }

        if let Some(placeholder) = placeholder {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let value = placeholder.read();
                *view.ivars().placeholder.borrow_mut() =
                    (!value.is_empty()).then(|| NSString::from_str(&value));
                view.setNeedsDisplay(true);
            });
        }

        let view = text_view.clone();
        let mut projected = None;
        ctx.create_effect(move |_, _| {
            view.shared().editor.with_state(|_| ());
            if view.sync() && view.ivars().placeholder.borrow().is_some() {
                view.setNeedsDisplay(true);
            }
            let Some(formatting) = &formatting else {
                return;
            };
            let (content, typing) = formatting.read();
            let size = font_size
                .as_ref()
                .map_or_else(NSFont::systemFontSize, |size| size.read());
            let family = font_family
                .as_ref()
                .map_or(FontFamily::System, Signal::read);
            let color = color.as_ref().map_or_else(
                || {
                    theme
                        .as_ref()
                        .map_or(Color::Label, |theme| theme.read().colors.text_primary)
                },
                |color| color.read(),
            );
            let shared = view.shared();
            if view.hasMarkedText()
                || shared.editor.with_state_untracked(|state| {
                    state.composition.is_some() || state.text != content.text()
                })
            {
                return;
            }
            let current = (content, size, family, color);
            let update_runs =
                shared.formatting_dirty.replace(false) || projected.as_ref() != Some(&current);
            if projected
                .as_ref()
                .is_none_or(|(_, old_size, old_family, _)| {
                    *old_size != size || *old_family != family
                })
            {
                *view.ivars().placeholder_font.borrow_mut() =
                    Some(super::label::rich_font(size, FontWeight::Regular, family));
                view.setNeedsDisplay(true);
            }
            view.show_formatting(&current.0, typing, size, family, color, update_runs);
            view.setInsertionPointColor(Some(&super::label::native_color(color)));
            projected = Some(current);
        });

        if !setup.is_empty() {
            let view: Retained<NSTextView> = text_view.clone().into_super();
            for callback in setup {
                callback(ctx, &view);
            }
            invalidate_layout(&text_view);
        }
    }
}

impl WithModifier for TextInput {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl crate::widgets::TextInput for TextInput {
    fn new(editor: TextEditor) -> Self {
        Self {
            setup: Vec::new(),
            editor,
            font_size: None,
            font_family: None,
            color: None,
            placeholder_color: None,
            focus: None,
            single_line: false,
            submit: None,
            placeholder: None,
            enabled: None,
            read_only: None,
            formatting: None,
            modifier: Modifier::default(),
        }
    }

    fn single_line(mut self, single_line: bool) -> Self {
        self.single_line = single_line;
        self
    }

    fn return_key(mut self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.submit = Some((key, Box::new(on_submit)));
        self
    }

    fn placeholder(mut self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.placeholder = Some(Box::new(placeholder));
        self
    }

    fn enabled(mut self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.enabled = Some(Box::new(enabled));
        self
    }

    fn read_only(mut self, read_only: impl Signal<Value = bool> + 'static) -> Self {
        self.read_only = Some(Box::new(read_only));
        self
    }

    fn focus(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    fn font_size(mut self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.font_size.replace(Box::new(size));
        self
    }

    fn font_family(mut self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        self.font_family.replace(Box::new(family));
        self
    }

    fn color(mut self, color: impl Signal<Value = crate::widgets::Color> + 'static) -> Self {
        self.color = Some(Box::new(color));
        self
    }

    fn placeholder_color(
        mut self,
        color: impl Signal<Value = crate::widgets::Color> + 'static,
    ) -> Self {
        self.placeholder_color = Some(Box::new(color));
        self
    }
}
