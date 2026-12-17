use std::rc::Rc;

use super::*;
use crate::mail::Reading;
use assets::icons;
use design::*;

pub(super) fn icon(
    asset: impl Signal<Value = VectorAsset> + 'static,
    size: usize,
    tint: impl Signal<Value = Option<Color>> + 'static,
) -> Image {
    Image::vector(asset, None::<&str>).tint(tint).modifier(
        Modifier::new()
            .sized(size, size)
            .accessibility(Accessibility::new().hidden(true)),
    )
}

pub(super) fn icon_row(gap: usize) -> Flex {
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

fn app_heading() -> Flex {
    column(10)
        .modifier(Modifier::new().paddings(EdgeInsets::all(22)))
        .surface_style(paint(NAVY, 16.).into_signal())
        .with_child(|_| brand())
        .with_child(|_| {
            Label::new("Connect your account or explore a sample inbox.")
                .color(FOG.into_signal())
                .font_size(14.)
                .max_lines(None.into_signal())
        })
}

fn field_label(asset: VectorAsset, label: &'static str) -> Flex {
    icon_row(7)
        .with_child(move |_| icon(asset, 16, Some(Color::SecondaryLabel).into_signal()))
        .with_child(move |_| Label::new(label))
}

pub fn setup(ctx: &mut SetupContext, app: App) {
    ctx.child(Show::new(
        {
            let screen = app.screen.clone();
            move || screen.read() == Screen::Starting
        },
        || {
            Box::new(
                column(12)
                    .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                    .with_child(|_| app_heading())
                    .with_child(|_| {
                        muted("Use a test account. Message actions change mail on the server.")
                            .max_lines(None.into_signal())
                    })
                    .with_child(|_| Label::new("Opening saved account…")),
            )
        },
        move || {
            let app = app.clone();
            Box::new(move |ctx: &mut SetupContext| setup_form(ctx, app))
        },
    ));
}

fn setup_form(ctx: &mut SetupContext, app: App) {
    let endpoint = TextEditor::new(ctx, app.saved_url.read());
    let token = TextEditor::new(ctx, "");
    let insets = ctx.use_context(&CONTENT_INSETS);
    ctx.on_cleanup({
        let token = token.clone();
        move || token.set_text("")
    });
    let form = ScrollView::new(ScrollDirection::Vertical, move |_| {
        Flex::new(
            FlexProps {
                direction: FlexDirection::Row,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Start,
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(move || {
            let overlap = insets
                .as_ref()
                .map(|value| value.read())
                .unwrap_or_default();
            EdgeInsets {
                bottom: 24 + overlap.ime.bottom.max(overlap.safe_area.bottom),
                ..EdgeInsets::all(18)
            }
        }))
        .with_child(move |layout| {
            let size = Modifier::new()
                .with(layout.flex_grow(), 1.0_f32)
                .with(layout.flex_shrink(), 1.0_f32)
                .min_width(0_usize)
                .max_width(460_usize);
            column(13)
                .modifier(size)
                .with_child(|_| app_heading())
                .with_child(|_| title("Connect an account", 20.0))
                .with_child(|_| field_label(icons::LINK, "JMAP Session URL"))
                .with_child({
                    let endpoint = endpoint.clone();
                    move |_| {
                        TextInput::new(endpoint)
                            .single_line(true)
                            .placeholder("https://mail.example.test/.well-known/jmap")
                            .modifier(
                                Modifier::new()
                                    .accessibility(Accessibility::new().label("JMAP Session URL")),
                            )
                    }
                })
                .with_child(|_| Divider::new(DividerOrientation::Horizontal))
                .with_child(|_| field_label(icons::KEY, "Bearer token"))
                .with_child({
                    let token = token.clone();
                    move |_| {
                        SecureInput::new(token)
                            .placeholder("Enter your bearer token")
                            .modifier(
                                Modifier::new()
                                    .accessibility(Accessibility::new().label("Bearer token")),
                            )
                    }
                })
                .with_child(|_| Divider::new(DividerOrientation::Horizontal))
                .with_child({
                    let app = app.clone();
                    move |_| account_status(app, "Connecting…")
                })
                .with_child({
                    let app = app.clone();
                    move |_| {
                        Show::new(
                            {
                                let retry = app.retry_saved.clone();
                                move || retry.read()
                            },
                            move || {
                                let app = app.clone();
                                Box::new(
                                    Button::new("Retry saved account", {
                                        let app = app.clone();
                                        move || app.restore()
                                    })
                                    .enabled(move || !app.busy.read()),
                                )
                            },
                            || Box::new(()),
                        )
                    }
                })
                .with_child({
                    let app = app.clone();
                    move |_| {
                        let busy = app.busy.clone();
                        command(
                            icons::LINK,
                            "Connect",
                            WHITE,
                            BLUE,
                            move || !busy.read(),
                            move || app.connect(&endpoint.text(), &token.text()),
                        )
                    }
                })
                .with_child(|_| {
                    muted("Use a test account. Message actions change mail on the server.")
                        .font_size(13.)
                        .max_lines(None.into_signal())
                })
                .with_child(|_| Divider::new(DividerOrientation::Horizontal))
                .with_child({
                    let app = app.clone();
                    move |_| compose_button(app)
                })
                .with_child(move |_| {
                    let busy = app.busy.clone();
                    command(
                        icons::INBOX,
                        "Open sample mailbox",
                        WHITE,
                        PANEL,
                        move || !busy.read(),
                        move || app.sample(),
                    )
                })
        })
    });
    ctx.child(
        column(0)
            .surface_style(paint(Color::Background, 0.).into_signal())
            .with_child(move |layout| form.modifier(fill(&layout))),
    );
}

fn compose_button(app: App) -> Pressable {
    let busy = app.busy.clone();
    command(
        icons::DRAFT,
        "Open sample draft",
        WHITE,
        PANEL,
        move || !busy.read(),
        move || app.compose_open.update(true),
    )
}

fn sample_compose(app: App) -> impl Component {
    let sample = app.mail.is_sample.clone();
    Show::new(
        move || sample.read(),
        move || Box::new(compose_button(app.clone())),
        || Box::new(()),
    )
}

fn account_status(app: App, working: &'static str) -> impl Component {
    let status = move || {
        if app.busy.read() {
            working.to_owned()
        } else {
            app.error
                .read()
                .map(|error| error.to_string())
                .unwrap_or_default()
        }
    };
    Show::new(
        {
            let status = status.clone();
            move || !status().is_empty()
        },
        move || Box::new(Label::new(status.clone())),
        || Box::new(()),
    )
}

pub fn folders(app: App, modifier: Modifier) -> Flex {
    column(18)
        .modifier(modifier.paddings(EdgeInsets::symmetric(22, 14)))
        .surface_style(paint(NAVY, 0.).into_signal())
        .with_child(|_| brand())
        .with_child({
            let sample = app.mail.is_sample.clone();
            move |_| {
                icon_row(7)
                    .with_child(|_| {
                        column(0)
                            .modifier(Modifier::new().sized(8_usize, 8_usize))
                            .surface_style(paint(MINT, 4.).into_signal())
                    })
                    .with_child(move |_| {
                        Label::new(if sample.read() {
                            "Sample mailbox"
                        } else {
                            "Connected account"
                        })
                        .font_size(13.)
                        .color(FOG.into_signal())
                    })
            }
        })
        .with_child({
            let mail = app.mail.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("MAILBOXES", mail.clone(), || {})
                        .with_child(move |_| filter::sidebar(mail))
                })
                .modifier(fill(&layout))
            }
        })
        .with_child({
            let app = app.clone();
            move |_| account_status(app, "Forgetting account…")
        })
        .with_child({
            let app = app.clone();
            move |_| sample_compose(app)
        })
        .with_child(move |_| disconnect(app))
}

