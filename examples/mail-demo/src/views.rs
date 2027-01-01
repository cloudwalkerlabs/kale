use kale::prelude::*;
use kale::widgets::FlexScope;

use crate::host;
use crate::state::{Folder, MailState, Message};

pub fn column(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

pub fn row(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

pub fn fill(layout: &FlexScope) -> Modifier {
    Modifier::new()
        .with(layout.flex_grow(), 1.0_f32)
        .with(layout.flex_shrink(), 1.0_f32)
        .with(layout.flex_basis(), FlexUnit::Absolute(0).into_signal())
        .min_width(0_usize)
        .min_height(0_usize)
}

const READER_DETAIL_WIDTH: f32 = 440.0;

fn wide_enough(ctx: &SetupContext, minimum: f32) -> impl Fn() -> bool + 'static {
    let bounds = ctx.use_context(&CONTENT_BOUNDS);
    move || {
        bounds.as_ref().is_none_or(|b| {
            let width = b.read().width;
            width == 0.0 || width >= minimum
        })
    }
}

fn when_wide(minimum: f32, build: impl Fn() -> BoxedComponent + 'static) -> impl Component {
    move |ctx: &mut SetupContext| {
        ctx.child(Show::new(wide_enough(ctx, minimum), build, || Box::new(())));
    }
}

struct MessageComparator;

impl ListComparator<Message> for MessageComparator {
    fn is_same_item(&self, a: &Message, b: &Message) -> bool {
        a.id == b.id
    }

    fn are_content_the_same(&self, a: &Message, b: &Message) -> bool {
        a == b
    }
}

/// Shared folder switcher built with `kale::prelude::*`.
pub fn folder_switcher(state: MailState) -> impl Component {
    let mut bar = row(8);
    for folder in Folder::ALL {
        let state = state.clone();
        bar = bar.with_child(move |layout| {
            let state_for_label = state.clone();
            let state_for_selected = state.clone();
            let state_for_press = state.clone();
            let label = move || {
                let count = state_for_label.folder_count(folder);
                format!("{} ({count})", folder.label())
            };
            let is_selected = move || state_for_selected.folder.read() == folder;
            let is_selected_content = is_selected.clone();
            Pressable::new(
                move |ctx| {
                    let theme = use_theme(ctx);
                    let bg = {
                        let theme = theme.clone();
                        let is_selected = is_selected_content.clone();
                        move || {
                            let colors = theme
                                .as_ref()
                                .map(|t| t.read().colors)
                                .unwrap_or_else(|| Theme::default().colors);
                            SurfaceStyle {
                                background: Some(if is_selected() {
                                    colors.selection
                                } else {
                                    colors.background
                                }),
                                corner_radius: 8.0,
                                border: Some((1.0, colors.outline)),
                                opacity: 1.0,
                            }
                        }
                    };
                    let fg = {
                        let theme = theme.clone();
                        let is_selected = is_selected_content.clone();
                        move || {
                            let colors = theme
                                .as_ref()
                                .map(|t| t.read().colors)
                                .unwrap_or_else(|| Theme::default().colors);
                            if is_selected() {
                                colors.on_selection
                            } else {
                                colors.text_primary
                            }
                        }
                    };
                    column(0)
                        .surface_style(bg)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 7)))
                        .with_child(move |_| {
                            Label::new(label)
                                .font_size(13.0)
                                .font_weight(FontWeight::Semibold.into_signal())
                                .alignment(TextAlignment::Center.into_signal())
                                .color(fg)
                        })
                },
                move || state_for_press.switch_folder(folder),
            )
            .selected(is_selected)
            .modifier(
                Modifier::new()
                    .with(layout.flex_grow(), 1.0_f32)
                    .with(layout.flex_shrink(), 1.0_f32)
                    .min_width(0_usize),
            )
        });
    }
    bar
}

