use std::rc::Rc;

use kale::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Inbox,
    Archive,
}

impl Folder {
    pub const ALL: [Folder; 2] = [Folder::Inbox, Folder::Archive];

    pub fn label(self) -> &'static str {
        match self {
            Folder::Inbox => "Inbox",
            Folder::Archive => "Archive",
        }
    }

    pub fn action_verb(self) -> &'static str {
        match self {
            Folder::Inbox => "Archive",
            Folder::Archive => "Move to Inbox",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: u64,
    pub sender: &'static str,
    pub email: &'static str,
    pub subject: &'static str,
    pub preview: &'static str,
    pub timestamp: &'static str,
    pub body: &'static str,
    pub unread: bool,
    pub folder: Folder,
}

/// Shared mail state owned above the UI.
///
/// Both the portable screen and platform-adapted hosts drive the exact same
/// signals and commands so selection, list scroll position, and archive state
/// stay consistent without duplicating logic.
#[derive(Clone)]
pub struct MailState {
    pub messages: StoredSignal<Rc<[Message]>>,
    pub folder: StoredSignal<Folder>,
    pub selected_id: StoredSignal<Option<u64>>,
    pub reader_open: StoredSignal<bool>,
    pub status: StoredSignal<String>,
    pub archived_actions: StoredSignal<u32>,
    pub shortcut_enabled: StoredSignal<bool>,
    pub list_state: ListState,
}

impl MailState {
    pub fn new(ctx: &SetupContext) -> Self {
        let initial = sample_messages();
        let first_inbox = initial
            .iter()
            .find(|m| m.folder == Folder::Inbox)
            .map(|m| m.id);
        Self {
            messages: ctx.create_signal(initial),
            folder: ctx.create_signal(Folder::Inbox),
            selected_id: ctx.create_signal(first_inbox),
            reader_open: ctx.create_signal(false),
            status: ctx.create_signal(String::from("5 messages in Inbox")),
            archived_actions: ctx.create_signal(0),
            shortcut_enabled: ctx.create_signal(true),
            list_state: ListState::new(ctx),
        }
    }

    pub fn visible_messages(&self) -> Rc<[Message]> {
        let folder = self.folder.read();
        self.messages
            .read()
            .iter()
            .filter(|m| m.folder == folder)
            .cloned()
            .collect::<Vec<_>>()
            .into()
    }

    pub fn selected_message(&self) -> Option<Message> {
        let id = self.selected_id.read()?;
        let folder = self.folder.read();
        self.messages
            .read()
            .iter()
            .find(|m| m.id == id && m.folder == folder)
            .cloned()
    }

    pub fn folder_count(&self, folder: Folder) -> usize {
        self.messages
            .read()
            .iter()
            .filter(|m| m.folder == folder)
            .count()
    }

    pub fn unread_count(&self, folder: Folder) -> usize {
        self.messages
            .read()
            .iter()
            .filter(|m| m.folder == folder && m.unread)
            .count()
    }

    pub fn select(&self, id: u64) {
        self.selected_id.update_if_changes(Some(id));
        let current = self.messages.read();
        if current.iter().any(|m| m.id == id && m.unread) {
            let updated: Rc<[Message]> = current
                .iter()
                .cloned()
                .map(|mut m| {
                    if m.id == id {
                        m.unread = false;
                    }
                    m
                })
                .collect::<Vec<_>>()
                .into();
            self.messages.update(updated);
        }
    }

    pub fn open(&self, id: u64) {
        self.select(id);
        self.reader_open.update_if_changes(true);
    }

    /// Closes the compact/native detail reader while preserving `selected_id`.
    pub fn close_reader(&self) {
        self.reader_open.update_if_changes(false);
    }