pub fn folder_picker(app: App, open: StoredSignal<bool>) -> Flex {
    let compose_app = app.clone();
    column(14)
        .surface_style(paint(NAVY, 0.).into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(20, 14)))
        .with_child(|_| brand())
        .with_child({
            let sample = app.mail.is_sample.clone();
            move |_| {
                icon_row(7)
                    .with_child(|_| {
                        column(0)
                            .modifier(Modifier::new().sized(8_usize, 8_usize))
                            .surface_style(paint(MINT, 4.).into_signal())
                    })
                    .with_child(move |_| {
                        Label::new(if sample.read() {
                            "Sample mailbox"
                        } else {
                            "Connected account"
                        })
                        .font_size(13.)
                        .color(FOG.into_signal())
                    })
            }
        })
        .with_child({
            let close = open.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("MAILBOXES", app.mail.clone(), move || {
                        close.update_if_changes(false)
                    })
                    .with_child({
                        let app = app.clone();
                        move |_| account_status(app, "Forgetting account…")
                    })
                    .with_child(move |_| disconnect(app))
                })
                .modifier(fill(&layout))
            }
        })
        .with_child(move |_| sample_compose(compose_app))
        .with_child(move |_| {
            command(
                icons::BACK,
                "Close",
                WHITE,
                PANEL,
                || true,
                move || open.update_if_changes(false),
            )
        })
}

