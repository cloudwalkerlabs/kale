use std::rc::Rc;

use reactive::prelude::*;

use crate::Summary;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Unread,
    Flagged,
    Attachments,
}

#[derive(Clone)]
pub struct Search {
    pub editor: TextEditor,
    pub filter: StoredSignal<Filter>,
    pub results: ReadStoredSignal<Rc<[Summary]>>,
}

impl Search {
    pub fn new(ctx: &SetupContext, rows: StoredSignal<Rc<[Summary]>>, scroll: ListState) -> Self {
        let editor = TextEditor::new(ctx, "");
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

    pub fn clear(&self) {
        self.editor.set_text("");
        self.filter.update_if_changes(Filter::All);
    }
}

fn matching(rows: Rc<[Summary]>, query: &str, filter: Filter) -> Rc<[Summary]> {
    if filter == Filter::All && query.is_empty() {
        return rows;
    }
    rows.iter()
        .filter(|row| {
            let included = match filter {
                Filter::All => true,
                Filter::Unread => row.unread,
                Filter::Flagged => row.flagged,
                Filter::Attachments => row.has_attachment,
            };
            included
                && (query.is_empty()
                    || [&row.sender, &row.subject, &row.preview]
                        .iter()
                        .any(|text| text.to_lowercase().contains(query)))
        })
        .cloned()
        .collect()
}

pub fn controls(search: Search) -> Flex {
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
                    super::column(0)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 0)))
                        .surface_style(move || SurfaceStyle {
                            background: Some(Color::SecondaryBackground),
                            border: style().then_some((1.5, Color::Accent)),
                            corner_radius: 10.0,
                            ..Default::default()
                        })
                        .with_child(move |_| {
                            Label::new(label)
                                .font_size(12.0)
                                .font_weight(FontWeight::Semibold.into_signal())
                                .alignment(TextAlignment::Center.into_signal())
                                .color(move || if color() { Color::Accent } else { Color::Label })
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
    super::column(8)
        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(0, 12)))
        .with_child(move |_| {
            super::panes::icon_row(6)
                .with_child({
                    let editor = search.editor.clone();
                    move |layout| {
                        TextInput::new(editor)
                            .single_line(true)
                            .placeholder("Search loaded messages")
                            .modifier(super::fill(&layout).accessibility(
                                Accessibility::new().label("Search loaded messages"),
                            ))
                    }
                })
                .with_child(move |_| {
                    let clear = search.clone();
                    Button::new("Clear", move || clear.clear())
                        .enabled(move || search.active() || !search.editor.text().is_empty())
                })
        })
        .with_child(move |_| filters)
}
