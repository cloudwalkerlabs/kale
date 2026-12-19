use std::{collections::HashSet, rc::Rc};

use kale::prelude::*;

use crate::{
    fixtures::{self, SampleFolder, SampleId},
    jmap::{Change, Cursor, Detail, Error, MessageBody, Page, Reader},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub inbox: bool,
    pub archive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MessageId {
    Sample(SampleId),
    Online(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: MessageId,
    pub sender: String,
    pub subject: String,
    /// Raw RFC 3339 `receivedAt`; rows format it with `crate::dates`.
    pub received_at: String,
    pub preview: String,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    pub mailbox_ids: Vec<String>,
}

type SampleMailbox = std::collections::HashMap<String, Vec<Summary>>;

#[derive(Clone)]
enum Source {
    Sample(Rc<std::cell::RefCell<SampleMailbox>>),
    Online(Reader),
}

enum Action {
    Seen(bool),
    Flagged(bool),
    Move(String),
    Delete,
}

impl Action {
    /// Apply the same change to a sample folder or an optimistic online page.
    fn apply(&self, rows: &mut Vec<Summary>, ids: &[MessageId]) -> Vec<Summary> {
        let mut removed = Vec::new();
        rows.retain_mut(|row| {
            if !ids.contains(&row.id) {
                return true;
            }
            match self {
                Self::Seen(seen) => row.unread = !seen,
                Self::Flagged(flagged) => row.flagged = *flagged,
                Self::Move(_) | Self::Delete => {
                    removed.push(row.clone());
                    return false;
                }
            }
            true
        });
        removed
    }

    fn change(self, from: String, ids: Vec<String>) -> Change {
        match self {
            Self::Seen(seen) => Change::Keywords {
                ids,
                seen: Some(seen),
                flagged: None,
            },
            Self::Flagged(flagged) => Change::Keywords {
                ids,
                seen: None,
                flagged: Some(flagged),
            },
            Self::Move(to) => Change::Move { ids, from, to },
            Self::Delete => Change::Destroy { ids },
        }
    }
}

#[derive(Clone)]
struct Request {
    id: u64,
    reader: Reader,
    folder: String,
    cursor: Option<Cursor>,
    anchor: Option<MessageId>,
}

#[derive(Clone)]
struct DetailRequest {
    sequence: u64,
    reader: Reader,
    message: String,
}

/// One in-flight `Email/set`. The optimistic rows stay in `rows` while the
/// request runs; `snapshot` holds the row list from before the change so a
/// rejected change can roll back, and `generation` detects row lists that
/// were replaced underneath it, which fall back to a full refresh.
#[derive(Clone)]
struct ChangeRequest {
    id: u64,
    reader: Reader,
    changes: Vec<Change>,
    completion: Completion,
    snapshot: Rc<[Summary]>,
    generation: u64,
    removed: Rc<[MessageId]>,
}

#[derive(Clone)]
enum Completion {
    Single,
    Bulk(String),
    Move(UndoMove),
    Undo(UndoMove),
}

#[derive(Clone)]
struct UndoMove {
    from: String,
    to: Folder,
    rows: Vec<(usize, Summary)>,
    generation: u64,
}

impl UndoMove {
    fn restore(&self, rows: &mut Vec<Summary>) {
        for (index, row) in &self.rows {
            if !rows.iter().any(|current| current.id == row.id) {
                rows.insert((*index).min(rows.len()), row.clone());
            }
        }
    }
}

#[derive(Clone)]
pub struct BulkStatus {
    pub revision: u64,
    pub text: String,
    undo: Option<UndoMove>,
}

impl BulkStatus {
    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Idle,
    Loading,
    Ready(Rc<Detail>),
    Removed,
    Failed(Error),
}

#[derive(Clone)]
pub struct Mail {
    pub folders: StoredSignal<Rc<[Folder]>>,
    pub folder: StoredSignal<Option<Folder>>,
    pub rows: StoredSignal<Rc<[Summary]>>,
    pub dialogs: crate::actions::Dialogs,
    pub search: crate::filter::Search,
    selected: StoredSignal<Option<MessageId>>,
    reading: StoredSignal<Reading>,
    detail_request: StoredSignal<Option<DetailRequest>>,
    pub scroll: ListState,
    pub selecting: StoredSignal<bool>,
    pub checked: StoredSignal<Rc<HashSet<MessageId>>>,
    pub bulk_status: StoredSignal<Option<BulkStatus>>,
    pub has_more: StoredSignal<bool>,
    pub loading: StoredSignal<bool>,
    pub error: StoredSignal<Option<Error>>,
    /// Why the last `Email/set` failed, until dismissed or superseded.
    pub action_error: StoredSignal<Option<Error>>,
    pub is_sample: StoredSignal<bool>,
    source: StoredSignal<Option<Source>>,
    cursor: StoredSignal<Option<Cursor>>,
    queried: StoredSignal<Rc<HashSet<String>>>,
    request: StoredSignal<Option<Request>>,
    change_request: StoredSignal<Option<ChangeRequest>>,
    /// True while one `Email/set` is in flight; changes serialize.
    pub mutating: StoredSignal<bool>,
    /// Bumped on every published row list so failed changes can tell whether
    /// their optimistic patch is still the current state of `rows`.
    rows_generation: Rc<std::cell::Cell<u64>>,
    sequence: Rc<std::cell::Cell<u64>>,
    suspended: StoredSignal<bool>,
}

impl Mail {
    pub fn new(ctx: &SetupContext) -> Self {
        let rows = ctx.create_signal(Rc::from([]));
        let scroll = ListState::new(ctx);
        let mail = Self {
            dialogs: crate::actions::Dialogs::new(ctx),
            search: crate::filter::Search::new(ctx, rows.clone(), scroll.clone()),
            folders: ctx.create_signal(Rc::from([])),
            folder: ctx.create_signal(None),
            rows,
            selected: ctx.create_signal(None),
            reading: ctx.create_signal(Reading::Idle),
            detail_request: ctx.create_signal(None),
            scroll,
            selecting: ctx.create_signal(false),
            checked: ctx.create_signal(Rc::default()),
            bulk_status: ctx.create_signal(None),
            has_more: ctx.create_signal(false),
            loading: ctx.create_signal(false),
            error: ctx.create_signal(None),
            action_error: ctx.create_signal(None),
            is_sample: ctx.create_signal(false),
            source: ctx.create_signal(None),
            cursor: ctx.create_signal(None),
            queried: ctx.create_signal(Rc::default()),
            request: ctx.create_signal(None),
            change_request: ctx.create_signal(None),
            mutating: ctx.create_signal(false),
            rows_generation: Rc::new(std::cell::Cell::new(0)),
            sequence: Rc::new(std::cell::Cell::new(0)),
            suspended: ctx.create_signal(false),
        };
        let resource = ctx.create_resource(
            mail.request.clone(),
            |request: Option<Request>| async move {
                let request = request?;
                let id = request.id;
                let work = kale::run_in_background(async move {
                    request
                        .reader
                        .page(&request.folder, request.cursor.as_ref())
                        .await
                })
                .await;
                Some((id, work.unwrap_or(Err(Error::Network))))
            },
        );
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((id, result))) = resource.read() {
                    mail.finish_page(id, result);
                }
            });
        }
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                let visible = mail.scroll.visible_range().read();
                let count = mail.rows.read().len();
                if !mail.is_sample.read()
                    && !mail.search.active()
                    && !mail.mutating.read()
                    && !mail.loading.read()
                    && mail.error.read().is_none()
                    && mail.has_more.read()
                    && !visible.is_empty()
                    && visible.end.saturating_add(5) >= count
                {
                    mail.load_more();
                }
            });
        }
        let resource = ctx.create_resource(
            mail.detail_request.clone(),
            |request: Option<DetailRequest>| async move {
                let request = request?;
                let sequence = request.sequence;
                let result = kale::run_in_background(async move {
                    request.reader.detail(&request.message).await
                })
                .await
                .unwrap_or(Err(Error::Network))
                .map(|detail| detail.map(Rc::new));
                Some((sequence, result))
            },
        );
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((sequence, result))) = resource.read() {
                    mail.finish_detail(sequence, result);
                }
            });
        }
        let resource = ctx.create_resource(
            mail.change_request.clone(),
            |request: Option<ChangeRequest>| async move {
                let request = request?;
                let id = request.id;
                let result =
                    kale::run_in_background(
                        async move { request.reader.apply(&request.changes).await },
                    )
                    .await;
                Some((id, result.unwrap_or(Err(Error::Network))))
            },
        );
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((id, result))) = resource.read() {
                    mail.finish_change(id, result);
                }
            });
        }
        mail
    }

    pub fn selected(&self) -> ReadStoredSignal<Option<MessageId>> {
        self.selected.clone().read_only()
    }

    pub fn reading(&self) -> ReadStoredSignal<Reading> {
        self.reading.clone().read_only()
    }

    pub fn select(&self, message: MessageId) -> bool {
        if self.suspended.read() {
            return false;
        }
        if self.selected.read().as_ref() != Some(&message) {
            self.selected.update(Some(message));
            self.load_detail();
        }
        true
    }

    pub fn clear_selection(&self) {
        self.detail_request.update(None);
        self.selected.update_if_changes(None);
        self.reading.update_if_changes(Reading::Idle);
    }

    pub fn retry_detail(&self) {
        if !self.suspended.read() && matches!(self.reading.read(), Reading::Failed(_)) {
            self.load_detail();
        }
    }

    /// True when a new change may be submitted: connected, idle, and with
    /// something to change. Changes serialize, so only one runs at a time.
    pub fn can_mutate(&self) -> bool {
        !self.suspended.read()
            && !self.loading.read()
            && !self.mutating.read()
            && !self.rows.read().is_empty()
    }

    pub fn clear_action_error(&self) {
        self.action_error.update_if_changes(None);
    }

    pub fn mark_seen(&self, ids: Rc<[MessageId]>, seen: bool) {
        self.apply_action(ids, Action::Seen(seen));
    }

    pub fn set_flagged(&self, ids: Rc<[MessageId]>, flagged: bool) {
        self.apply_action(ids, Action::Flagged(flagged));
    }

    pub fn delete(&self, ids: Rc<[MessageId]>) {
        self.apply_action(ids, Action::Delete);
    }

    pub fn move_to(&self, ids: Rc<[MessageId]>, target: Folder) {
        if self.folders.read().contains(&target) && self.folder.read().as_ref() != Some(&target) {
            self.apply_action(ids, Action::Move(target.id));
        }
    }

    pub fn end_selection(&self) {
        self.checked.update_if_changes(Rc::default());
        self.selecting.update_if_changes(false);
    }

    pub fn toggle_checked(&self, id: MessageId) {
        if !self.selecting.read()
            || self.mutating.read()
            || !self.rows.read().iter().any(|row| row.id == id)
        {
            return;
        }
        let mut checked = self.checked.read();
        let ids = Rc::make_mut(&mut checked);
        if !ids.remove(&id) && ids.len() < self.selection_limit() {
            ids.insert(id);
        }
        self.checked.update(checked);
    }

    pub fn selection_limit(&self) -> usize {
        match self.source.read() {
            Some(Source::Online(reader)) => reader.max_set(),
            _ => usize::MAX,
        }
    }

    pub fn checked_ids(&self) -> Rc<[MessageId]> {
        let checked = self.checked.read();
        self.rows
            .read()
            .iter()
            .filter(|row| checked.contains(&row.id))
            .map(|row| row.id.clone())
            .collect()
    }

    pub fn archive_folder(&self) -> Option<Folder> {
        let current = self.folder.read()?;
        self.folders
            .read()
            .iter()
            .find(|folder| folder.archive && folder.id != current.id)
            .cloned()
    }

    pub fn can_archive_row(&self, id: &MessageId) -> bool {
        !self.selecting.read()
            && self.can_mutate()
            && self.archive_folder().is_some()
            && self.rows.read().iter().any(|row| &row.id == id)
    }

    pub fn archive_row(&self, id: MessageId) -> bool {
        if !self.can_archive_row(&id) {
            return false;
        }
        let Some(folder) = self.archive_folder() else {
            return false;
        };
        self.move_checked(Rc::from([id]), folder);
        true
    }

    pub fn mark_checked_read(&self) {
        self.apply_action_with(self.checked_ids(), Action::Seen(true), Some("Marked read"));
    }

    pub fn flag_checked(&self) {
        self.apply_action_with(self.checked_ids(), Action::Flagged(true), Some("Flagged"));
    }

    pub fn delete_checked(&self, ids: Rc<[MessageId]>) {
        self.apply_action_with(ids, Action::Delete, Some("Deleted"));
    }

    pub fn move_checked(&self, ids: Rc<[MessageId]>, target: Folder) {
        if self.folders.read().contains(&target) && self.folder.read().as_ref() != Some(&target) {
            self.apply_action_with(ids, Action::Move(target.id), Some("Moved"));
        }
    }

    pub fn undo_move(&self) {
        if self.suspended.read() || self.loading.read() || self.mutating.read() {
            return;
        }
        let Some(undo) = self.bulk_status.read().and_then(|status| status.undo) else {
            return;
        };
        match self.source.read() {
            Some(Source::Sample(store)) => {
                let mut store = store.borrow_mut();
                store
                    .get_mut(&undo.to.id)
                    .expect("sample destination")
                    .retain(|row| !undo.rows.iter().any(|(_, moved)| row.id == moved.id));
                undo.restore(store.get_mut(&undo.from).expect("sample source"));
                drop(store);
                let limit = self.rows.read().len() + undo.rows.len();
                self.show_sample(limit, self.visible_anchor());
                self.show_undone(&undo);
            }
            Some(Source::Online(reader)) => {
                let (already_there, moved): (Vec<_>, Vec<_>) = undo
                    .rows
                    .iter()
                    .partition(|(_, row)| row.mailbox_ids.contains(&undo.to.id));
                let ids = |rows: Vec<&(usize, Summary)>| {
                    rows.into_iter()
                        .filter_map(|(_, row)| match &row.id {
                            MessageId::Online(id) => Some(id.clone()),
                            MessageId::Sample(_) => None,
                        })
                        .collect()
                };
                self.send(
                    reader,
                    vec![
                        Change::AddToMailbox {
                            ids: ids(already_there),
                            to: undo.from.clone(),
                        },
                        Change::Move {
                            ids: ids(moved),
                            from: undo.to.id.clone(),
                            to: undo.from.clone(),
                        },
                    ],
                    self.rows.read(),
                    Rc::from([]),
                    Completion::Undo(undo),
                );
            }
            None => {}
        }
    }

    fn show_undone(&self, undo: &UndoMove) {
        self.publish_bulk_status(
            format!(
                "Move undone for {} {}",
                undo.rows.len(),
                message_count(undo.rows.len())
            ),
            None,
        );
    }

    fn publish_bulk_status(&self, text: String, undo: Option<UndoMove>) {
        self.bulk_status.update(Some(BulkStatus {
            revision: self.next_sequence(),
            text,
            undo,
        }));
    }

    fn apply_action(&self, ids: Rc<[MessageId]>, action: Action) {
        self.apply_action_with(ids, action, None);
    }

    fn apply_action_with(&self, ids: Rc<[MessageId]>, action: Action, bulk: Option<&str>) {
        let Some(folder) = self.folder.read() else {
            return;
        };
        let snapshot = self.rows.read();
        if !self.can_mutate()
            || ids.is_empty()
            || !ids
                .iter()
                .all(|id| snapshot.iter().any(|row| &row.id == id))
        {
            return;
        }
        self.bulk_status.update(None);
        self.clear_action_error();
        let mut completion = Completion::Single;
        if let Some(verb) = bulk {
            completion =
                Completion::Bulk(format!("{verb} {} {}", ids.len(), message_count(ids.len())));
            if let Action::Move(target) = &action {
                if let Some(to) = self
                    .folders
                    .read()
                    .iter()
                    .find(|folder| &folder.id == target)
                {
                    completion = Completion::Move(UndoMove {
                        from: folder.id.clone(),
                        to: to.clone(),
                        rows: snapshot
                            .iter()
                            .enumerate()
                            .filter(|(_, row)| ids.contains(&row.id))
                            .map(|(index, row)| (index, row.clone()))
                            .collect(),
                        generation: 0,
                    });
                }
            }
        }
        match self.source.read() {
            Some(Source::Online(reader)) => {
                let mut rows = snapshot.to_vec();
                let removed = action.apply(&mut rows, &ids);
                let change = action.change(folder.id, online_ids(&ids));
                self.set_rows(rows.into());
                self.send(
                    reader,
                    vec![change],
                    snapshot,
                    if removed.is_empty() {
                        Rc::from([])
                    } else {
                        ids
                    },
                    completion,
                );
            }
            Some(Source::Sample(store)) => {
                let anchor = self.visible_anchor();
                let mut store = store.borrow_mut();
                let rows = store.get_mut(&folder.id).expect("sample folder");
                let removed = action.apply(rows, &ids);
                let count = snapshot.len() - removed.len();
                if !removed.is_empty() && self.selected.read().is_some_and(|id| ids.contains(&id)) {
                    self.clear_selection();
                }
                if let Action::Move(target) = action {
                    store
                        .get_mut(&target)
                        .expect("sample destination")
                        .splice(..0, removed);
                }
                drop(store);
                self.show_sample(
                    if count == 0 {
                        fixtures::PAGE_SIZE
                    } else {
                        count
                    },
                    anchor,
                );
                self.complete(completion);
            }
            None => {}
        }
    }

    /// Records the optimistic patch that already happened and submits the
    /// matching `Email/set`.
    fn send(
        &self,
        reader: Reader,
        changes: Vec<Change>,
        snapshot: Rc<[Summary]>,
        removed: Rc<[MessageId]>,
        completion: Completion,
    ) {
        self.mutating.update_if_changes(true);
        self.action_error.update_if_changes(None);
        self.change_request.update(Some(ChangeRequest {
            id: self.next_sequence(),
            reader,
            changes,
            completion,
            snapshot,
            generation: self.rows_generation.get(),
            removed,
        }));
    }

    fn finish_change(&self, id: u64, result: Result<(), Error>) {
        if let Some(request) = self
            .change_request
            .read()
            .filter(|request| request.id == id)
        {
            self.change_request.update(None);
            self.mutating.update_if_changes(false);
            match result {
                Ok(()) => {
                    if self
                        .selected
                        .read()
                        .is_some_and(|selected| request.removed.contains(&selected))
                    {
                        self.clear_selection();
                    }
                    self.prune_checked(&self.rows.read());
                    self.complete(request.completion);
                }
                Err(error) => {
                    self.action_error.update(Some(error));
                    let stale = self.rows_generation.get() != request.generation;
                    if !stale {
                        self.set_rows(request.snapshot.clone());
                    }
                    // A multi-message Email/set can partially succeed.
                    if stale || !matches!(request.completion, Completion::Single) {
                        self.refresh();
                    }
                }
            }
        }
    }

    fn complete(&self, completion: Completion) {
        match completion {
            Completion::Single => {}
            Completion::Bulk(text) => {
                self.end_selection();
                self.publish_bulk_status(text, None);
            }
            Completion::Move(mut undo) => {
                self.end_selection();
                undo.generation = self.rows_generation.get();
                self.publish_bulk_status(
                    format!(
                        "Moved {} {} to {}",
                        undo.rows.len(),
                        message_count(undo.rows.len()),
                        undo.to.name
                    ),
                    Some(undo),
                );
            }
            Completion::Undo(undo) => {
                if undo.generation == self.rows_generation.get() {
                    let mut rows = self.rows.read().to_vec();
                    undo.restore(&mut rows);
                    self.replace(rows.into(), self.visible_anchor());
                } else {
                    self.refresh();
                }
                self.show_undone(&undo);
            }
        }
    }

    /// Publishes a row list and bumps its generation. Every writer of `rows`
    /// goes through here so failed changes can detect intervening updates.
    fn set_rows(&self, rows: Rc<[Summary]>) {
        self.rows_generation.set(self.rows_generation.get() + 1);
        self.rows.update(rows);
    }

    fn prune_checked(&self, rows: &[Summary]) {
        let mut checked = self.checked.read();
        if checked
            .iter()
            .any(|id| !rows.iter().any(|row| &row.id == id))
        {
            Rc::make_mut(&mut checked).retain(|id| rows.iter().any(|row| &row.id == id));
            self.checked.update(checked);
        }
    }

    fn load_detail(&self) {
        match (self.source.read(), self.selected.read()) {
            (Some(Source::Online(reader)), Some(MessageId::Online(message))) => {
                self.reading.update_if_changes(Reading::Loading);
                self.detail_request.update(Some(DetailRequest {
                    sequence: self.next_sequence(),
                    reader,
                    message,
                }));
            }
            (Some(Source::Sample(_)), Some(MessageId::Sample(id))) => {
                let body = match fixtures::body(id) {
                    fixtures::Body::Text(text) => Some(MessageBody {
                        text: text.into(),
                        truncated: false,
                        incomplete: false,
                    }),
                    fixtures::Body::Unavailable => None,
                    fixtures::Body::Removed => {
                        self.reading.update(Reading::Removed);
                        return;
                    }
                };
                if let Some(row) = self
                    .rows
                    .read()
                    .iter()
                    .find(|row| row.id == MessageId::Sample(id))
                {
                    self.reading.update(Reading::Ready(Rc::new(Detail {
                        subject: row.subject.clone(),
                        sender: row.sender.clone(),
                        recipients: "To Sample Reader".into(),
                        date: row.received_at.clone(),
                        body,
                    })));
                }
            }
            _ => self.reading.update_if_changes(Reading::Idle),
        }
    }

    fn finish_detail(&self, sequence: u64, result: Result<Option<Rc<Detail>>, Error>) {
        if self
            .detail_request
            .read()
            .is_some_and(|request| request.sequence == sequence)
        {
            self.detail_request.update(None);
            self.reading.update(match result {
                Ok(Some(detail)) => Reading::Ready(detail),
                Ok(None) => Reading::Removed,
                Err(error) => Reading::Failed(error),
            });
        }
    }

    pub fn open_sample(&self) {
        let folders = SampleFolder::ALL
            .into_iter()
            .map(|folder| Folder {
                id: folder.id().into(),
                name: folder.name().into(),
                inbox: folder == SampleFolder::Inbox,
                archive: folder == SampleFolder::Archive,
            })
            .collect();
        self.open(
            Source::Sample(Rc::new(std::cell::RefCell::new(fixtures::mailbox()))),
            folders,
        );
    }

    pub fn open_online(&self, reader: Reader, folders: Vec<Folder>) {
        self.open(Source::Online(reader), folders);
    }

    fn open(&self, source: Source, folders: Vec<Folder>) {
        self.reset();
        let initial = folders
            .iter()
            .find(|folder| folder.inbox)
            .or_else(|| folders.first())
            .cloned();
        self.is_sample.update(matches!(source, Source::Sample(_)));
        self.source.update(Some(source));
        self.folders.update(folders);
        if let Some(folder) = initial {
            self.choose_folder(folder);
        }
    }

    pub fn choose_folder(&self, folder: Folder) {
        if self.suspended.read()
            || self.mutating.read()
            || self.folder.read().as_ref() == Some(&folder)
        {
            return;
        }
        self.reset_page();
        self.folder.update(Some(folder));
        self.clear_selection();
        self.scroll.scroll_to(0, ScrollAlign::Start, false);
        self.refresh();
    }

    pub fn refresh(&self) {
        if self.suspended.read() {
            return;
        }
        let rows = self.rows.read();
        let anchor = self.visible_anchor();
        match self.source.read() {
            Some(Source::Sample(_)) => {
                self.show_sample(rows.len().max(fixtures::PAGE_SIZE), anchor)
            }
            Some(Source::Online(reader)) => {
                if self.reading.read() == Reading::Loading {
                    self.load_detail();
                }
                self.fetch(reader, None, anchor);
            }
            None => {}
        }
    }

    fn visible_anchor(&self) -> Option<MessageId> {
        let visible = self.scroll.visible_range().read();
        self.search
            .results
            .read()
            .get(visible.start)
            .filter(|_| !visible.is_empty())
            .map(|row| row.id.clone())
    }

    pub fn load_more(&self) {
        if self.suspended.read()
            || self.mutating.read()
            || self.loading.read()
            || !self.has_more.read()
        {
            return;
        }
        match self.source.read() {
            Some(Source::Sample(_)) => {
                self.show_sample(self.rows.read().len() + fixtures::PAGE_SIZE, None)
            }
            Some(Source::Online(reader)) => {
                if let Some(cursor) = self.cursor.read() {
                    self.fetch(reader, Some(cursor), None);
                }
            }
            None => {}
        }
    }

    fn show_sample(&self, limit: usize, anchor: Option<MessageId>) {
        let (Some(Source::Sample(store)), Some(folder)) = (self.source.read(), self.folder.read())
        else {
            return;
        };
        let store = store.borrow();
        let rows = &store[&folder.id];
        self.replace(rows.iter().take(limit).cloned().collect(), anchor);
        self.has_more.update_if_changes(rows.len() > limit);
    }

    fn next_sequence(&self) -> u64 {
        let id = self.sequence.get() + 1;
        self.sequence.set(id);
        id
    }

    fn fetch(&self, reader: Reader, cursor: Option<Cursor>, anchor: Option<MessageId>) {
        let Some(folder) = self.folder.read() else {
            return;
        };
        let id = self.next_sequence();
        self.loading.update_if_changes(true);
        self.error.update_if_changes(None);
        self.request.update(Some(Request {
            id,
            reader,
            folder: folder.id,
            cursor,
            anchor,
        }));
    }

    fn finish_page(&self, id: u64, result: Result<Page, Error>) {
        if let Some(request) = self.request.read().filter(|request| request.id == id) {
            self.request.update(None);
            self.loading.update_if_changes(false);
            self.apply_page(request, result);
        }
    }

    fn apply_page(&self, request: Request, result: Result<Page, Error>) {
        let append = request.cursor.is_some();
        let mut seen = if append {
            self.queried.read()
        } else {
            Rc::default()
        };
        let page = match result {
            Ok(page) if !page.queried_ids.iter().any(|id| seen.contains(id)) => page,
            Ok(_) | Err(Error::StalePage) => {
                self.cursor.update(None);
                self.has_more.update_if_changes(false);
                self.error.update(Some(Error::StalePage));
                return;
            }
            Err(error) => {
                if !append {
                    self.cursor.update(None);
                    self.has_more.update_if_changes(false);
                }
                self.error.update(Some(error));
                return;
            }
        };
        Rc::make_mut(&mut seen).extend(page.queried_ids);
        self.queried.update(seen);
        if append {
            let rows = self.rows.read();
            self.set_rows(rows.iter().cloned().chain(page.rows).collect::<Rc<[_]>>());
        } else {
            self.replace(page.rows.into(), request.anchor);
        }
        self.has_more.update_if_changes(page.next.is_some());
        self.cursor.update(page.next);
    }

    fn replace(&self, rows: Rc<[Summary]>, anchor: Option<MessageId>) {
        let index = anchor.and_then(|id| {
            self.search
                .apply(rows.clone())
                .iter()
                .position(|row| row.id == id)
        });
        let visible = self.scroll.visible_range().read();
        self.prune_checked(&rows);
        self.set_rows(rows);
        if let Some(index) = index.filter(|&index| index != visible.start) {
            self.scroll.scroll_to(index, ScrollAlign::Start, false);
        }
    }

    fn reset_page(&self) {
        self.end_selection();
        self.bulk_status.update(None);
        self.dialogs.reset();
        self.search.dismiss();
        self.request.update(None);
        self.loading.update_if_changes(false);
        self.error.update_if_changes(None);
        self.set_rows(Rc::from([]));
        self.has_more.update_if_changes(false);
        self.cursor.update(None);
        self.queried.update(Rc::default());
    }

    pub fn suspend(&self, suspended: bool) {
        self.suspended.update_if_changes(suspended);
        if suspended {
            self.request.update(None);
            self.detail_request.update(None);
            self.loading.update_if_changes(false);
        } else if self.reading.read() == Reading::Loading && self.detail_request.read().is_none() {
            self.load_detail();
        }
    }

    pub fn reset(&self) {
        self.clear_selection();
        self.suspended.update_if_changes(false);
        self.source.update(None);
        self.folders.update(Rc::from([]));
        self.folder.update(None);
        self.change_request.update(None);
        self.mutating.update_if_changes(false);
        self.action_error.update_if_changes(None);
        self.reset_page();
        self.scroll.scroll_to(0, ScrollAlign::Start, false);
    }
}