fn folder_choices(heading: &'static str, mail: Mail, dismiss: impl Fn() + 'static) -> Flex {
    let dismiss = Rc::new(dismiss);
    // Folder snapshots are fixed for an account. The shell remounts for a new account.
    let mut items = column(6)
        .surface_style(paint(NAVY, 0.).into_signal())
        .with_child(move |_| {
            title(heading, 11.)
                .color(FOG.into_signal())
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 6)))
        });
    let folders = mail.folders.read();
    for folder in folders.iter() {
        let folder = folder.clone();
        let dismiss = dismiss.clone();
        let mail = mail.clone();
        items = items.with_child(move |_| {
            let active = mail.folder.clone();
            let choice = folder.clone();
            let selected = move || active.read().as_ref() == Some(&choice);
            let background = selected.clone();
            let color = selected.clone();
            let asset = match folder.name.to_ascii_lowercase().as_str() {
                _ if folder.inbox => icons::INBOX,
                "archive" => icons::ARCHIVE,
                "drafts" => icons::DRAFT,
                "trash" => icons::TRASH,
                _ => icons::FOLDER,
            };
            let rows = mail.rows.clone();
            let count_active = selected.clone();
            let label = folder.name.clone();
            let name = label.clone();
            Pressable::new(
                move |_| {
                    icon_row(8)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 10)))
                        .surface_style(move || SurfaceStyle {
                            background: Some(if background() { BLUE } else { NAVY }),
                            corner_radius: 9.0,
                            ..Default::default()
                        })
                        .with_child(move |_| {
                            icon(asset, 18, move || Some(if color() { WHITE } else { FOG }))
                        })
                        .with_child(move |layout| {
                            Label::new(label.into_signal())
                                .color(WHITE.into_signal())
                                .font_size(14.0)
                                .max_lines(Some(1).into_signal())
                                .modifier(summary_fill(&layout))
                        })
                        .with_child(move |_| {
                            title(
                                move || {
                                    if count_active() {
                                        rows.read().len().to_string()
                                    } else {
                                        String::new()
                                    }
                                },
                                13.,
                            )
                            .color(WHITE.into_signal())
                        })
                },
                move || {
                    mail.choose_folder(folder.clone());
                    dismiss();
                },
            )
            .selected(selected)
            .modifier(Modifier::new().accessibility(Accessibility::new().label(name)))
        });
    }
    items
}

fn disconnect(app: App) -> Pressable {
    let label = if app.mail.is_sample.read() {
        "Close sample"
    } else {
        "Disconnect and forget"
    };
    let check = app.clone();
    command(
        icons::CLOSE,
        label,
        FOG,
        PANEL,
        move || !check.busy.read() && !check.mail.mutating.read(),
        move || app.forget(),
    )
}

fn selection_toolbar(mail: Mail) -> impl Component {
    let selecting = mail.selecting.clone();
    let start = mail.clone();
    Show::new(
        move || selecting.read(),
        move || Box::new(bulk_toolbar(mail.clone())),
        move || {
            let enabled = start.clone();
            let start = start.clone();
            Box::new(
                icon_row(0)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(4, 12)))
                    .with_child(move |_| {
                        Button::new("Select messages", move || start.selecting.update(true))
                            .enabled(move || !enabled.search.results.read().is_empty())
                    }),
            )
        },
    )
}

fn bulk_toolbar(mail: Mail) -> Flex {
    let count = mail.clone();
    let cancel = mail.clone();
    let read = mail.clone();
    let flag = mail.clone();
    let archive = mail.clone();
    let moving = mail.clone();
    let delete = mail.clone();
    let enabled = move || mail.can_mutate() && !mail.checked_ids().is_empty();
    let first = enabled.clone();
    column(4)
        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 12)))
        .surface_style(paint(Color::SecondaryBackground, 0.).into_signal())
        .with_child(move |_| {
            icon_row(6)
                .with_child(move |layout| {
                    title(
                        move || {
                            let len = count.checked_ids().len();
                            if len == count.selection_limit() {
                                format!("{len} selected (limit)")
                            } else {
                                format!("{len} selected")
                            }
                        },
                        15.,
                    )
                    .modifier(summary_fill(&layout))
                })
                .with_child(move |_| Button::new("Done", move || cancel.end_selection()))
        })
        .with_child(move |_| {
            let flag_enabled = first.clone();
            let archive_enabled = first.clone();
            let archive_folder = archive.clone();
            icon_row(4)
                .with_child(move |_| {
                    Button::new("Mark read", move || read.mark_checked_read()).enabled(first)
                })
                .with_child(move |_| {
                    Button::new("Flag", move || flag.flag_checked()).enabled(flag_enabled)
                })
                .with_child(move |_| {
                    Button::new("Archive", move || {
                        if let Some(folder) = archive.archive_folder() {
                            archive.move_checked(archive.checked_ids(), folder);
                        }
                    })
                    .enabled(move || archive_enabled() && archive_folder.archive_folder().is_some())
                })
        })
        .with_child(move |_| {
            let move_enabled = enabled.clone();
            let destinations = moving.folders.clone();
            icon_row(4)
                .with_child(move |_| {
                    Button::new("Move…", move || {
                        moving.dialogs.move_checked(moving.checked_ids())
                    })
                    .enabled(move || move_enabled() && destinations.read().len() > 1)
                })
                .with_child(move |_| {
                    Button::new("Delete…", move || {
                        delete.dialogs.delete_checked(delete.checked_ids())
                    })
                    .enabled(enabled)
                })
        })
}

