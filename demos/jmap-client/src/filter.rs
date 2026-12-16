use std::rc::Rc;

use reactive::prelude::*;

use crate::{Summary, assets::icons, design::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Unread,
    Flagged,
    Attachments,
}

#[derive(Clone)]
pub struct Search {
    pub editor: TextEditor,
    pub focus: FocusHandle,
    pub open: StoredSignal<bool>,
    pub filter: StoredSignal<Filter>,
    pub results: ReadStoredSignal<Rc<[Summary]>>,
}

impl Search {
    pub fn new(ctx: &SetupContext, rows: StoredSignal<Rc<[Summary]>>, scroll: ListState) -> Self {
        let editor = TextEditor::new(ctx, "");
        let focus = FocusHandle::new(ctx);
        let open = ctx.create_signal(false);
        let filter = ctx.create_signal(Filter::All);
        let results = ctx.create_memo({
            let editor = editor.clone();
            let filter = filter.clone();
            let mut previous = (String::new(), Filter::All);
            move || {
                let criteria = (editor.text().trim().to_lowercase(), filter.read());
                if criteria != previous {
                    scroll.scroll_to(0, ScrollAlign::Start, false);
                    previous = criteria;
                }
                matching(rows.read(), &previous.0, previous.1)
            }
        });
        Self {
            editor,
            focus,
            open,
            filter,
            results,
        }
    }

    pub fn apply(&self, rows: Rc<[Summary]>) -> Rc<[Summary]> {
        matching(
            rows,
            &self.editor.text().trim().to_lowercase(),
            self.filter.read(),
        )
    }

    pub fn active(&self) -> bool {
        self.filter.read() != Filter::All || !self.editor.text().trim().is_empty()
    }

    pub fn is_open(&self) -> bool {
        self.open.read() || self.active() || !self.editor.text().is_empty()
    }

    pub fn open_and_focus(&self) {
        self.open.update_if_changes(true);
        self.focus.request_focus();
    }

    pub fn toggle_compact(&self) {
        if self.is_open() {
            self.dismiss();
        } else {
            self.open_and_focus();
        }
    }

    pub fn submit(&self) {
        self.focus.blur();
    }

    pub fn clear(&self) {
        self.editor.set_text("");
        self.filter.update_if_changes(Filter::All);
    }

    pub fn dismiss(&self) {
        self.clear();
        self.focus.blur();
        self.open.update_if_changes(false);
    }

    /// Handles Escape in the mailbox: clears an active query/filter first,
    /// then blurs and closes the compact search chrome if already empty.
    pub fn handle_escape(&self) -> bool {
        if self.active() || !self.editor.text().is_empty() {
            self.clear();
            true
        } else if self.focus.is_focused().read() || self.open.read() {
            self.focus.blur();
            self.open.update_if_changes(false);
            true
        } else {
            false
        }
    }
}

impl Filter {
    fn includes(self, row: &Summary) -> bool {
        match self {
            Self::All => true,
            Self::Unread => row.unread,
            Self::Flagged => row.flagged,
            Self::Attachments => row.has_attachment,
        }
    }
}

fn matching(rows: Rc<[Summary]>, query: &str, filter: Filter) -> Rc<[Summary]> {
    if filter == Filter::All && query.is_empty() {
        return rows;
    }
    rows.iter()
        .filter(|row| {
            filter.includes(row)
                && (query.is_empty()
                    || [&row.sender, &row.subject, &row.preview]
                        .iter()
                        .any(|text| text.to_lowercase().contains(query)))
        })
        .cloned()
        .collect()
}

pub fn sidebar(mail: crate::Mail) -> Flex {
    let mut shortcuts = super::column(4).with_child(|_| {
        super::title("QUICK FILTERS", 11.)
            .color(FOG.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 6)))
    });
    for (filter, name, asset, tint) in [
        (Filter::Unread, "Unread", icons::ENVELOPE, MINT),
        (Filter::Flagged, "Flagged", icons::FLAG, GOLD),
        (Filter::Attachments, "Attachments", icons::ATTACHMENT, FOG),
    ] {
        let current = mail.search.filter.clone();
        let rows = mail.rows.clone();
        shortcuts = shortcuts.with_child(move |_| {
            let active = current.clone();
            let description = current.clone();
            Pressable::new(
                move |_| {
                    super::panes::icon_row(8)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(11, 9)))
                        .surface_style(move || {
                            paint(if active.read() == filter { PANEL } else { NAVY }, 9.)
                        })
                        .with_child(move |_| glyph(asset, 17, tint))
                        .with_child(move |layout| {
                            Label::new(name)
                                .font_size(14.)
                                .color(WHITE.into_signal())
                                .modifier(super::fill(&layout))
                        })
                        .with_child(move |_| {
                            super::title(
                                move || {
                                    rows.read()
                                        .iter()
                                        .filter(|row| filter.includes(row))
                                        .count()
                                        .to_string()
                                },
                                12.,
                            )
                            .color(FOG.into_signal())
                        })
                },
                move || {
                    current.update_if_changes(if current.read() == filter {
                        Filter::All
                    } else {
                        filter
                    })
                },
            )
            .modifier(Modifier::new().accessibility(move || {
                Accessibility::new().label(if description.read() == filter {
                    format!("{name}, selected")
                } else {
                    name.to_owned()
                })
            }))
        });
    }
    shortcuts
}

