use std::{cell::RefCell, ops::Range, rc::Rc};

use kale::{prelude::*, widgets::EditOrigin};

use crate::{App, column, fill, title};

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub(crate) mod appkit;

const HISTORY_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EditorGeometry {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl EditorGeometry {
    pub(crate) fn layout_band(self) -> &'static str {
        if self.width < 520 {
            "Compact"
        } else if self.height > 200 {
            "Expanded"
        } else {
            "Standard"
        }
    }
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
fn observe_editor_geometry(
    input: TextInput,
    geometry: StoredSignal<Option<EditorGeometry>>,
) -> TextInput {
    appkit::observe_editor_geometry(input, geometry)
}

#[cfg(not(all(target_os = "macos", not(feature = "gtk"))))]
fn observe_editor_geometry(
    input: TextInput,
    _geometry: StoredSignal<Option<EditorGeometry>>,
) -> TextInput {
    input
}

#[derive(Clone, Copy)]
enum Format {
    Bold,
    Italic,
    Underline,
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::Bold => "Bold",
            Self::Italic => "Italic",
            Self::Underline => "Underline",
        }
    }

    fn enabled(self, style: RichTextStyle) -> bool {
        match self {
            Self::Bold => style.weight == Some(FontWeight::Bold),
            Self::Italic => style.italic,
            Self::Underline => style.underline,
        }
    }

    fn set(self, mut style: RichTextStyle, enabled: bool) -> RichTextStyle {
        match self {
            Self::Bold => style.weight = enabled.then_some(FontWeight::Bold),
            Self::Italic => style.italic = enabled,
            Self::Underline => style.underline = enabled,
        }
        style
    }
}