fn bulk_status(mail: Mail) -> impl Component {
    let visible = mail.bulk_status.clone();
    Show::new(
        move || visible.read().is_some(),
        move || {
            let text = mail.bulk_status.clone();
            let undo = mail.clone();
            let undo_visible = mail.bulk_status.clone();
            let undo_enabled = mail.clone();
            let dismiss = mail.bulk_status.clone();
            Box::new(
                icon_row(6)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 12)))
                    .surface_style(paint(Color::SecondaryBackground, 0.).into_signal())
                    .with_child(move |layout| {
                        Label::status(move || {
                            text.read().map_or_else(
                                reactive::widgets::StatusText::default,
                                |status| reactive::widgets::StatusText {
                                    revision: status.revision,
                                    text: status.text,
                                },
                            )
                        })
                        .max_lines(None.into_signal())
                        .modifier(summary_fill(&layout))
                    })
                    .with_child(move |_| {
                        Show::new(
                            move || undo_visible.read().is_some_and(|status| status.can_undo()),
                            move || {
                                let undo = undo.clone();
                                let enabled = undo_enabled.clone();
                                Box::new(Button::new("Undo", move || undo.undo_move()).enabled(
                                    move || !enabled.loading.read() && !enabled.mutating.read(),
                                ))
                            },
                            || Box::new(()),
                        )
                    })
                    .with_child(move |_| Button::new("Dismiss", move || dismiss.update(None))),
            )
        },
        || Box::new(()),
    )
}

pub fn messages(mail: Mail, compact: bool, open: impl Fn(MessageId) + 'static) -> Flex {
    let open = Rc::new(open);
    let counts = mail.clone();
    let status_text = move || {
        let rows = counts.rows.read();
        if counts.mutating.read() {
            "Saving…".into()
        } else if counts.loading.read() {
            "Loading…".into()
        } else if counts.search.active() {
            format!(
                "{} of {} loaded",
                counts.search.results.read().len(),
                rows.len()
            )
        } else {
            format!(
                "{} unread   ·   {} loaded",
                rows.iter().filter(|r| r.unread).count(),
                rows.len()
            )
        }
    };
    let mut pane = column(0);
    if compact {
        pane = pane.with_child(move |_| {
            column(0)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 16)))
                .surface_style(paint(Color::SecondaryBackground, 0.).into_signal())
                .with_child(move |_| {
                    Label::new(status_text)
                        .color(Color::SecondaryLabel.into_signal())
                        .font_size(13.)
                        .font_weight(FontWeight::Medium.into_signal())
                        .max_lines(Some(1).into_signal())
                })
        });
    } else {
        let folder = mail.folder.clone();
        let refresh = mail.clone();
        let header = icon_row(10)
            .with_child(move |layout| {
                column(4)
                    .modifier(summary_fill(&layout))
                    .with_child(move |_| {
                        title(
                            move || {
                                folder
                                    .read()
                                    .map(|f| f.name)
                                    .unwrap_or_else(|| "Mailboxes".into())
                            },
                            26.,
                        )
                        .color(WHITE.into_signal())
                        .max_lines(Some(1).into_signal())
                    })
                    .with_child(move |_| {
                        Label::new(status_text)
                            .color(MINT.into_signal())
                            .font_size(13.)
                            .font_weight(FontWeight::Medium.into_signal())
                            .max_lines(Some(1).into_signal())
                    })
            })
            .with_child(move |_| {
                icon_action(icons::REFRESH, "Refresh", move || {
                    if refresh.folder.read().is_some()
                        && !refresh.mutating.read()
                        && !refresh.loading.read()
                    {
                        refresh.refresh();
                    }
                })
            });
        pane = pane.with_child(move |_| {
            header
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(17, 16)))
                .surface_style(paint(NAVY, 0.).into_signal())
        });
    }
    pane
        .with_child({
            let mail = mail.clone();
            move |_| selection_toolbar(mail)
        })
        .with_child({
            let mail = mail.clone();
            move |_| bulk_status(mail)
        })
        .with_child({
            let search = mail.search.clone();
            move |_| {
                let visible = search.clone();
                let panel_search = search.clone();
                Show::new(
                    move || !compact || visible.is_open(),
                    move || Box::new(filter::controls(panel_search.clone(), compact)),
                    || Box::new(()),
                )
            }
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child({
            let mail = mail.clone();
            move |_| {
                Show::new(
                    {
                        let error = mail.error.clone();
                        move || error.read().is_some()
                    },
                    move || {
                        let mail = mail.clone();
                        Box::new(
                            column(4)
                                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(0, 12)))
                                .with_child({
                                    let error = mail.error.clone();
                                    move |_| {
                                        Label::new(move || {
                                            error
                                                .read()
                                                .map(|error| error.to_string())
                                                .unwrap_or_default()
                                        })
                                    }
                                })
                                .with_child(move |_| {
                                    Button::new("Retry", move || {
                                        if mail.has_more.read() {
                                            mail.load_more();
                                        } else {
                                            mail.refresh();
                                        }
                                    })
                                }),
                        )
                    },
                    || Box::new(()),
                )
            }
        })
        .with_child({
            let mail = mail.clone();
            move |_| action_error(mail)
        })
        .with_child(move |layout| {
            let scroll = mail.scroll.clone();
            LazyList::new(move |list| {
                list.items_keyed(
                    mail.search.results.clone(),
                    |row: &Summary| row.id.clone(),
                    {
                        let selected = mail.selected();
                        let mail = mail.clone();
                        move |item| message_row(item, selected.clone(), mail.clone(), open.clone())
                    },
                );
                list.item_when(
                    {
                        let mail = mail.clone();
                        move || {
                            mail.search.results.read().is_empty()
                                && !mail.loading.read()
                                && mail.error.read().is_none()
                                && (!mail.has_more.read() || mail.search.active())
                        }
                    },
                    {
                        let mail = mail.clone();
                        move || {
                            muted(if mail.search.active() {
                                "No matching messages loaded."
                            } else if mail.folder.read().is_some() {
                                "This folder is empty."
                            } else {
                                "There are no readable folders."
                            })
                            .modifier(Modifier::new().paddings(EdgeInsets::all(18)))
                        }
                    },
                );
                list.item_when(mail.loading.clone(), || {
                    muted("Loading messages…")
                        .modifier(Modifier::new().paddings(EdgeInsets::all(18)))
                });
                list.item_when(
                    {
                        let mail = mail.clone();
                        move || {
                            mail.has_more.read()
                                && !mail.mutating.read()
                                && !mail.loading.read()
                                && mail.error.read().is_none()
                        }
                    },
                    move || {
                        let mail = mail.clone();
                        Button::new("Load more messages", move || mail.load_more())
                            .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                    },
                );
            })
            .state(scroll)
            .trailing_swipe_actions()
            .modifier(fill(&layout))
        })
}