pub fn controls(search: Search, compact: bool) -> Flex {
    let mut filters = super::panes::icon_row(4);
    for (filter, label) in [
        (Filter::All, "All"),
        (Filter::Unread, "Unread"),
        (Filter::Flagged, "Flagged"),
        (Filter::Attachments, "Files"),
    ] {
        let selected = search.filter.clone();
        let active = move || selected.read() == filter;
        let select = search.filter.clone();
        filters = filters.with_child(move |layout| {
            let style = active.clone();
            let color = active.clone();
            Pressable::new(
                move |_| {
                    centered(0)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(10, 0)))
                        .surface_style(move || SurfaceStyle {
                            background: Some(if style() { BLUE } else { WASH }),
                            corner_radius: 10.0,
                            ..Default::default()
                        })
                        .with_child(move |_| {
                            Label::new(label)
                                .font_size(12.0)
                                .font_weight(FontWeight::Semibold.into_signal())
                                .alignment(TextAlignment::Center.into_signal())
                                .color(move || if color() { WHITE } else { Color::Label })
                        })
                },
                move || select.update_if_changes(filter),
            )
            .modifier(super::fill(&layout).accessibility(move || {
                let name = if filter == Filter::Attachments {
                    "With attachments"
                } else {
                    label
                };
                Accessibility::new().label(if active() {
                    format!("{name}, selected")
                } else {
                    name.to_owned()
                })
            }))
        });
    }
    let controls = super::column(8)
        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 12)))
        .with_child(move |_| {
            let search_row = super::panes::icon_row(8)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(6, 10)))
                .surface_style(paint(WASH, 11.).into_signal())
                .with_child(|_| glyph(icons::SEARCH, 17, Color::SecondaryLabel))
                .with_child({
                    let editor = search.editor.clone();
                    let focus = search.focus.clone();
                    let submit = search.clone();
                    move |layout| {
                        TextInput::new(editor)
                            .single_line(true)
                            .focus(focus)
                            .return_key(ReturnKey::Search, move || submit.submit())
                            .placeholder("Search loaded messages")
                            .modifier(super::fill(&layout).accessibility(
                                Accessibility::new().label("Search loaded messages"),
                            ))
                    }
                })
                .with_child({
                    let search = search.clone();
                    move |_| {
                        let active = search.clone();
                        let clear_search = search.clone();
                        Show::new(
                            move || active.active() || !active.editor.text().is_empty(),
                            move || {
                                let search = clear_search.clone();
                                Box::new(
                                    Pressable::new(
                                        |_| glyph(icons::CLOSE, 20, Color::Label),
                                        move || search.clear(),
                                    )
                                    .modifier(
                                        Modifier::new().accessibility(
                                            Accessibility::new().label("Clear search and filters"),
                                        ),
                                    ),
                                )
                            },
                            move || {
                                if compact || !KeyShortcut::has_native_dispatch() {
                                    Box::new(())
                                } else {
                                    let hint = KeyShortcut::primary(Key::Char('k')).display_label();
                                    Box::new(
                                        Label::new(hint)
                                            .font_size(11.)
                                            .font_weight(FontWeight::Semibold.into_signal())
                                            .color(Color::SecondaryLabel.into_signal())
                                            .modifier(
                                                Modifier::new()
                                                    .paddings(EdgeInsets::symmetric(2, 6))
                                                    .accessibility(
                                                        Accessibility::new().hidden(true),
                                                    ),
                                            ),
                                    )
                                }
                            },
                        )
                    }
                });
            if compact {
                let dismiss = search.clone();
                super::panes::icon_row(8)
                    .with_child(move |layout| {
                        search_row.modifier(
                            super::fill(&layout).paddings(EdgeInsets::symmetric(6, 10)),
                        )
                    })
                    .with_child(move |_| {
                        Pressable::new(
                            |_| {
                                Label::new("Cancel")
                                    .font_size(14.)
                                    .font_weight(FontWeight::Medium.into_signal())
                                    .color(BLUE.into_signal())
                                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(6, 4)))
                            },
                            move || dismiss.dismiss(),
                        )
                        .modifier(
                            Modifier::new()
                                .accessibility(Accessibility::new().label("Cancel search")),
                        )
                    })
            } else {
                search_row
            }
        });
    if compact {
        controls.with_child(move |_| filters)
    } else {
        controls
    }
}