    pub fn switch_folder(&self, folder: Folder) {
        if self.folder.read() == folder {
            return;
        }
        self.folder.update(folder);
        self.reader_open.update_if_changes(false);
        let first = self
            .messages
            .read()
            .iter()
            .find(|m| m.folder == folder)
            .map(|m| m.id);
        self.selected_id.update_if_changes(first);
        let count = self.folder_count(folder);
        self.status
            .update(format!("{count} messages in {}", folder.label()));
    }

    /// Moves the selected message between Inbox and Archive and advances
    /// selection cleanly to the next remaining message in the active folder.
    pub fn archive_selected(&self) -> bool {
        let Some(selected) = self.selected_message() else {
            return false;
        };
        let active_folder = self.folder.read();
        let target_folder = match active_folder {
            Folder::Inbox => Folder::Archive,
            Folder::Archive => Folder::Inbox,
        };

        let visible_before = self.visible_messages();
        let current_pos = visible_before
            .iter()
            .position(|m| m.id == selected.id)
            .unwrap_or(0);

        let updated: Rc<[Message]> = self
            .messages
            .read()
            .iter()
            .cloned()
            .map(|mut m| {
                if m.id == selected.id {
                    m.folder = target_folder;
                    m.unread = false;
                }
                m
            })
            .collect::<Vec<_>>()
            .into();
        self.messages.update(updated);

        let visible_after = self.visible_messages();
        let next_selection = if visible_after.is_empty() {
            None
        } else {
            Some(visible_after[current_pos.min(visible_after.len() - 1)].id)
        };
        self.selected_id.update_if_changes(next_selection);
        if next_selection.is_none() {
            self.reader_open.update_if_changes(false);
        }

        let count = self.archived_actions.read() + 1;
        self.archived_actions.update(count);
        let verb = match target_folder {
            Folder::Archive => "Archived",
            Folder::Inbox => "Restored",
        };
        self.status
            .update(format!("{verb} \"{}\" ({count} actions)", selected.subject));
        true
    }

    pub fn reset_sample_data(&self) {
        let initial = sample_messages();
        let first_inbox = initial
            .iter()
            .find(|m| m.folder == Folder::Inbox)
            .map(|m| m.id);
        self.messages.update(initial);
        self.folder.update(Folder::Inbox);
        self.selected_id.update(first_inbox);
        self.reader_open.update(false);
        self.archived_actions.update(0u32);
        self.status
            .update(String::from("Restored sample inbox (5 messages)"));
    }
}

