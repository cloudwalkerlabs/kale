use super::*;
use assets::icons;
use design::*;
use std::rc::Rc;

/// Capture the message when opening a dialog. The original list row may
/// have been recycled by the time the user confirms.
#[derive(Clone)]
pub struct Dialogs {
    moving: StoredSignal<bool>,
    deleting: StoredSignal<bool>,
    target: StoredSignal<Option<Summary>>,
}

impl Dialogs {
    pub fn new(ctx: &SetupContext) -> Self {
        Self {
            moving: ctx.create_signal(false),
            deleting: ctx.create_signal(false),
            target: ctx.create_signal(None),
        }
    }

    pub fn move_message(&self, row: Summary) {
        self.target.update(Some(row));
        self.moving.update(true);
    }

    pub fn confirm_delete(&self, row: Summary) {
        self.target.update(Some(row));
        self.deleting.update(true);
    }

    pub fn reset(&self) {
        self.moving.update_if_changes(false);
        self.deleting.update_if_changes(false);
        self.target.update_if_changes(None);
    }

    fn target_id(&self, mail: &Mail) -> Option<MessageId> {
        let id = self.target.read()?.id;
        mail.rows
            .read()
            .iter()
            .any(|row| row.id == id)
            .then_some(id)
    }

    pub fn mount(&self, ctx: &SetupContext, mail: Mail) {
        let target = self.target.clone();
        ctx.child(
            Alert::new(self.deleting.clone(), "Delete permanently?", move || {
                let subject = target.read().map(|row| row.subject).unwrap_or_default();
                format!("“{subject}” will be removed from every folder. This cannot be undone.")
            })
            .action("Cancel", AlertActionRole::Cancel, || {})
            .action("Delete", AlertActionRole::Destructive, {
                let mail = mail.clone();
                move || {
                    if let Some(id) = mail.dialogs.target_id(&mail) {
                        mail.delete(Rc::from([id]));
                    }
                }
            }),
        );
        ctx.child(Sheet::new(self.moving.clone(), move |_| {
            let mail = mail.clone();
            column(10)
                .modifier(
                    Modifier::new()
                        .height(340_usize)
                        .paddings(EdgeInsets::all(16)),
                )
                .with_child(|_| title("Move message to…", 19.0))
                .with_child({
                    let mail = mail.clone();
                    move |layout| {
                        ScrollView::new(ScrollDirection::Vertical, move |_| {
                            let mut choices = column(8);
                            for folder in mail.folders.read().iter().cloned() {
                                let mail = mail.clone();
                                choices = choices.with_child(move |_| {
                                    let current = mail.folder.clone();
                                    let destination = folder.clone();
                                    Button::new(folder.name.clone(), move || {
                                        mail.dialogs.moving.update(false);
                                        if let Some(id) = mail.dialogs.target_id(&mail) {
                                            mail.move_to(Rc::from([id]), folder.clone());
                                        }
                                    })
                                    .enabled(move || current.read().as_ref() != Some(&destination))
                                });
                            }
                            choices
                        })
                        .modifier(fill(&layout))
                    }
                })
                .with_child(move |_| {
                    Button::new("Cancel", move || mail.dialogs.moving.update(false))
                })
        }));
    }
}

#[derive(Clone, Copy)]
enum Action {
    Read,
    Flag,
    Move,
    Delete,
}

fn button(mail: Mail, id: MessageId, action: Action, modifier: Modifier) -> Pressable {
    let row = move |mail: &Mail| mail.rows.read().iter().find(|row| row.id == id).cloned();
    let label = {
        let mail = mail.clone();
        let row = row.clone();
        move || {
            match action {
                Action::Read if row(&mail).is_some_and(|row| row.unread) => "Mark read",
                Action::Read => "Mark unread",
                Action::Flag if row(&mail).is_some_and(|row| row.flagged) => "Unflag",
                Action::Flag => "Flag",
                Action::Move => "Move",
                Action::Delete => "Delete",
            }
            .to_owned()
        }
    };
    let enabled = {
        let mail = mail.clone();
        let row = row.clone();
        move || {
            mail.can_mutate()
                && row(&mail).is_some()
                && (!matches!(action, Action::Move) || mail.folders.read().len() > 1)
        }
    };
    let (asset, tint) = match action {
        Action::Read => (icons::ENVELOPE_OPEN, MINT),
        Action::Flag => (icons::FLAG, GOLD),
        Action::Move => (icons::FOLDER, WHITE),
        Action::Delete => (icons::TRASH, Color::rgba(1., 0.68, 0.67, 1.)),
    };
    let state = enabled.clone();
    let description = label.clone();
    Pressable::new(
        move |_| {
            column(5)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(11, 0)))
                .surface_style(move || SurfaceStyle {
                    opacity: if state() { 1. } else { 0.48 },
                    ..Default::default()
                })
                .with_child(move |_| centered(0).with_child(move |_| glyph(asset, 19, tint)))
                .with_child(move |_| {
                    centered(0).with_child(move |_| {
                        Label::new(label)
                            .font_size(11.)
                            .font_weight(FontWeight::Semibold.into_signal())
                            .alignment(TextAlignment::Center.into_signal())
                            .color(WHITE.into_signal())
                    })
                })
        },
        move || {
            if !enabled() {
                return;
            }
            let Some(row) = row(&mail) else { return };
            match action {
                Action::Read => mail.mark_seen(Rc::from([row.id]), row.unread),
                Action::Flag => mail.set_flagged(Rc::from([row.id]), !row.flagged),
                Action::Move => mail.dialogs.move_message(row),
                Action::Delete => mail.dialogs.confirm_delete(row),
            }
        },
    )
    .modifier(modifier.accessibility(move || Accessibility::new().label(description())))
}

pub fn toolbar(mail: Mail, id: MessageId) -> Flex {
    let mut bar = panes::icon_row(0).surface_style(paint(PANEL, 14.).into_signal());
    for action in [Action::Read, Action::Flag, Action::Move, Action::Delete] {
        let mail = mail.clone();
        let id = id.clone();
        bar = bar.with_child(move |layout| button(mail, id, action, fill(&layout)));
    }
    bar
}