/// Deterministic avatar background per sender: FNV-1a over the sender string.
fn avatar_color(sender: &str) -> Color {
    const PALETTE: [Color; 8] = [
        Color::rgba(0.85, 0.27, 0.31, 1.0),
        Color::rgba(0.88, 0.50, 0.12, 1.0),
        Color::rgba(0.36, 0.61, 0.25, 1.0),
        Color::rgba(0.13, 0.55, 0.62, 1.0),
        Color::rgba(0.27, 0.46, 0.83, 1.0),
        Color::rgba(0.51, 0.35, 0.77, 1.0),
        Color::rgba(0.76, 0.31, 0.55, 1.0),
        Color::rgba(0.47, 0.43, 0.38, 1.0),
    ];
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in sender.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    PALETTE[(hash % PALETTE.len() as u64) as usize]
}

/// Up to two initials for the avatar, from the display name when present.
fn initials(sender: &str) -> String {
    let name = sender.split('<').next().unwrap_or(sender).trim();
    let mut initials = String::new();
    for word in name.split_whitespace() {
        if let Some(first) = word.chars().next() {
            initials.extend(first.to_uppercase());
            if initials.chars().count() == 2 {
                break;
            }
        }
    }
    if initials.is_empty() {
        "?".into()
    } else {
        initials
    }
}

/// A colored circle with the sender's initials, like a mail client avatar.
fn avatar(sender: impl Signal<Value = String> + 'static, size: usize) -> Flex {
    let sender = Rc::new(sender);
    Flex::new(
        FlexProps {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..Default::default()
        }
        .into_signal(),
    )
    .modifier(Modifier::new().sized(size, size))
    .surface_style({
        let sender = sender.clone();
        move || SurfaceStyle {
            background: Some(avatar_color(
                sender.read().split('<').next().unwrap_or_default().trim(),
            )),
            corner_radius: (size / 2) as f32,
            ..Default::default()
        }
    })
    .with_child({
        let sender = sender.clone();
        move |_| {
            Label::new(move || initials(&sender.read()))
                .font_size((size as f64 * 0.4).floor())
                .font_weight(FontWeight::Semibold.into_signal())
                .color(Color::rgba(1.0, 1.0, 1.0, 1.0).into_signal())
                .alignment(TextAlignment::Center.into_signal())
        }
    })
}

/// A small accent circle marking unread rows.
fn unread_dot(color: impl Signal<Value = Color> + 'static) -> Flex {
    Flex::new(FlexProps::default().into_signal())
        .modifier(Modifier::new().sized(7_usize, 7_usize))
        .surface_style(move || paint(color.read(), 3.5))
}