/// Visit the styled runs and plain gaps that intersect a UTF-8 range.
fn fragments(content: &RichText, range: Range<usize>, mut visit: impl FnMut(&str, RichTextStyle)) {
    let mut at = range.start;
    let text = content.text();
    for run in content.runs() {
        let start = run.range.start.max(range.start);
        let end = run.range.end.min(range.end);
        if start >= end {
            continue;
        }
        if at < start {
            visit(&text[at..start], RichTextStyle::default());
        }
        visit(&text[start..end], run.style);
        at = end;
    }
    if at < range.end {
        visit(&text[at..range.end], RichTextStyle::default());
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Draft {
    content: RichText,
    selection: Selection,
    typing: Option<RichTextStyle>,
}

impl Draft {
    fn sample() -> Self {
        let mut body = RichText::builder();
        body.push("Hi Morgan,\n\n");
        let start = "Hi Morgan,\n\n".len();
        let headline = "The Café Atlas proof is ready";
        body.push_styled(headline, Format::Bold.set(RichTextStyle::default(), true));
        body.push(". Please check the ");
        body.push_styled(
            "photo credits",
            Format::Underline.set(RichTextStyle::default(), true),
        );
        body.push(" before Friday.\n\n");
        body.push_styled(
            "Thanks,\nSam",
            Format::Italic.set(RichTextStyle::default(), true),
        );
        Self {
            content: body.build(),
            selection: Selection::new(start, start + headline.len()),
            typing: None,
        }
    }

    fn select(&mut self, selection: Selection) {
        if self.selection != selection {
            self.selection = selection;
            self.typing = None;
        }
    }

    fn inherited(&self, at: usize) -> RichTextStyle {
        self.content
            .runs()
            .iter()
            .find(|run| run.range.contains(&at))
            .map(|run| run.style)
            .unwrap_or_default()
    }

    fn caret_style(&self, at: usize) -> RichTextStyle {
        self.typing
            .unwrap_or_else(|| self.inherited(at.saturating_sub(1)))
    }

    fn format_state(&self, format: Format) -> &'static str {
        if self.selection.is_caret() {
            return if format.enabled(self.caret_style(self.selection.focus)) {
                "On"
            } else {
                "Off"
            };
        }
        let (mut on, mut off) = (false, false);
        fragments(&self.content, self.selection.range(), |_, style| {
            on |= format.enabled(style);
            off |= !format.enabled(style);
        });
        match (on, off) {
            (true, true) => "Mixed",
            (true, false) => "On",
            _ => "Off",
        }
    }

    fn toggle(&mut self, format: Format) {
        let enabled = self.format_state(format) != "On";
        let range = self.selection.range();
        if range.is_empty() {
            self.typing = Some(format.set(self.caret_style(range.start), enabled));
            return;
        }
        let mut next = RichText::builder();
        fragments(&self.content, 0..range.start, |part, style| {
            next.push_styled(part, style);
        });
        fragments(&self.content, range.clone(), |part, style| {
            next.push_styled(part, format.set(style, enabled));
        });
        fragments(
            &self.content,
            range.end..self.content.text().len(),
            |part, style| {
                next.push_styled(part, style);
            },
        );
        self.content = next.build();
    }

    fn apply(&mut self, edit: Edit) {
        let inherited = if edit.range.is_empty() {
            self.caret_style(edit.range.start)
        } else {
            self.typing
                .unwrap_or_else(|| self.inherited(edit.range.start))
        };
        let mut next = RichText::builder();
        fragments(&self.content, 0..edit.range.start, |part, style| {
            next.push_styled(part, style);
        });
        next.push_styled(&edit.text, inherited);
        fragments(
            &self.content,
            edit.range.end..self.content.text().len(),
            |part, style| {
                next.push_styled(part, style);
            },
        );
        self.content = next.build();
        self.selection = Selection::caret(edit.range.start + edit.text.len());
    }
}

#[derive(Clone)]
pub(crate) struct Compose {
    editor: TextEditor,
    draft: StoredSignal<Draft>,
    undo: StoredSignal<Vec<Draft>>,
    redo: StoredSignal<Vec<Draft>>,
    // TextEditor calls its filter for committed replacements, including the
    // net edit of a composition. Replay those ranges against the rich draft.
    committed: Rc<RefCell<Vec<(Selection, Edit, EditOrigin)>>>,
}

impl Compose {
    pub(crate) fn new(ctx: &SetupContext) -> Self {
        let draft = Draft::sample();
        let committed = Rc::new(RefCell::new(Vec::new()));
        let editor = TextEditor::new(ctx, draft.content.text()).with_edit_filter_origin({
            let committed = committed.clone();
            move |before, edit, origin| {
                let replaced = &before.text[edit.range.clone()];
                let changed = match origin {
                    EditOrigin::Composition => {
                        Edit::between(replaced, &edit.text).map(|mut change| {
                            change.range.start += edit.range.start;
                            change.range.end += edit.range.start;
                            change
                        })
                    }
                    EditOrigin::User => (replaced != edit.text).then(|| edit.clone()),
                };
                if let Some(change) = changed {
                    committed
                        .borrow_mut()
                        .push((before.selection, change, origin));
                }
                EditDecision::Accept
            }
        });
        editor.set_selection(draft.selection);
        let compose = Self {
            editor,
            draft: ctx.create_signal(draft),
            undo: ctx.create_signal(Vec::new()),
            redo: ctx.create_signal(Vec::new()),
            committed,
        };
        ctx.create_effect({
            let compose = compose.clone();
            move |_, _| {
                let state = compose.editor.read();
                compose.sync(&state);
            }
        });
        compose
    }

    fn sync(&self, state: &EditorState) {
        let mut draft = self.draft.read();
        let edits = self.committed.take();
        for (before, edit, origin) in edits {
            draft.select(before);
            self.record(&draft);
            if origin == EditOrigin::Composition && edit.range.start != before.focus {
                draft.typing = None;
            }
            draft.apply(edit);
        }
        if state.composition.is_none() {
            debug_assert_eq!(draft.content.text(), state.text);
            draft.select(state.selection);
        }
        self.draft.update_if_changes(draft);
    }

    fn record(&self, draft: &Draft) {
        self.undo.update_with(|undo| {
            if undo.len() == HISTORY_LIMIT {
                undo.remove(0);
            }
            undo.push(draft.clone());
            true
        });
        self.redo.update_if_changes(Vec::new());
    }

    fn toggle(&self, format: Format) {
        if self.editor.composition().is_some() {
            return;
        }
        self.sync(&self.editor.read());
        let mut draft = self.draft.read();
        self.record(&draft);
        draft.toggle(format);
        self.draft.update_if_changes(draft);
    }

    fn restore(&self, from: &StoredSignal<Vec<Draft>>, to: &StoredSignal<Vec<Draft>>) -> bool {
        if self.editor.composition().is_some() {
            return false;
        }
        self.sync(&self.editor.read());
        let mut history = from.read();
        let Some(draft) = history.pop() else {
            return false;
        };
        from.update(history);
        to.update_with(|history| {
            history.push(self.draft.read());
            true
        });
        if let Some(edit) = Edit::between(&self.editor.text(), draft.content.text()) {
            self.editor.edit(edit);
        }
        self.editor.set_selection(draft.selection);
        self.draft.update(draft);
        true
    }

    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    pub(crate) fn apply_app_edit(&self, edit: Edit) {
        if self.editor.composition().is_some() {
            return;
        }
        self.sync(&self.editor.read());
        let mut draft = self.draft.read();
        self.record(&draft);
        draft.apply(edit.clone());
        self.editor.edit(edit);
        self.editor.set_selection(draft.selection);
        self.draft.update(draft);
    }
}

pub(crate) fn build_editor_input(
    compose: &Compose,
    geometry: StoredSignal<Option<EditorGeometry>>,
) -> TextInput {
    let input = TextInput::new(compose.editor.clone()).font_size(17.);
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    let input = {
        let formatting = compose.draft.clone();
        input.experimental_formatting(formatting.map_value(|draft| {
            let typing = draft.caret_style(draft.selection.focus);
            (draft.content, typing)
        }))
    };
    observe_editor_geometry(input, geometry).modifier(
        Modifier::new()
            .min_height(200_usize)
            .accessibility(Accessibility::new().label("Message body")),
    )
}

pub(crate) fn view(ctx: &mut SetupContext, app: App) {
    let compose = app.compose.clone();
    let geometry = ctx.create_signal(None);
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    register_formatting_shortcuts(ctx, &compose);
    let insets = ctx.use_context(&CONTENT_INSETS);
    let body = ScrollView::new(ScrollDirection::Vertical, move |_| {
        let editor_compose = compose.clone();
        let accessory_compose = compose.clone();
        let editor_geometry = geometry.clone();
        let accessory_geometry = geometry.clone();
        #[cfg(not(all(target_os = "macos", not(feature = "gtk"))))]
        let preview = compose.draft.clone();
        let body = column(12)
            .modifier(Modifier::new().paddings(move || EdgeInsets {
                bottom: 20 + insets.as_ref().map(|s| s.read().ime.bottom).unwrap_or(0),
                ..EdgeInsets::all(16)
            }))
            .with_child(move |_| {
                Button::new("Back", move || {
                    app.routes.pop();
                })
                .modifier(Modifier::new().height(44_usize).width(90_usize))
            })
            .with_child(|_| title("Sample draft", 26.))
            .with_child(|_| Label::new("Subject: Café Atlas proof"))
            .with_child(move |_| toolbar(compose))
            .with_child(move |_| build_editor_input(&editor_compose, editor_geometry))
            .with_child(move |_| compose_accessory(accessory_compose, accessory_geometry));
        #[cfg(not(all(target_os = "macos", not(feature = "gtk"))))]
        let body = body
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(|_| title("Formatted preview", 17.))
            .with_child(move |_| {
                Label::rich(preview.map_value(|draft| draft.content))
                    .font_size(17.)
                    .max_lines(None.into_signal())
                    .selectable(true)
            });
        body
    });
    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Row,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |layout| {
            body.modifier(fill(&layout).min_width(0_usize).max_width(672_usize))
        }),
    );
}