/// Shared list pane (folder header + reactive `List` of messages).
///
/// Used verbatim by the portable host, the AppKit split-view host, and the
/// Android native navigation host.
pub fn list_pane(
    state: MailState,
    open_on_tap: bool,
    custom_folder_bar: Option<Box<dyn Fn(&MailState) -> BoxedComponent>>,
) -> Flex {
    let state_for_header = state.clone();
    let state_for_list = state.clone();
    let state_for_status = state.clone();
    let folder_bar_component: BoxedComponent = match custom_folder_bar {
        Some(factory) => factory(&state_for_header),
        None => Box::new(folder_switcher(state_for_header.clone())),
    };

    column(0)
        .surface_style(
            SurfaceStyle {
                background: Some(Color::SecondaryBackground),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| {
            column(10)
                .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                .with_child(move |_| {
                    row(8)
                        .with_child({
                            let state = state_for_header.clone();
                            move |layout| {
                                Label::new(move || {
                                    let folder = state.folder.read();
                                    let unread = state.unread_count(folder);
                                    if unread > 0 {
                                        format!("{} · {unread} unread", folder.label())
                                    } else {
                                        folder.label().to_string()
                                    }
                                })
                                .font_size(17.0)
                                .font_weight(FontWeight::Bold.into_signal())
                                .modifier(
                                    Modifier::new()
                                        .with(layout.flex_grow(), 1.0_f32)
                                        .with(layout.flex_shrink(), 1.0_f32)
                                        .min_width(0_usize),
                                )
                            }
                        })
                        .with_child(|_| {
                            |ctx: &mut SetupContext| {
                                if let Some(label) = ctx.use_context(&host::HOST_LABEL) {
                                    ctx.child(
                                        Label::new(label.read())
                                            .font_size(11.0)
                                            .font_weight(FontWeight::Semibold.into_signal())
                                            .color(Color::SecondaryLabel.into_signal()),
                                    );
                                }
                            }
                        })
                })
                .with_child(move |_| {
                    move |ctx: &mut SetupContext| {
                        ctx.boxed_child(folder_bar_component);
                    }
                })
                .with_child(move |_| {
                    Label::new(move || state_for_status.status.read())
                        .font_size(12.0)
                        .color(Color::SecondaryLabel.into_signal())
                })
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(move |layout| message_list(state_for_list, open_on_tap).modifier(fill(&layout)))
}

/// Shared message list built purely with `kale::prelude::*`.
pub fn message_list(state: MailState, open_on_tap: bool) -> List {
    let state_for_items = state.clone();
    let state_for_row = state.clone();
    List::new_with_comparator(
        move || state_for_items.visible_messages(),
        move |item: ReadStoredSignal<Message>| {
            let state = state_for_row.clone();
            Box::new(move |ctx: &mut SetupContext| {
                let theme = use_theme(ctx);
                let is_selected = {
                    let state = state.clone();
                    let item = item.clone();
                    move || state.selected_id.read() == Some(item.read().id)
                };
                let on_press = {
                    let state = state.clone();
                    let item = item.clone();
                    move || {
                        let id = item.read().id;
                        if open_on_tap {
                            state.open(id);
                        } else {
                            state.select(id);
                        }
                    }
                };

                ctx.child(
                    column(0)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 4)))
                        .with_child(move |_| {
                            let is_selected_bg = is_selected.clone();
                            let is_selected_fg = is_selected.clone();
                            let is_selected_sub = is_selected.clone();
                            let item_sender = item.clone();
                            let item_time = item.clone();
                            let item_subject = item.clone();
                            let item_preview = item.clone();

                            Pressable::new(
                                move |_| {
                                    let bg = {
                                        let theme = theme.clone();
                                        let is_selected = is_selected_bg.clone();
                                        move || {
                                            let colors = theme
                                                .as_ref()
                                                .map(|t| t.read().colors)
                                                .unwrap_or_else(|| Theme::default().colors);
                                            SurfaceStyle {
                                                background: Some(if is_selected() {
                                                    colors.selection
                                                } else {
                                                    colors.background
                                                }),
                                                corner_radius: 10.0,
                                                border: Some((1.0, colors.outline)),
                                                opacity: 1.0,
                                            }
                                        }
                                    };
                                    let primary_fg = {
                                        let theme = theme.clone();
                                        let is_selected = is_selected_fg.clone();
                                        move || {
                                            let colors = theme
                                                .as_ref()
                                                .map(|t| t.read().colors)
                                                .unwrap_or_else(|| Theme::default().colors);
                                            if is_selected() {
                                                colors.on_selection
                                            } else {
                                                colors.text_primary
                                            }
                                        }
                                    };
                                    let secondary_fg = {
                                        let theme = theme.clone();
                                        let is_selected = is_selected_sub.clone();
                                        move || {
                                            let colors = theme
                                                .as_ref()
                                                .map(|t| t.read().colors)
                                                .unwrap_or_else(|| Theme::default().colors);
                                            if is_selected() {
                                                colors.on_selection
                                            } else {
                                                colors.text_secondary
                                            }
                                        }
                                    };
                                    let primary_fg2 = primary_fg.clone();
                                    let secondary_fg2 = secondary_fg.clone();

                                    column(4)
                                        .surface_style(bg)
                                        .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                                        .with_child(move |_| {
                                            row(8)
                                                .with_child(move |layout| {
                                                    Label::new(move || {
                                                        let msg = item_sender.read();
                                                        if msg.unread {
                                                            format!("● {}", msg.sender)
                                                        } else {
                                                            msg.sender.to_string()
                                                        }
                                                    })
                                                    .font_size(14.0)
                                                    .font_weight(FontWeight::Semibold.into_signal())
                                                    .color(primary_fg)
                                                    .modifier(
                                                        Modifier::new()
                                                            .with(layout.flex_grow(), 1.0_f32)
                                                            .with(layout.flex_shrink(), 1.0_f32)
                                                            .min_width(0_usize),
                                                    )
                                                })
                                                .with_child(move |_| {
                                                    Label::new(move || {
                                                        item_time.read().timestamp.to_string()
                                                    })
                                                    .font_size(12.0)
                                                    .color(secondary_fg)
                                                })
                                        })
                                        .with_child(move |_| {
                                            Label::new(move || {
                                                item_subject.read().subject.to_string()
                                            })
                                            .font_size(14.0)
                                            .font_weight(FontWeight::Medium.into_signal())
                                            .color(primary_fg2)
                                        })
                                        .with_child(move |_| {
                                            when_wide(320.0, move || {
                                                let item = item_preview.clone();
                                                Box::new(
                                                    Label::new(move || {
                                                        item.read().preview.to_string()
                                                    })
                                                    .font_size(12.0)
                                                    .color(secondary_fg2.clone()),
                                                )
                                            })
                                        })
                                },
                                on_press,
                            )
                            .selected(is_selected)
                        }),
                );
            })
        },
        MessageComparator,
    )
    .state(state.list_state)
}