fn summary_label(item: ReadStoredSignal<Summary>, text: fn(Summary) -> String, size: f64) -> Label {
    let value = item.clone();
    Label::new(move || text(value.read()))
        .font_size(size)
        .font_weight(move || {
            if item.read().unread {
                FontWeight::Semibold
            } else {
                FontWeight::Regular
            }
        })
        .max_lines(Some(1).into_signal())
}

// Let single-line text shrink before it pushes the date and status icons offscreen.
fn summary_fill(layout: &reactive::widgets::FlexScope) -> Modifier {
    fill(layout).min_width(0_usize)
}

fn summary_lines(
    item: ReadStoredSignal<Summary>,
    selected: impl Fn() -> bool + 'static,
    foreground: impl Fn(Color) -> Color + Clone + 'static,
) -> Flex {
    let marker_color = foreground.clone();
    let sender_color = foreground.clone();
    let date_color = foreground.clone();
    let unread_color = foreground.clone();
    let subject_color = foreground.clone();
    let preview_color = foreground.clone();
    let flag_color = foreground.clone();
    let sender = item.clone();
    let date = item.clone();
    let unread = item.clone();
    let subject = item.clone();
    let preview = item.clone();
    let flag = item.clone();
    column(3)
        .with_child(move |_| {
            icon_row(8)
                .with_child(move |_| {
                    Show::new(
                        selected,
                        move || {
                            let color = marker_color.clone();
                            Box::new(Label::new("✓").color(move || color(Color::Label)).modifier(
                                Modifier::new().accessibility(Accessibility::new().hidden(true)),
                            ))
                        },
                        || Box::new(()),
                    )
                })
                .with_child(move |layout| {
                    summary_label(sender, |row| row.sender, 14.0)
                        .color(move || sender_color(Color::Label))
                        .modifier(summary_fill(&layout))
                })
                .with_child(move |_| {
                    Label::new(move || crate::dates::received(&date.read().received_at))
                        .color(move || date_color(Color::SecondaryLabel))
                        .font_size(12.0)
                        .max_lines(Some(1).into_signal())
                })
        })
        .with_child(move |_| {
            icon_row(6)
                .with_child(move |_| {
                    Show::new(
                        move || unread.read().unread,
                        move || {
                            let color = unread_color.clone();
                            Box::new(unread_dot(move || color(BLUE)))
                        },
                        || Box::new(()),
                    )
                })
                .with_child(move |layout| {
                    summary_label(subject, |row| row.subject, 14.0)
                        .color(move || subject_color(Color::Label))
                        .modifier(summary_fill(&layout))
                })
        })
        .with_child(move |_| {
            icon_row(6)
                .with_child(move |layout| {
                    Label::new(move || preview.read().preview)
                        .color(move || preview_color(Color::SecondaryLabel))
                        .font_size(12.0)
                        .max_lines(Some(1).into_signal())
                        .modifier(summary_fill(&layout))
                })
                .with_child(move |_| {
                    Show::new(
                        move || flag.read().flagged,
                        move || {
                            let color = flag_color.clone();
                            Box::new(icon(icons::FLAG, 15, move || Some(color(GOLD))))
                        },
                        || Box::new(()),
                    )
                })
                .with_child(move |_| {
                    Show::new(
                        move || item.read().has_attachment,
                        move || {
                            let color = foreground.clone();
                            Box::new(icon(icons::ATTACHMENT, 13, move || {
                                Some(color(Color::SecondaryLabel))
                            }))
                        },
                        || Box::new(()),
                    )
                })
        })
}