pub(crate) fn compose_accessory(
    compose: Compose,
    geometry: StoredSignal<Option<EditorGeometry>>,
) -> Flex {
    let draft = compose.draft.clone();
    let editor = compose.editor.clone();
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            wrap: FlexWrap::Wrap,
            gap: FlexUnit::Absolute(8),
            ..Default::default()
        }
        .into_signal(),
    )
    .surface_style(crate::design::paint(crate::design::WASH, 8.).into_signal())
    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 8)))
    .with_child(move |_| {
        Label::new(move || {
            let text = draft.read().content.text().to_owned();
            let words = text.split_whitespace().count();
            let chars = text.chars().count();
            if editor.composition().is_some() {
                format!("{words} words · {chars} chars · Composing…")
            } else {
                format!("{words} words · {chars} chars")
            }
        })
        .font_size(12.)
        .color(Color::SecondaryLabel.into_signal())
    })
    .with_child(move |_| {
        Label::new(move || match geometry.read() {
            Some(size) => format!(
                "Editor: {} × {} pt · {}",
                size.width,
                size.height,
                size.layout_band()
            ),
            None => "Editor: default layout".to_owned(),
        })
        .font_size(12.)
        .color(Color::SecondaryLabel.into_signal())
    })
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
fn register_formatting_shortcuts(ctx: &SetupContext, compose: &Compose) {
    for (key, format) in [
        ('b', Format::Bold),
        ('i', Format::Italic),
        ('u', Format::Underline),
    ] {
        let compose = compose.clone();
        register_shortcut(ctx, KeyShortcut::primary(Key::Char(key)), move || {
            compose.toggle(format);
            true
        });
    }
    for (modifiers, from, to) in [
        (
            KeyModifiers::PRIMARY,
            compose.undo.clone(),
            compose.redo.clone(),
        ),
        (
            KeyModifiers::PRIMARY.with_shift(),
            compose.redo.clone(),
            compose.undo.clone(),
        ),
    ] {
        let compose = compose.clone();
        register_shortcut(
            ctx,
            KeyShortcut::new(Key::Char('z'), modifiers),
            move || {
                compose.restore(&from, &to);
                true
            },
        );
    }
}

