use std::rc::Rc;

use super::*;
use crate::mail::Reading;
use assets::icons;

fn icon(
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
    icon_row(10)
        .with_child(|_| icon(icons::ENVELOPE, 32, Some(Color::Accent).into_signal()))
        .with_child(|_| title(TITLE, 30.0))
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
    ctx.child(ScrollView::new(ScrollDirection::Vertical, move |_| {
        column(14)
            .modifier(Modifier::new().paddings(move || {
                let overlap = insets
                    .as_ref()
                    .map(|value| value.read())
                    .unwrap_or_default();
                EdgeInsets {
                    bottom: 24 + overlap.ime.bottom.max(overlap.safe_area.bottom),
                    ..EdgeInsets::all(24)
                }
            }))
            .with_child(|_| app_heading())
            .with_child(|_| {
                muted("Use a test account. Message actions change mail on the server.")
                    .max_lines(None.into_signal())
            })
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(|_| title("Connect an account", 19.0))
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
                    Button::new("Connect", {
                        let app = app.clone();
                        move || app.connect(&endpoint.text(), &token.text())
                    })
                    .role(ButtonRole::Primary)
                    .enabled(move || !app.busy.read())
                }
            })
            .with_child(move |_| {
                Button::new("Open sample mailbox", {
                    let app = app.clone();
                    move || app.sample()
                })
                .enabled(move || !app.busy.read())
            })
    }));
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
    column(8)
        .modifier(modifier.paddings(EdgeInsets::all(12)))
        .with_child({
            let mail = app.mail.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("Mailboxes", mail, || {})
                })
                .modifier(fill(&layout))
            }
        })
        .with_child({
            let app = app.clone();
            move |_| account_status(app, "Forgetting account…")
        })
        .with_child(move |_| disconnect(app))
}

pub fn folder_picker(app: App, open: StoredSignal<bool>) -> Flex {
    column(8)
        // Android measures the native sheet at wrap content.
        .modifier(
            Modifier::new()
                .height(340_usize)
                .paddings(EdgeInsets::all(14)),
        )
        .with_child({
            let close = open.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("Folder picker", app.mail.clone(), move || {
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
        .with_child(move |_| Button::new("Close", move || open.update_if_changes(false)))
}

fn folder_choices(heading: &'static str, mail: Mail, dismiss: impl Fn() + 'static) -> Flex {
    let dismiss = Rc::new(dismiss);
    // Folder snapshots are fixed for an account. The shell remounts for a new account.
    let mut items = column(8).with_child(move |_| {
        icon_row(8)
            .with_child(|_| icon(icons::FOLDER, 19, Some(Color::Accent).into_signal()))
            .with_child(move |_| title(heading, 18.0))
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
            let asset = if folder.inbox {
                icons::INBOX
            } else {
                icons::FOLDER
            };
            let label = folder.name.clone();
            let name = label.clone();
            Pressable::new(
                move |_| {
                    icon_row(8)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 10)))
                        .surface_style(move || SurfaceStyle {
                            background: background().then_some(Color::SecondaryBackground),
                            corner_radius: 9.0,
                            ..Default::default()
                        })
                        .with_child(move |_| {
                            icon(asset, 18, move || {
                                Some(if color() {
                                    Color::Accent
                                } else {
                                    Color::SecondaryLabel
                                })
                            })
                        })
                        .with_child(move |layout| {
                            Label::new(label.into_signal())
                                .font_size(14.0)
                                .max_lines(Some(1).into_signal())
                                .modifier(fill(&layout))
                        })
                },
                move || {
                    mail.choose_folder(folder.clone());
                    dismiss();
                },
            )
            .modifier(Modifier::new().accessibility(move || {
                Accessibility::new().label(if selected() {
                    format!("{name}, selected")
                } else {
                    name.clone()
                })
            }))
        });
    }
    items
}

fn disconnect(app: App) -> Button {
    Button::new(
        if app.mail.is_sample.read() {
            "Close sample mailbox"
        } else {
            "Disconnect and forget"
        },
        {
            let app = app.clone();
            move || app.forget()
        },
    )
    .role(ButtonRole::Destructive)
    .enabled(move || !app.busy.read() && !app.mail.mutating.read())
}