fn message_row(
    item: ReadStoredSignal<Summary>,
    selected: ReadStoredSignal<Option<MessageId>>,
    mail: Mail,
    open: Rc<impl Fn(MessageId) + 'static>,
) -> impl Component {
    use reactive::widgets::{SwipeAction, register_trailing_swipe_action};

    let archive_item = item.clone();
    let archive_mail = mail.clone();
    let swipe = {
        let item = item.clone();
        let mail = mail.clone();
        move || {
            let folder = mail.folder.read()?;
            let id = item.read().id;
            if !mail.can_archive_row(&id) {
                return None;
            }
            let mail = mail.clone();
            Some(SwipeAction {
                title: "Archive".into(),
                run: Box::new(move || {
                    mail.folder
                        .read()
                        .is_some_and(|current| current.id == folder.id)
                        && mail.archive_row(id.clone())
                }),
            })
        }
    };
    let is_selected = {
        let item = item.clone();
        let selecting = mail.selecting.clone();
        let checked = mail.checked.clone();
        move || {
            let id = item.read().id;
            if selecting.read() {
                checked.read().contains(&id)
            } else {
                selected.read().as_ref() == Some(&id)
            }
        }
    };
    let row = Pressable::new(
        {
            let sender = item.clone();
            let selected = is_selected.clone();
            let lines = item.clone();
            move |ctx| {
                let theme = use_theme(ctx);
                let colors = move || {
                    theme
                        .as_ref()
                        .map_or_else(ThemeColors::default, |t| t.read().colors)
                };
                let background_colors = colors.clone();
                let is_selected = selected.clone();
                let marker = selected.clone();
                let foreground = move |default| {
                    if selected() {
                        colors().on_selection
                    } else {
                        default
                    }
                };
                icon_row(10)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(14, 16)))
                    .surface_style(move || {
                        let colors = background_colors();
                        paint(
                            if is_selected() {
                                colors.selection
                            } else {
                                colors.background
                            },
                            0.,
                        )
                    })
                    .with_child(move |_| avatar(move || sender.read().sender, 40))
                    .with_child(move |layout| {
                        summary_lines(lines, marker, foreground).modifier(summary_fill(&layout))
                    })
            }
        },
        {
            let item = item.clone();
            let mail = mail.clone();
            move || {
                let id = item.read().id;
                if mail.selecting.read() {
                    mail.toggle_checked(id);
                } else {
                    open(id);
                }
            }
        },
    )
    .selected(is_selected)
    .modifier(Modifier::new().accessibility({
        let item = item.clone();
        move || {
            let row = item.read();
            let mut label = format!(
                "{}, from {}, {}",
                row.subject,
                row.sender,
                crate::dates::received(&row.received_at)
            );
            if row.unread {
                label.push_str(", unread");
            }
            if row.flagged {
                label.push_str(", flagged");
            }
            if row.has_attachment {
                label.push_str(", has attachment");
            }
            Accessibility::new().label(label)
        }
    }));
    let menu = ContextMenu::new(row)
        .item("Archive", move || {
            archive_mail.archive_row(archive_item.read().id);
        })
        .item("Toggle selection", {
            let item = item.clone();
            let mail = mail.clone();
            move || {
                mail.selecting.update_if_changes(true);
                mail.toggle_checked(item.read().id);
            }
        })
        .item("Toggle read status", {
            let item = item.clone();
            let mail = mail.clone();
            move || {
                let row = item.read();
                mail.mark_seen(Rc::from([row.id]), row.unread);
            }
        })
        .item("Toggle flag", {
            let item = item.clone();
            let mail = mail.clone();
            move || {
                let row = item.read();
                mail.set_flagged(Rc::from([row.id]), !row.flagged);
            }
        })
        .item("Move…", {
            let item = item.clone();
            let mail = mail.clone();
            move || {
                if mail.can_mutate() {
                    mail.dialogs.move_message(item.read());
                }
            }
        })
        .item_with_role("Delete…", MenuItemRole::Destructive, move || {
            if mail.can_mutate() {
                mail.dialogs.confirm_delete(item.read());
            }
        });
    move |ctx: &mut SetupContext| {
        register_trailing_swipe_action(ctx, swipe);
        ctx.child(menu);
    }
}

fn action_error(mail: Mail) -> impl Component {
    Show::new(
        {
            let action_error = mail.action_error.clone();
            move || action_error.read().is_some()
        },
        move || {
            let mail = mail.clone();
            Box::new(
                column(4)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(0, 12)))
                    .with_child({
                        let action_error = mail.action_error.clone();
                        move |_| {
                            Label::new(move || {
                                action_error
                                    .read()
                                    .map(|error| error.to_string())
                                    .unwrap_or_default()
                            })
                        }
                    })
                    .with_child(move |_| Button::new("Dismiss", move || mail.clear_action_error())),
            )
        },
        || Box::new(()),
    )
}

pub fn reader(mail: Mail, compact: bool) -> Flex {
    let mut pane = column(0);
    if compact {
        let mail = mail.clone();
        pane = pane.with_child(move |_| action_error(mail));
    }
    pane.with_child(move |layout| {
        let modifier = fill(&layout);
        move |ctx: &mut SetupContext| {
            let owner = ctx.component_id();
            ctx.create_effect(move |scope, previous: Option<(Option<MessageId>, _)>| {
                let selected = mail.selected().read();
                if let Some((last, child)) = previous {
                    if last == selected {
                        return (last, child);
                    }
                    scope.dispose_component(child);
                }
                let mail = mail.clone();
                let id = selected.clone();
                let modifier = modifier.clone();
                let (child, _) = scope.setup_child(owner, move |context| {
                    context.child(
                        ScrollView::new(ScrollDirection::Vertical, move |_| {
                            if let Some(id) = id {
                                let summary =
                                    mail.rows.read().iter().find(|row| row.id == id).cloned();
                                detail(mail, id, summary)
                            } else {
                                column(15)
                                    .modifier(Modifier::new().paddings(EdgeInsets {
                                        top: 145,
                                        ..EdgeInsets::all(24)
                                    }))
                                    .with_child(|_| {
                                        centered(0).with_child(|_| {
                                            Image::vector(icons::LETTER, None::<&str>).modifier(
                                                Modifier::new().sized(224_usize, 152_usize),
                                            )
                                        })
                                    })
                                    .with_child(|_| {
                                        title("Select a message", 24.)
                                            .alignment(TextAlignment::Center.into_signal())
                                    })
                                    .with_child(|_| {
                                        muted("Opening a message keeps its read status unchanged.")
                                            .max_lines(None.into_signal())
                                            .alignment(TextAlignment::Center.into_signal())
                                    })
                            }
                        })
                        .modifier(modifier),
                    );
                });
                (selected, child)
            });
        }
    })
}