fn toolbar(compose: Compose) -> Flex {
    let mut bar = Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            wrap: FlexWrap::Wrap,
            gap: FlexUnit::Absolute(6),
            ..Default::default()
        }
        .into_signal(),
    );
    for format in [Format::Bold, Format::Italic, Format::Underline] {
        let command = compose.clone();
        bar = bar.with_child(move |_| {
            let draft = command.draft.clone();
            let editor = command.editor.clone();
            Button::new(
                move || format!("{}: {}", format.label(), draft.read().format_state(format)),
                move || command.toggle(format),
            )
            .enabled(move || editor.composition().is_none())
            .modifier(Modifier::new().min_width(match format {
                Format::Bold | Format::Italic => 100_usize,
                Format::Underline => 142_usize,
            }))
        });
    }
    for (name, from, to) in [
        ("Undo", compose.undo.clone(), compose.redo.clone()),
        ("Redo", compose.redo.clone(), compose.undo.clone()),
    ] {
        let command = compose.clone();
        bar = bar.with_child(move |_| {
            let available = from.clone();
            let editor = command.editor.clone();
            Button::new(name, move || {
                command.restore(&from, &to);
            })
            .enabled(move || editor.composition().is_none() && !available.read().is_empty())
        });
    }
    bar
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::core::ReactiveScope;
    use std::task::{Context, Waker};

    #[test]
    fn mixing_and_clearing_underline_keeps_bold_and_utf8_boundaries() {
        let mut draft = Draft::sample();
        let start = draft.selection.range().start;
        let end = draft.content.text().find("photo credits").unwrap() + "photo".len();
        draft.select(Selection::new(end, start));
        assert_eq!(draft.format_state(Format::Underline), "Mixed");
        draft.toggle(Format::Underline);
        assert_eq!(draft.format_state(Format::Underline), "On");
        draft.toggle(Format::Underline);
        assert_eq!(draft.format_state(Format::Underline), "Off");
        assert!(draft.inherited(start).weight.is_some());
        assert!(draft.inherited(end).underline);
        assert_eq!(draft.selection, Selection::new(end, start));
    }

    #[test]
    fn insertion_uses_the_left_run_or_explicit_typing_format() {
        let mut draft = Draft::sample();
        let headline = draft.selection.range();
        draft.select(Selection::caret(headline.end));
        draft.apply(Edit::insert(headline.end, "🗺"));
        assert!(draft.inherited(headline.end).weight.is_some());
        draft.toggle(Format::Bold);
        let after_emoji = draft.selection.focus;
        draft.apply(Edit::insert(after_emoji, "!"));
        assert!(draft.inherited(after_emoji).weight.is_none());
        draft.select(Selection::caret(headline.start));
        assert!(draft.typing.is_none());
        draft.apply(Edit::new(headline.start..after_emoji, "Résumé"));
        assert!(draft.inherited(headline.start).weight.is_some());
    }

    #[test]
    fn toolbar_history_restores_format_text_and_directional_selection() {
        let scope = ReactiveScope::new();
        let compose = Compose::new(&SetupContext::new_root(&scope));
        let selection = compose.editor.selection().range();
        compose
            .editor
            .set_selection(Selection::new(selection.end, selection.start));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        let original = compose.draft.read();
        compose.toggle(Format::Italic);
        let styled = compose.draft.read();
        compose
            .editor
            .propose_edit(Edit::new(selection, "Résumé 🗺"), EditOrigin::User);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        let edited = compose.draft.read();
        assert!(edited.content.text().contains("Résumé 🗺"));
        assert_eq!(edited.format_state(Format::Italic), "On");
        assert!(compose.restore(&compose.undo, &compose.redo));
        assert_eq!(compose.draft.read(), styled);
        assert!(compose.restore(&compose.undo, &compose.redo));
        assert_eq!(compose.draft.read(), original);
        assert_eq!(compose.editor.selection(), original.selection);
        assert!(compose.restore(&compose.redo, &compose.undo));
        assert!(compose.restore(&compose.redo, &compose.undo));
        assert_eq!(compose.draft.read(), edited);
    }

    #[test]
    fn composing_over_an_existing_word_preserves_runs_and_caret_format() {
        let scope = ReactiveScope::new();
        let compose = Compose::new(&SetupContext::new_root(&scope));
        let start = compose.editor.text().find("photo").unwrap();
        let middle = start + "ph".len();
        let end = start + "photo".len();
        compose.editor.set_selection(start..middle);
        compose.toggle(Format::Italic);
        compose.editor.set_selection(Selection::caret(end));
        compose.toggle(Format::Bold);
        let original = compose.draft.read();

        compose
            .editor
            .propose_edit(Edit::new(start..end, "photos"), EditOrigin::Composition);
        compose.editor.end_composition();
        scope.tick(&mut Context::from_waker(Waker::noop()));

        let draft = compose.draft.read();
        assert_eq!(draft.content.text().get(start..end + 1), Some("photos"));
        assert_eq!(draft.inherited(start), original.inherited(start));
        assert_eq!(draft.inherited(middle), original.inherited(middle));
        assert!(!draft.inherited(end).italic);
        assert_eq!(draft.inherited(end).weight, Some(FontWeight::Bold));
        assert!(draft.inherited(end).underline);
        assert!(compose.restore(&compose.undo, &compose.redo));
        assert_eq!(compose.draft.read(), original);
    }

    #[test]
    fn a_plain_replacement_formats_its_whole_range_even_with_matching_affixes() {
        let scope = ReactiveScope::new();
        let compose = Compose::new(&SetupContext::new_root(&scope));
        let start = compose.editor.text().find("photo").unwrap();
        let middle = start + "ph".len();
        let end = start + "photo".len();
        compose.editor.set_selection(start..middle);
        compose.toggle(Format::Italic);
        compose.editor.set_selection(start..end);
        compose
            .editor
            .propose_edit(Edit::new(start..end, "photos"), EditOrigin::User);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert!(compose.draft.read().inherited(middle).italic);
    }

    #[test]
    fn marked_text_stays_out_of_preview_and_commit_is_one_undo_step() {
        let scope = ReactiveScope::new();
        let compose = Compose::new(&SetupContext::new_root(&scope));
        let original = compose.draft.read();
        let range = original.selection.range();
        compose
            .editor
            .propose_edit(Edit::new(range.clone(), "地"), EditOrigin::Composition);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        compose.toggle(Format::Italic);
        assert_eq!(compose.draft.read(), original);
        assert!(compose.undo.read().is_empty());
        let marked = compose.editor.composition().unwrap();
        compose
            .editor
            .propose_edit(Edit::new(marked, "地図"), EditOrigin::Composition);
        compose.editor.end_composition();
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert!(compose.draft.read().content.text().contains("地図"));
        assert_eq!(compose.undo.read().len(), 1);
        assert!(compose.restore(&compose.undo, &compose.redo));
        assert_eq!(compose.draft.read().content, original.content);
    }
}