fn message_count(count: usize) -> &'static str {
    if count == 1 { "message" } else { "messages" }
}

/// The JMAP message ids among `ids`; the sample mailbox keeps local ids.
fn online_ids(ids: &[MessageId]) -> Vec<String> {
    ids.iter()
        .filter_map(|id| match id {
            MessageId::Online(id) => Some(id.clone()),
            MessageId::Sample(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::core::ReactiveScope;

    #[test]
    fn sample_refresh_keeps_loaded_pages_and_selection_until_folder_changes() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        mail.load_more();
        let rows = mail.rows.read();
        let selected = rows[16].id.clone();
        assert!(mail.select(selected.clone()));
        mail.refresh();
        assert_eq!(mail.rows.read(), rows);
        assert_eq!(mail.selected.read(), Some(selected));
        mail.choose_folder(mail.folders.read()[2].clone());
        assert!(mail.rows.read().is_empty());
        assert!(!mail.has_more.read());
        assert_eq!(mail.selected.read(), None);
        mail.reset();
        assert!(mail.folder.read().is_none());
    }

    #[test]
    fn detail_requests_are_scoped_to_selection_refresh_and_connection() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        let inbox = Folder {
            id: "inbox".into(),
            name: "Inbox".into(),
            inbox: true,
            archive: false,
        };
        let archive = Folder {
            id: "archive".into(),
            name: "Archive".into(),
            inbox: false,
            archive: false,
        };
        mail.open_online(Reader::fixture(), vec![inbox, archive.clone()]);

        mail.select(MessageId::Online("first".into()));
        let first = mail.detail_request.read().unwrap().sequence;
        mail.select(MessageId::Online("second".into()));
        let second = mail.detail_request.read().unwrap().sequence;
        mail.finish_detail(first, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);

        mail.refresh();
        let refreshed = mail.detail_request.read().unwrap().sequence;
        mail.finish_detail(second, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);
        mail.finish_detail(refreshed, Err(Error::Network));
        assert_eq!(mail.reading.read(), Reading::Failed(Error::Network));

        mail.retry_detail();
        let retry = mail.detail_request.read().unwrap().sequence;
        mail.suspend(true);
        mail.finish_detail(retry, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);
        mail.suspend(false);
        let resumed = mail.detail_request.read().unwrap().sequence;
        assert_ne!(retry, resumed);
        mail.choose_folder(archive);
        mail.finish_detail(resumed, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Idle);

        mail.select(MessageId::Online("third".into()));
        let disconnected = mail.detail_request.read().unwrap().sequence;
        mail.reset();
        mail.finish_detail(disconnected, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Idle);
    }

    #[test]
    fn online_pages_cannot_complete_into_a_new_folder_refresh_or_disconnected_view() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        let folder = |id: &str, inbox| Folder {
            id: id.into(),
            name: id.into(),
            inbox,
            archive: false,
        };
        let inbox = folder("inbox", true);
        let archive = folder("archive", false);
        mail.open_online(Reader::fixture(), vec![archive.clone(), inbox]);
        let initial = mail.request.read().unwrap();

        mail.choose_folder(archive);
        let changed = mail.request.read().unwrap();
        mail.finish_page(initial.id, Err(Error::Network));
        assert_eq!(mail.request.read().unwrap().id, changed.id);
        assert!(mail.loading.read());
        assert_eq!(mail.error.read(), None);

        mail.refresh();
        let refreshed = mail.request.read().unwrap();
        mail.finish_page(changed.id, Err(Error::StalePage));
        assert_eq!(mail.request.read().unwrap().id, refreshed.id);
        mail.finish_page(refreshed.id, Err(Error::Network));
        assert!(!mail.loading.read());
        assert_eq!(mail.error.read(), Some(Error::Network));

        mail.refresh();
        let disconnected = mail.request.read().unwrap();
        mail.reset();
        mail.finish_page(disconnected.id, Err(Error::Network));
        assert!(mail.rows.read().is_empty());
        assert_eq!(mail.error.read(), None);
    }

    fn summary(id: &str, unread: bool) -> Summary {
        Summary {
            id: MessageId::Online(id.into()),
            sender: format!("Sender {id}"),
            subject: format!("Subject {id}"),
            received_at: "2026-12-10T09:00:00Z".into(),
            preview: format!("Preview {id}"),
            unread,
            flagged: false,
            has_attachment: false,
            mailbox_ids: Vec::new(),
        }
    }

    /// An online mailbox whose inbox page is already loaded with `rows`.
    fn open_inbox(scope: &ReactiveScope, rows: Vec<Summary>) -> Mail {
        let mail = Mail::new(&SetupContext::new_root(scope));
        mail.open_online(
            Reader::fixture(),
            vec![Folder {
                id: "inbox".into(),
                name: "Inbox".into(),
                inbox: true,
                archive: false,
            }],
        );
        let request = mail.request.read().unwrap().id;
        let queried_ids: Vec<_> = rows
            .iter()
            .filter_map(|row| match &row.id {
                MessageId::Online(id) => Some(id.clone()),
                MessageId::Sample(_) => None,
            })
            .collect();
        mail.finish_page(
            request,
            Ok(Page {
                rows,
                queried_ids,
                next: None,
            }),
        );
        mail
    }

    #[test]
    fn sample_bulk_archive_undo_restores_the_original_order() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        mail.load_more();
        let initial = mail.rows.read();
        mail.selecting.update(true);
        mail.toggle_checked(initial[4].id.clone());
        mail.toggle_checked(initial[16].id.clone());
        mail.refresh();
        let ids = mail.checked_ids();
        assert_eq!(&*ids, &[initial[4].id.clone(), initial[16].id.clone()]);
        mail.move_checked(ids.clone(), mail.archive_folder().unwrap());
        assert!(mail.rows.read().iter().all(|row| !ids.contains(&row.id)));
        assert!(!mail.selecting.read());
        assert!(mail.bulk_status.read().unwrap().can_undo());

        mail.undo_move();
        assert_eq!(mail.rows.read(), initial);
        assert!(!mail.bulk_status.read().unwrap().can_undo());
        mail.choose_folder(mail.archive_folder().unwrap());
        assert!(mail.rows.read().iter().all(|row| !ids.contains(&row.id)));
        assert!(mail.bulk_status.read().is_none());
    }

    #[test]
    fn sample_row_archive_respects_selection_mode_and_can_be_undone() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        let initial = mail.rows.read();
        let id = initial[0].id.clone();

        mail.selecting.update(true);
        assert!(!mail.archive_row(id.clone()));
        assert_eq!(mail.rows.read(), initial);
        mail.end_selection();

        assert!(mail.archive_row(id.clone()));
        assert!(!mail.archive_row(id));
        assert_eq!(
            mail.bulk_status.read().unwrap().text,
            "Moved 1 message to Archive"
        );
        assert!(mail.bulk_status.read().unwrap().can_undo());

        mail.undo_move();
        assert_eq!(mail.rows.read(), initial);
        assert_eq!(
            mail.bulk_status.read().unwrap().text,
            "Move undone for 1 message"
        );
    }

    #[test]
    fn successive_archives_publish_distinct_status_revisions() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();

        assert!(mail.archive_row(mail.rows.read()[0].id.clone()));
        let first = mail.bulk_status.read().unwrap();
        assert!(mail.archive_row(mail.rows.read()[0].id.clone()));
        let second = mail.bulk_status.read().unwrap();

        assert_eq!(first.text, second.text);
        assert!(first.revision < second.revision);
    }

    #[test]
    fn online_bulk_move_undo_preserves_existing_destination_membership() {
        let scope = ReactiveScope::new();
        let mut first = summary("m1", true);
        first.mailbox_ids.push("archive".into());
        let initial = vec![first, summary("m2", false)];
        let mail = open_inbox(&scope, initial.clone());
        let archive = Folder {
            id: "archive".into(),
            name: "Archive".into(),
            inbox: false,
            archive: true,
        };
        mail.folders
            .update(vec![mail.folder.read().unwrap(), archive.clone()]);
        mail.selecting.update(true);
        for row in &initial {
            mail.toggle_checked(row.id.clone());
        }
        mail.move_checked(mail.checked_ids(), archive);
        assert!(mail.rows.read().is_empty());
        assert!(mail.bulk_status.read().is_none());
        mail.finish_change(mail.change_request.read().unwrap().id, Ok(()));
        mail.undo_move();

        let undo = mail.change_request.read().unwrap();
        assert_eq!(
            undo.changes,
            vec![
                Change::AddToMailbox {
                    ids: vec!["m1".into()],
                    to: "inbox".into()
                },
                Change::Move {
                    ids: vec!["m2".into()],
                    from: "archive".into(),
                    to: "inbox".into(),
                },
            ]
        );
        mail.finish_change(undo.id, Ok(()));
        assert_eq!(&*mail.rows.read(), initial.as_slice());
    }

    #[test]
    fn rejected_online_bulk_action_refreshes_after_rolling_back() {
        let scope = ReactiveScope::new();
        let mail = open_inbox(&scope, vec![summary("m1", true), summary("m2", true)]);
        let initial = mail.rows.read();
        mail.selecting.update(true);
        for row in initial.iter() {
            mail.toggle_checked(row.id.clone());
        }
        mail.mark_checked_read();
        assert!(mail.rows.read().iter().all(|row| !row.unread));
        mail.finish_change(mail.change_request.read().unwrap().id, Err(Error::Action));
        assert_eq!(mail.rows.read(), initial);
        assert_eq!(mail.checked_ids().len(), 2);
        assert!(mail.request.read().is_some());
        assert!(mail.bulk_status.read().is_none());
    }

    #[test]
    fn keyword_changes_apply_optimistically_serialize_and_roll_back() {
        let scope = ReactiveScope::new();
        let mail = open_inbox(&scope, vec![summary("m1", true), summary("m2", false)]);

        mail.mark_seen(Rc::from([MessageId::Online("m1".into())]), true);
        assert!(!mail.rows.read()[0].unread);
        assert!(mail.mutating.read());
        let pending = mail.change_request.read().unwrap().clone();
        assert_eq!(
            pending.changes[0],
            Change::Keywords {
                ids: vec!["m1".into()],
                seen: Some(true),
                flagged: None,
            }
        );

        // A second change cannot overlap the first.
        mail.set_flagged(Rc::from([MessageId::Online("m2".into())]), true);
        assert!(!mail.rows.read()[1].flagged);

        mail.finish_change(pending.id, Ok(()));
        assert!(!mail.mutating.read());
        assert_eq!(mail.action_error.read(), None);

        mail.set_flagged(Rc::from([MessageId::Online("m2".into())]), true);
        assert!(mail.rows.read()[1].flagged);
        let flagged = mail.change_request.read().unwrap().clone();
        assert_eq!(
            flagged.changes[0],
            Change::Keywords {
                ids: vec!["m2".into()],
                seen: None,
                flagged: Some(true),
            }
        );
        mail.finish_change(flagged.id, Err(Error::Action));
        assert_eq!(mail.action_error.read(), Some(Error::Action));
        assert!(!mail.rows.read()[1].flagged);
    }

    #[test]
    fn delete_drops_rows_and_clears_a_removed_selection() {
        let scope = ReactiveScope::new();
        let mail = open_inbox(&scope, vec![summary("m1", true), summary("m2", false)]);
        mail.select(MessageId::Online("m1".into()));

        mail.delete(Rc::from([MessageId::Online("m1".into())]));
        assert_eq!(mail.rows.read().len(), 1);
        assert_eq!(mail.selected.read(), Some(MessageId::Online("m1".into())));
        let pending = mail.change_request.read().unwrap().clone();
        assert_eq!(
            pending.changes[0],
            Change::Destroy {
                ids: vec!["m1".into()]
            }
        );
        mail.finish_change(pending.id, Ok(()));
        assert_eq!(mail.selected.read(), None);
        assert_eq!(mail.reading.read(), Reading::Idle);

        // A rejected delete puts the row back and surfaces the error. Only
        // m2 remains, so dropping it leaves none until the rollback.
        mail.delete(Rc::from([MessageId::Online("m2".into())]));
        assert!(mail.rows.read().is_empty());
        let failed = mail.change_request.read().unwrap().clone();
        mail.finish_change(failed.id, Err(Error::Network));
        assert_eq!(mail.rows.read().len(), 1);
        assert_eq!(mail.action_error.read(), Some(Error::Network));
    }

    #[test]
    fn move_leaves_the_folder_and_rejects_same_folder_moves() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_online(
            Reader::fixture(),
            vec![
                Folder {
                    id: "inbox".into(),
                    name: "Inbox".into(),
                    inbox: true,
                    archive: false,
                },
                Folder {
                    id: "archive".into(),
                    name: "Archive".into(),
                    inbox: false,
                    archive: false,
                },
            ],
        );
        let request = mail.request.read().unwrap().id;
        mail.finish_page(
            request,
            Ok(Page {
                rows: vec![summary("m1", true), summary("m2", false)],
                queried_ids: vec!["m1".into(), "m2".into()],
                next: None,
            }),
        );

        let archive = mail.folders.read()[1].clone();
        mail.move_to(Rc::from([MessageId::Online("m1".into())]), archive.clone());
        assert_eq!(mail.rows.read().len(), 1);
        let pending = mail.change_request.read().unwrap().clone();
        assert_eq!(
            pending.changes[0],
            Change::Move {
                ids: vec!["m1".into()],
                from: "inbox".into(),
                to: "archive".into(),
            }
        );
        mail.finish_change(pending.id, Ok(()));

        // Moving inside the folder being viewed changes nothing.
        mail.move_to(
            Rc::from([MessageId::Online("m2".into())]),
            mail.folder.read().unwrap(),
        );
        assert!(mail.change_request.read().is_none());
        assert_eq!(mail.rows.read().len(), 1);
    }

    #[test]
    fn sample_changes_stay_local_without_a_server_round_trip() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        let count = mail.rows.read().len();
        assert_eq!(count, 12);
        assert!(mail.rows.read()[0].unread);

        let first = mail.rows.read()[0].id.clone();
        mail.mark_seen(Rc::from([first.clone()]), true);
        assert!(!mail.rows.read()[0].unread);
        assert!(mail.change_request.read().is_none());
        assert!(!mail.mutating.read());

        mail.delete(Rc::from([first]));
        assert_eq!(mail.rows.read().len(), count - 1);
        assert!(mail.change_request.read().is_none());
    }

    #[test]
    fn a_failed_change_does_not_clobber_rows_that_moved_on() {
        let scope = ReactiveScope::new();
        let mail = open_inbox(&scope, vec![summary("m1", true), summary("m2", false)]);
        mail.mark_seen(Rc::from([MessageId::Online("m1".into())]), true);
        let pending = mail.change_request.read().unwrap().clone();

        // The folder refreshes with different rows while the change flies.
        mail.refresh();
        let refreshed = mail.request.read().unwrap().id;
        mail.finish_page(
            refreshed,
            Ok(Page {
                rows: vec![summary("m9", true)],
                queried_ids: vec!["m9".into()],
                next: None,
            }),
        );

        mail.finish_change(pending.id, Err(Error::Action));
        // The stale snapshot is not restored; the folder is re-read instead.
        assert_eq!(mail.rows.read().len(), 1);
        assert_eq!(mail.action_error.read(), Some(Error::Action));
        assert!(mail.request.read().is_some());
    }

    #[test]
    fn search_combines_with_filters_and_tracks_changes_and_new_pages() {
        use crate::filter::Filter;
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        let results = || {
            scope.tick(&mut std::task::Context::from_waker(std::task::Waker::noop()));
            mail.search.results.read()
        };
        mail.open_sample();
        assert_eq!(results().len(), 12);
        mail.search.editor.set_text("  MaRa ");
        assert_eq!(results().len(), 2);
        mail.search.filter.update(Filter::Unread);
        let id = results()[0].id.clone();
        mail.select(id.clone());
        mail.mark_seen(Rc::from([id.clone()]), true);
        assert_eq!(results().len(), 1);
        assert_eq!(mail.selected.read(), Some(id));
        mail.load_more();
        assert_eq!(results().len(), 3);
        mail.search.editor.set_text("thermos");
        assert_eq!(results().len(), 3);
        mail.search.filter.update(Filter::Attachments);
        assert!(results().is_empty());
        mail.search.editor.set_text("journal");
        assert_eq!(results().len(), 2);
        mail.search.filter.update(Filter::Flagged);
        assert_eq!(results().len(), 1);
        mail.choose_folder(mail.folders.read()[1].clone());
        assert!(!mail.search.active());
        assert_eq!(results().len(), 6);
    }

    #[test]
    fn sample_move_preserves_content_and_delete_survives_paging() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        let folders = mail.folders.read();
        let id = mail.rows.read()[0].id.clone();
        let ids = Rc::from([id.clone()]);
        mail.select(id.clone());
        let reading = mail.reading.read();
        mail.set_flagged(Rc::clone(&ids), true);
        mail.move_to(Rc::clone(&ids), folders[1].clone());
        assert!(mail.selected.read().is_none());
        mail.load_more();
        mail.refresh();
        mail.load_more();
        let unique: HashSet<_> = mail.rows.read().iter().map(|row| row.id.clone()).collect();
        assert_eq!(unique.len(), 31);
        assert!(!unique.contains(&id));
        mail.choose_folder(folders[1].clone());
        assert_eq!(mail.rows.read()[0].id, id);
        assert!(mail.rows.read()[0].flagged);
        mail.select(id.clone());
        assert_eq!(mail.reading.read(), reading);
        mail.delete(ids);
        mail.refresh();
        assert_eq!(mail.rows.read().len(), 6);
        assert!(mail.selected.read().is_none());
        mail.open_sample();
        assert_eq!(mail.rows.read()[0].id, id);
    }

    #[test]
    fn search_chrome_retains_query_and_scroll_across_selection_and_clears_on_escape() {
        use crate::filter::Filter;
        use kale::testing::{MockLabel, MockList, MockPlatform, TestHarness};
        use kale::widgets::NavigationStack as GenericNavStack;
        use std::cell::RefCell;

        #[derive(Clone, Copy)]
        enum TestRoute {
            Messages,
            Reader,
        }

        let mail_slot = Rc::new(RefCell::new(None::<Mail>));
        let nav_slot = Rc::new(RefCell::new(None::<NavStack<TestRoute>>));
        let mail_init = mail_slot.clone();
        let nav_init = nav_slot.clone();

        let harness = TestHarness::new(move |ctx| {
            let mail = Mail::new(ctx);
            mail.open_sample();
            mail.load_more();
            *mail_init.borrow_mut() = Some(mail.clone());

            let nav = NavStack::new(ctx, TestRoute::Messages);
            *nav_init.borrow_mut() = Some(nav.clone());

            let nav_for_shortcuts = nav.clone();
            crate::register_search_shortcuts(ctx, &mail, move || {
                !nav_for_shortcuts.can_pop().read()
            });

            ctx.child(
                GenericNavStack::<MockPlatform, _>::new(nav.clone(), move |route| match *route {
                    TestRoute::Messages => {
                        let results = mail.search.results.clone();
                        let scroll = mail.scroll.clone();
                        Box::new(
                            MockList::new(results, |item: ReadStoredSignal<Summary>| {
                                MockLabel::new(move || item.read().subject)
                            })
                            .state(scroll),
                        )
                    }
                    TestRoute::Reader => {
                        let selected = mail.selected();
                        Box::new(MockLabel::new(move || {
                            selected
                                .read()
                                .map(|id| format!("{id:?}"))
                                .unwrap_or_default()
                        }))
                    }
                })
                .route_options(|route| match route {
                    TestRoute::Messages => NavRouteOptions::new("Inbox"),
                    TestRoute::Reader => NavRouteOptions::new("Message"),
                }),
            );
        });

        let mail = mail_slot.borrow().clone().unwrap();
        let nav = nav_slot.borrow().clone().unwrap();

        // Open compact search chrome via Primary+K and filter to unread messages containing "a".
        assert!(!mail.search.is_open());
        assert!(harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        mail.search.editor.set_text("a");
        mail.search.filter.update(Filter::Unread);
        harness.tick();
        assert!(mail.search.is_open());
        let matched = mail.search.results.read();
        assert!(matched.len() >= 3);

        // Submit blurs without losing query or closing search chrome.
        mail.search.submit();
        harness.tick();
        assert!(mail.search.is_open());
        assert_eq!(mail.search.editor.text(), "a");

        // Scroll mounted list to index 2 and verify first_visible settled at 2.
        mail.scroll.scroll_to(2, ScrollAlign::Start, false);
        harness.tick();
        assert_eq!(mail.scroll.first_visible().read(), 2);

        // Open a message on Route::Reader.
        let picked = matched[2].id.clone();
        assert!(mail.select(picked));
        nav.push(TestRoute::Reader);
        harness.tick();

        // Compact search shortcuts must NOT fire while Reader is on top.
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert!(!harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Char('/'))));
        assert!(mail.search.is_open());
        assert_eq!(mail.search.editor.text(), "a");
        assert_eq!(mail.search.filter.read(), Filter::Unread);

        // Pop Back to Route::Messages (unmounts Reader, reveals/retains Messages list).
        assert!(harness.press_back());
        mail.clear_selection();
        harness.tick();

        // Search chrome, query, filter, AND mounted list scroll position survive Back.
        assert!(mail.search.is_open());
        assert_eq!(mail.search.editor.text(), "a");
        assert_eq!(mail.search.filter.read(), Filter::Unread);
        assert_eq!(mail.search.results.read().len(), matched.len());
        assert_eq!(mail.scroll.first_visible().read(), 2);

        // Also verify full list remount (as happens across compact/wide or NavigationStack remounts)
        // restores first_visible == 2 without resetting to row 0.
        assert_eq!(mail.scroll.visible_range().read().start, 2);

        // Once back on Messages, first Escape clears query & filter; second Escape closes chrome.
        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert!(!mail.search.active());
        assert_eq!(mail.search.editor.text(), "");
        assert!(mail.search.is_open());

        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert!(!mail.search.is_open());
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
    }
}