/// Shared Archive / Restore button.
///
/// Built with `kale::prelude::Button`, then passed through the single
/// control-level adaptation hook `host::customize_archive_button`.
pub fn archive_button(state: MailState) -> Button {
    let title = {
        let state = state.clone();
        move || {
            let verb = state.folder.read().action_verb();
            let count = state.archived_actions.read();
            if count > 0 {
                format!("{verb} ({count})")
            } else {
                verb.to_string()
            }
        }
    };
    let enabled = {
        let state = state.clone();
        move || state.selected_message().is_some()
    };
    let on_click = {
        let state = state.clone();
        move || {
            state.archive_selected();
        }
    };
    let button = Button::new(title, on_click)
        .role(ButtonRole::Primary)
        .enabled(enabled)
        .modifier(Modifier::new().height(34_usize));
    host::customize_archive_button(button, &state)
}

/// Shared message reader pane built purely with `kale::prelude::*`.
///
/// Used verbatim by the portable host, the AppKit split-view host, and the
/// Android native navigation host.
pub fn reader_pane(state: MailState) -> Flex {
    let state_for_toolbar = state.clone();
    let state_for_show = state.clone();
    let state_for_body = state.clone();
    let state_for_empty = state;

    column(0)
        .surface_style(
            SurfaceStyle {
                background: Some(Color::Background),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| {
            let state_for_action = state_for_toolbar.clone();
            let state_for_extra = state_for_toolbar.clone();
            let state_for_status = state_for_toolbar.clone();
            let mut toolbar = row(10)
                .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                .with_child(move |_| archive_button(state_for_action));
            if let Some(extra) = host::reader_toolbar_extra(&state_for_extra) {
                toolbar = toolbar.with_child(move |_| {
                    move |ctx: &mut SetupContext| {
                        ctx.boxed_child(extra);
                    }
                });
            }
            toolbar.with_child(move |layout| {
                when_wide(READER_DETAIL_WIDTH, move || {
                    let state = state_for_status.clone();
                    Box::new(
                        Label::new(move || state.status.read())
                            .font_size(12.0)
                            .color(Color::SecondaryLabel.into_signal())
                            .alignment(TextAlignment::Trailing.into_signal())
                            .modifier(
                                Modifier::new()
                                    .with(layout.flex_grow(), 1.0_f32)
                                    .with(layout.flex_shrink(), 1.0_f32)
                                    .min_width(0_usize),
                            ),
                    )
                })
            })
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(move |layout| {
            let state_for_body = state_for_body.clone();
            let state_for_empty = state_for_empty.clone();
            let body_fill = fill(&layout);
            let empty_fill = fill(&layout);
            Show::new(
                move || state_for_show.selected_message().is_some(),
                move || {
                    let state = state_for_body.clone();
                    Box::new(
                        ScrollView::new(ScrollDirection::Vertical, move |_| {
                            let s_subject = state.clone();
                            let s_sender = state.clone();
                            let s_time = state.clone();
                            let s_body = state.clone();
                            column(12)
                                .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
                                .with_child(move |_| {
                                    Label::new(move || {
                                        s_subject
                                            .selected_message()
                                            .map(|m| m.subject.to_string())
                                            .unwrap_or_default()
                                    })
                                    .font_size(22.0)
                                    .font_weight(FontWeight::Bold.into_signal())
                                    .max_lines(None.into_signal())
                                    .selectable(true)
                                })
                                .with_child(move |_| {
                                    row(8)
                                        .with_child(move |layout| {
                                            move |ctx: &mut SetupContext| {
                                                let show_address =
                                                    wide_enough(ctx, READER_DETAIL_WIDTH);
                                                ctx.child(
                                                    Label::new(move || {
                                                        let Some(message) =
                                                            s_sender.selected_message()
                                                        else {
                                                            return String::new();
                                                        };
                                                        if show_address() {
                                                            format!(
                                                                "{} <{}>",
                                                                message.sender, message.email
                                                            )
                                                        } else {
                                                            message.sender.to_string()
                                                        }
                                                    })
                                                    .font_size(13.0)
                                                    .color(Color::SecondaryLabel.into_signal())
                                                    .selectable(true)
                                                    .modifier(
                                                        Modifier::new()
                                                            .with(layout.flex_grow(), 1.0_f32)
                                                            .with(layout.flex_shrink(), 1.0_f32)
                                                            .min_width(0_usize),
                                                    ),
                                                );
                                            }
                                        })
                                        .with_child(move |_| {
                                            Label::new(move || {
                                                s_time
                                                    .selected_message()
                                                    .map(|m| m.timestamp.to_string())
                                                    .unwrap_or_default()
                                            })
                                            .font_size(12.0)
                                            .color(Color::SecondaryLabel.into_signal())
                                        })
                                })
                                .with_child(|_| Divider::new(DividerOrientation::Horizontal))
                                .with_child(move |_| {
                                    Label::new(move || {
                                        s_body
                                            .selected_message()
                                            .map(|m| m.body.to_string())
                                            .unwrap_or_default()
                                    })
                                    .font_size(15.0)
                                    .max_lines(None.into_signal())
                                    .selectable(true)
                                })
                        })
                        .modifier(body_fill.clone()),
                    )
                },
                move || {
                    let state = state_for_empty.clone();
                    Box::new(
                        column(12)
                            .modifier(empty_fill.clone().paddings(EdgeInsets::all(24)))
                            .with_child(|_| {
                                Label::new("No message selected")
                                    .font_size(18.0)
                                    .font_weight(FontWeight::Semibold.into_signal())
                            })
                            .with_child(|_| {
                                Label::new(
                                    "Switch folders or restore the sample inbox to continue.",
                                )
                                .font_size(14.0)
                                .color(Color::SecondaryLabel.into_signal())
                                .max_lines(None.into_signal())
                            })
                            .with_child(move |_| {
                                Button::new("Reset sample inbox", move || {
                                    state.reset_sample_data();
                                })
                            }),
                    )
                },
            )
        })
}