pub fn messages(
    mail: Mail,
    drawer: Option<StoredSignal<bool>>,
    open: impl Fn(MessageId) + 'static,
) -> Flex {
    let open = Rc::new(open);
    let toolbar = Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            gap: FlexUnit::Absolute(8),
            ..Default::default()
        }
        .into_signal(),
    );
    let toolbar = if let Some(drawer) = drawer {
        toolbar.with_child(move |_| {
            Button::new("Folders", move || {
                drawer.update_if_changes(true);
            })
        })
    } else {
        toolbar
    };
    let toolbar = toolbar.with_child({
        let mail = mail.clone();
        move |layout| {
            muted(move || {
                let count = mail.rows.read().len();
                if mail.mutating.read() {
                    "Saving…".into()
                } else if mail.search.active() {
                    format!("{} of {count} loaded", mail.search.results.read().len())
                } else {
                    format!(
                        "{count} loaded · {} unread",
                        mail.rows.read().iter().filter(|row| row.unread).count()
                    )
                }
            })
            .font_size(12.0)
            .max_lines(Some(1).into_signal())
            .modifier(fill(&layout))
        }
    });
    let toolbar = toolbar.with_child({
        let mail = mail.clone();
        move |_| {
            Button::new("Refresh", {
                let mail = mail.clone();
                move || mail.refresh()
            })
            .enabled(move || {
                mail.folder.read().is_some() && !mail.mutating.read() && !mail.loading.read()
            })
        }
    });

    column(9)
        .with_child({
            let folder = mail.folder.clone();
            let sample = mail.is_sample.clone();
            move |_| {
                column(4)
                    .modifier(Modifier::new().paddings(EdgeInsets {
                        top: 14,
                        left: 14,
                        right: 14,
                        bottom: 0,
                    }))
                    .with_child(move |_| {
                        icon_row(8)
                            .with_child({
                                let folder = folder.clone();
                                move |_| {
                                    icon(
                                        move || match folder.read() {
                                            Some(folder) if folder.inbox => icons::INBOX,
                                            _ => icons::FOLDER,
                                        },
                                        24,
                                        Some(Color::Accent).into_signal(),
                                    )
                                }
                            })
                            .with_child(move |layout| {
                                title(
                                    move || {
                                        folder
                                            .read()
                                            .map(|folder| folder.name)
                                            .unwrap_or_else(|| "Mailboxes".into())
                                    },
                                    26.0,
                                )
                                .max_lines(Some(1).into_signal())
                                .modifier(fill(&layout))
                            })
                    })
                    .with_child(move |_| {
                        muted(if sample.read() {
                            "Sample mailbox"
                        } else {
                            "Connected account"
                        })
                    })
            }
        })
        .with_child({
            let search = mail.search.clone();
            move |_| filter::controls(search)
        })
        .with_child(|_| toolbar.modifier(Modifier::new().paddings(EdgeInsets::symmetric(0, 12))))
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
fn unread_dot() -> Flex {
    Flex::new(FlexProps::default().into_signal())
        .modifier(Modifier::new().sized(7_usize, 7_usize))
        .surface_style(
            SurfaceStyle {
                background: Some(Color::Accent),
                corner_radius: 3.5,
                ..Default::default()
            }
            .into_signal(),
        )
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

// Let single-line text shrink before it pushes the date and status icons
// offscreen. GTK already measures the ellipsis and rejects zero-width probes.
fn summary_fill(layout: &reactive::widgets::FlexScope) -> Modifier {
    let modifier = fill(layout);
    if cfg!(any(target_os = "linux", feature = "gtk")) {
        modifier
    } else {
        modifier.width(0_usize)
    }
}

fn summary_lines(item: ReadStoredSignal<Summary>) -> Flex {
    let sender = item.clone();
    let date = item.clone();
    let unread = item.clone();
    let subject = item.clone();
    let preview = item.clone();
    let flag = item.clone();
    column(3)
        .with_child(move |_| {
            icon_row(8)
                .with_child(move |layout| {
                    summary_label(sender, |row| row.sender, 13.0).modifier(summary_fill(&layout))
                })
                .with_child(move |_| {
                    muted(move || crate::dates::received(&date.read().received_at))
                        .font_size(12.0)
                        .max_lines(Some(1).into_signal())
                })
        })
        .with_child(move |_| {
            icon_row(6)
                .with_child(move |_| {
                    Show::new(
                        move || unread.read().unread,
                        || Box::new(unread_dot()),
                        || Box::new(()),
                    )
                })
                .with_child(move |layout| {
                    summary_label(subject, |row| row.subject, 14.0).modifier(summary_fill(&layout))
                })
        })
        .with_child(move |_| {
            icon_row(6)
                .with_child(move |layout| {
                    muted(move || preview.read().preview)
                        .font_size(12.0)
                        .max_lines(Some(1).into_signal())
                        .modifier(summary_fill(&layout))
                })
                .with_child(move |_| {
                    Show::new(
                        move || flag.read().flagged,
                        || Box::new(icon(icons::FLAG, 13, Some(Color::Accent).into_signal())),
                        || Box::new(()),
                    )
                })
                .with_child(move |_| {
                    Show::new(
                        move || item.read().has_attachment,
                        || {
                            Box::new(icon(
                                icons::ATTACHMENT,
                                13,
                                Some(Color::SecondaryLabel).into_signal(),
                            ))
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
) -> ContextMenu {
    let row = Pressable::new(
        {
            let sender = item.clone();
            let status = item.clone();
            let lines = item.clone();
            move |_| {
                icon_row(10)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(10, 12)))
                    .surface_style(move || SurfaceStyle {
                        background: Some(if selected.read() == Some(status.read().id) {
                            Color::SecondaryBackground
                        } else {
                            Color::Background
                        }),
                        ..Default::default()
                    })
                    .with_child(move |_| avatar(move || sender.read().sender, 36))
                    .with_child(move |layout| summary_lines(lines).modifier(summary_fill(&layout)))
            }
        },
        {
            let item = item.clone();
            move || open(item.read().id)
        },
    )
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
    ContextMenu::new(row)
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
        })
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

pub fn reader(mail: Mail, nav: Option<NavStack<Route>>) -> Flex {
    let mut pane = column(0);
    if nav.is_some() {
        let mail = mail.clone();
        pane = pane.with_child(move |_| action_error(mail));
    }
    if let Some(nav) = nav.filter(|_| !cfg!(target_os = "ios")) {
        pane = pane.with_child(move |_| {
            Button::new("Back to messages", move || {
                nav.pop();
            })
            .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
        });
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
                                column(8)
                                    .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                                    .with_child(|_| {
                                        icon(
                                            icons::ENVELOPE_OPEN,
                                            38,
                                            Some(Color::Accent).into_signal(),
                                        )
                                    })
                                    .with_child(|_| title("Reading pane", 21.0))
                                    .with_child(|_| muted("Select a message to read it here."))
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
    column(13)
        .modifier(modifier)
        .with_child({
            let reading = reading.clone();
            let summary = summary.clone();
            move |_| {
                icon_row(10)
                    .with_child(|_| {
                        icon(icons::ENVELOPE_OPEN, 25, Some(Color::Accent).into_signal())
                    })
                    .with_child(move |layout| {
                        title(
                            move || match reading.read() {
                                Reading::Ready(detail) => detail.subject.clone(),
                                _ => summary
                                    .as_ref()
                                    .map_or_else(|| "Message".into(), |row| row.subject.clone()),
                            },
                            25.0,
                        )
                        .max_lines(None.into_signal())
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
                        move |_| avatar(sender, 42)
                    })
                    .with_child(move |layout| {
                        column(3)
                            .modifier(fill(&layout))
                            .with_child(move |_| title(sender, 15.0))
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
                .max_lines(None.into_signal())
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