pub fn sample_messages() -> Rc<[Message]> {
    Rc::from([
        Message {
            id: 1,
            sender: "Maya Chen",
            email: "maya.chen@cloudwalker.test",
            subject: "Native host boundary notes",
            preview: "Keeping selection above the split host let us swap AppKit without touching the reader.",
            timestamp: "09:42",
            body: "Hi team,\n\nI walked through the mail screen pilot this morning. Keeping MailState above the UI made it straightforward to keep the exact same message list and reader while adapting the host shell.\n\nTry selecting a thread, archiving it, and comparing the portable layout with the native host.",
            unread: true,
            folder: Folder::Inbox,
        },
        Message {
            id: 2,
            sender: "Tomasz Nowak",
            email: "tomasz@cloudwalker.test",
            subject: "Android Back navigation checklist",
            preview: "Returning from the reader via Back should keep the highlighted row selected.",
            timestamp: "09:15",
            body: "Hey,\n\nOn Android, please verify that pressing system Back while reading a message pops back to the inbox list and preserves the selected row highlight.\n\nWhen the inbox list is already on top, pressing Back again should fall through to Android's native dispatcher.",
            unread: true,
            folder: Folder::Inbox,
        },
        Message {
            id: 3,
            sender: "Priya Nair",
            email: "priya.nair@cloudwalker.test",
            subject: "Q3 release train readiness",
            preview: "All five targets build from the shared workspace with zero backend-specific hacks.",
            timestamp: "Yesterday",
            body: "Quick update on the Q3 release train:\n\n- AppKit, GTK 4, UIKit, Android Views, and WinUI 3 all run the portable mail screen.\n- Platform adaptations stay isolated inside src/host/.\n- Let's track any friction in #164 so we only promote helpers with real multi-platform demand.",
            unread: false,
            folder: Folder::Inbox,
        },
        Message {
            id: 4,
            sender: "Lucas Meyer",
            email: "lucas@cloudwalker.test",
            subject: "Keyboard shortcut ergonomics on macOS",
            preview: "Binding ⌘E on the existing NSButton keeps the shared click handler intact.",
            timestamp: "Yesterday",
            body: "On macOS, binding the key equivalent directly onto the existing Archive NSButton keeps the shared title, primary role styling, enabled state, and click handler untouched.\n\nToggle the shortcut switch in the toolbar to test reactive updates on the live control.",
            unread: false,
            folder: Folder::Inbox,
        },
        Message {
            id: 5,
            sender: "Hannah Okafor",
            email: "hannah@cloudwalker.test",
            subject: "Design tokens for selected rows",
            preview: "ThemeColors::selection and on_selection keep contrast legible in light and dark mode.",
            timestamp: "Mon",
            body: "Reminder that ThemeProvider exposes semantic selection and on_selection colors.\n\nPairing them with Pressable::selected ensures assistive technology announces the active message row alongside the visual highlight.",
            unread: false,
            folder: Folder::Inbox,
        },
        Message {
            id: 6,
            sender: "Build Bot",
            email: "ci@cloudwalker.test",
            subject: "Nightly five-target check passed",
            preview: "AppKit, UIKit, Android, GTK 4, and WinUI 3 builds are green.",
            timestamp: "Sun",
            body: "All scheduled target checks passed without warnings.\n\nThis message starts in Archive so you can test switching folders and moving threads back to Inbox.",
            unread: false,
            folder: Folder::Archive,
        },
        Message {
            id: 7,
            sender: "Samira Patel",
            email: "samira@cloudwalker.test",
            subject: "Notes from JMAP handoff review",
            preview: "Archived summary of Waves 1 through 4 layout and navigation primitives.",
            timestamp: "Sat",
            body: "Captured the key takeaways from the JMAP handoff review:\n\n1. Keep durable state above adaptive breakpoints.\n2. Prefer real native containers over fake Stack overlays.\n3. Let platform modules adapt one host or control at a time.",
            unread: false,
            folder: Folder::Archive,
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::core::ReactiveScope;

    #[test]
    fn selection_and_archive_update_shared_state_and_preserve_selection_on_back() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let state = MailState::new(&ctx);

        assert_eq!(state.folder.read(), Folder::Inbox);
        assert_eq!(state.folder_count(Folder::Inbox), 5);
        assert_eq!(state.folder_count(Folder::Archive), 2);
        assert_eq!(state.selected_id.read(), Some(1));

        // Opening message 2 marks it read and opens the reader.
        state.open(2);
        assert_eq!(state.selected_id.read(), Some(2));
        assert!(state.reader_open.read());
        assert!(!state.selected_message().unwrap().unread);

        // Returning from reader via Back preserves selected_id == Some(2).
        state.close_reader();
        assert!(!state.reader_open.read());
        assert_eq!(state.selected_id.read(), Some(2));

        // Archiving message 2 moves it to Archive and advances selection to message 3.
        assert!(state.archive_selected());
        assert_eq!(state.folder_count(Folder::Inbox), 4);
        assert_eq!(state.folder_count(Folder::Archive), 3);
        assert_eq!(state.selected_id.read(), Some(3));
        assert_eq!(state.archived_actions.read(), 1);

        // Switching to Archive selects the first archived message and can restore it.
        state.switch_folder(Folder::Archive);
        assert_eq!(state.folder.read(), Folder::Archive);
        assert_eq!(state.selected_id.read(), Some(2));
        assert!(state.archive_selected());
        assert_eq!(state.folder_count(Folder::Inbox), 5);
        assert_eq!(state.folder_count(Folder::Archive), 2);
    }
}