fn detail(mail: Mail, id: MessageId, summary: Option<Summary>) -> Flex {
    let modifier = Modifier::new().paddings(EdgeInsets::all(24));
    let reading = mail.reading();
    column(19)
        .modifier(modifier)
        .with_child({
            let folder = mail.folder.clone();
            move |_| {
                icon_row(7)
                    .with_child(|_| glyph(icons::INBOX, 17, BLUE))
                    .with_child(move |_| {
                        title(
                            move || {
                                folder
                                    .read()
                                    .map(|f| f.name.to_uppercase())
                                    .unwrap_or_default()
                            },
                            12.,
                        )
                        .color(BLUE.into_signal())
                    })
            }
        })
        .with_child({
            let reading = reading.clone();
            let summary = summary.clone();
            move |_| {
                icon_row(10).with_child(move |layout| {
                    title(
                        move || match reading.read() {
                            Reading::Ready(detail) => detail.subject.clone(),
                            _ => summary
                                .as_ref()
                                .map_or_else(|| "Message".into(), |row| row.subject.clone()),
                        },
                        28.0,
                    )
                    .max_lines(None.into_signal())
                    .selectable(true)
                    .modifier(fill(&layout))
                })
            }
        })
        .with_child({
            let reading = reading.clone();
            move |_| {
                let sender = {
                    let reading = reading.clone();
                    let summary = summary.clone();
                    move || match reading.read() {
                        Reading::Ready(detail) => detail.sender.clone(),
                        _ => summary
                            .as_ref()
                            .map(|row| row.sender.clone())
                            .unwrap_or_default(),
                    }
                };
                icon_row(12)
                    .with_child({
                        let sender = sender.clone();
                        move |_| avatar(sender, 46)
                    })
                    .with_child(move |layout| {
                        column(3)
                            .modifier(
                                Modifier::new()
                                    .with(layout.flex_grow(), 1.0_f32)
                                    .with(layout.flex_shrink(), 1.0_f32)
                                    .min_width(0_usize),
                            )
                            .with_child(move |_| {
                                title(sender, 15.0)
                                    .max_lines(Some(1).into_signal())
                                    .selectable(true)
                            })
                            .with_child(move |_| {
                                muted(move || match reading.read() {
                                    Reading::Ready(detail) => {
                                        let date = crate::dates::full(&detail.date);
                                        if detail.recipients.is_empty() {
                                            date
                                        } else {
                                            format!("{}\n{date}", detail.recipients)
                                        }
                                    }
                                    _ => summary
                                        .as_ref()
                                        .map(|row| crate::dates::full(&row.received_at))
                                        .unwrap_or_default(),
                                })
                                .max_lines(None.into_signal())
                                .selectable(true)
                            })
                    })
            }
        })
        .with_child({
            let mail = mail.clone();
            move |_| actions::toolbar(mail, id)
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child({
            let reading = reading.clone();
            move |_| {
                Label::new(move || match reading.read() {
                    Reading::Idle => String::new(),
                    Reading::Loading => "Loading message…".into(),
                    Reading::Removed => "This message is no longer available on the server.".into(),
                    Reading::Failed(error) => error.to_string(),
                    Reading::Ready(detail) => detail.body.as_ref().map_or_else(
                        || "This message has no readable body.".into(),
                        |body| body.text.clone(),
                    ),
                })
                .font_size(16.)
                .max_lines(None.into_signal())
                .selectable(true)
            }
        })
        .with_child({
            let reading = reading.clone();
            move |_| {
                Show::new(
                    move || matches!(reading.read(), Reading::Failed(_)),
                    move || {
                        let mail = mail.clone();
                        Box::new(Button::new("Retry message", move || mail.retry_detail()))
                    },
                    || Box::new(()),
                )
            }
        })
        .with_child({
            let reading = reading.clone();
            move |_| {
                body_notice(reading, "The server truncated this message.", |body| {
                    body.truncated
                })
            }
        })
        .with_child(move |_| {
            body_notice(
                reading,
                "Some parts of this message could not be read.",
                |body| body.incomplete,
            )
        })
}

fn body_notice(
    reading: ReadStoredSignal<Reading>,
    notice: &'static str,
    show: fn(&crate::jmap::MessageBody) -> bool,
) -> Show {
    Show::new(
        move || match reading.read() {
            Reading::Ready(detail) => detail.body.as_ref().is_some_and(show),
            _ => false,
        },
        move || Box::new(muted(notice)),
        || Box::new(()),
    )
}
