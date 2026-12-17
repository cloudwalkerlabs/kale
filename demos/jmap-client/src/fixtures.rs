use std::rc::Rc;

use jiff::ToSpan;

use super::{MessageId, Summary};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SampleFolder {
    #[default]
    Inbox,
    Archive,
    Drafts,
}

impl SampleFolder {
    pub const ALL: [Self; 3] = [Self::Inbox, Self::Archive, Self::Drafts];

    pub fn name(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Archive => "Archive",
            Self::Drafts => "Drafts",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Archive => "archive",
            Self::Drafts => "drafts",
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Inbox => 32,
            Self::Archive => 6,
            Self::Drafts => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SampleId {
    folder: SampleFolder,
    index: usize,
}

pub enum Body {
    Text(&'static str),
    Unavailable,
    Removed,
}

pub const PAGE_SIZE: usize = 12;

const NOTES: [(&str, &str, &str, &str); 6] = [
    (
        "Mara Chen",
        "Saturday at the tide pools",
        "Low tide is at 9:40. I'll bring the field guide and a thermos.",
        "Hi there,\n\nLow tide is at 9:40 this Saturday. Meet me by the blue gate at North Point a little before nine. I'll bring the field guide and a thermos.\n\nThe lower path can get slippery, so pack shoes with a good grip. We can take the upper trail back if the tide comes in early.\n\nAfterward, let's stop at the bakery on Bay Street. They've started making those apricot buns again.\n\nSee you Saturday,\nMara",
    ),
    (
        "Rowan Ellis",
        "Proofs for the field journal",
        "The revised cover and index pages are ready for another look.",
        "The revised cover and index pages are ready for another look. Please check the species names on the inside cover before we send the journal to print.",
    ),
    (
        "Nina Ortiz",
        "June volunteer roster",
        "There are still openings on the Thursday evening walk.",
        "There are still openings on the Thursday evening walk. Let me know if you can take a shift at the welcome desk.",
    ),
    (
        "Caleb Moss",
        "Borrowing the trail maps",
        "Could I pick up the annotated maps on my way through town?",
        "Could I pick up the annotated maps on my way through town? I'll return them before next week's planning meeting.",
    ),
    (
        "Amira Patel",
        "Bird count follow-up",
        "I've collected the morning tally sheets.",
        "",
    ),
    (
        "Piper Shaw",
        "Community garden notes",
        "A quick update on the planting schedule.",
        "",
    ),
];

/// Minutes between the sample inbox's newest message and "now". Each later
/// row is 431 minutes older, so the first pages mix today, yesterday, and
/// this week, and the archive sits three weeks back.
const FIRST_ROW_MINUTES_AGO: u64 = 37;
const ROW_STEP_MINUTES: u64 = 431;

pub fn page(folder: SampleFolder, offset: usize) -> (Rc<[Summary]>, bool) {
    let end = offset.saturating_add(PAGE_SIZE).min(folder.len());
    let rows = (offset..end)
        .map(move |index| {
            let (sender, subject, preview, _) = NOTES[index % NOTES.len()];
            let minutes_ago = FIRST_ROW_MINUTES_AGO + index as u64 * ROW_STEP_MINUTES;
            let minutes_ago = if folder == SampleFolder::Archive {
                minutes_ago + 3 * 7 * 24 * 60
            } else {
                minutes_ago
            };
            let received_at = (jiff::Timestamp::now() - (minutes_ago as i64).minutes())
                .strftime("%Y-%m-%dT%H:%M:%SZ")
                .to_string();
            Summary {
                id: MessageId::Sample(SampleId { folder, index }),
                sender: sender.into(),
                subject: subject.into(),
                received_at,
                preview: preview.into(),
                unread: index % 4 != 3,
                flagged: index % 5 == 2,
                has_attachment: index % 4 == 1,
                mailbox_ids: Vec::new(),
            }
        })
        .collect();
    (rows, end < folder.len())
}

/// A fresh, mutable copy of the small fixture for each sample session.
pub fn mailbox() -> std::collections::HashMap<String, Vec<Summary>> {
    SampleFolder::ALL
        .into_iter()
        .map(|folder| {
            let mut rows = Vec::new();
            while rows.len() < folder.len() {
                rows.extend_from_slice(&page(folder, rows.len()).0);
            }
            (folder.id().to_owned(), rows)
        })
        .collect()
}

pub fn body(id: SampleId) -> Body {
    match id.index % NOTES.len() {
        4 => Body::Unavailable,
        5 => Body::Removed,
        index => Body::Text(NOTES[index].3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_pages_have_stable_unique_ids_and_a_short_tail() {
        let (first, more) = page(SampleFolder::Inbox, 0);
        assert!(more);
        let (second, more) = page(SampleFolder::Inbox, first.len());
        assert!(more);
        let (last, more) = page(SampleFolder::Inbox, first.len() + second.len());
        assert!(!more);
        assert_eq!(last.len(), 8);
        for (index, row) in first
            .iter()
            .chain(second.iter())
            .chain(last.iter())
            .enumerate()
        {
            assert_eq!(
                row.id,
                MessageId::Sample(SampleId {
                    folder: SampleFolder::Inbox,
                    index
                })
            );
        }
        assert_eq!(page(SampleFolder::Inbox, 0).0[0].id, first[0].id);
        assert_ne!(page(SampleFolder::Archive, 0).0[0].id, first[0].id);
        assert!(page(SampleFolder::Drafts, 0).0.is_empty());
    }

    #[test]
    fn sample_rows_carry_deterministic_read_flag_and_attachment_state() {
        let (rows, _) = page(SampleFolder::Inbox, 0);
        assert!(rows[0].unread && !rows[0].flagged && !rows[0].has_attachment);
        assert!(rows[1].unread && rows[1].has_attachment);
        assert!(rows[2].unread && rows[2].flagged);
        assert!(!rows[3].unread);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.unread, index % 4 != 3);
            assert_eq!(row.flagged, index % 5 == 2);
            assert_eq!(row.has_attachment, index % 4 == 1);
        }
    }

    #[test]
    fn sample_dates_are_real_timestamps_spread_over_days() {
        let (rows, _) = page(SampleFolder::Inbox, 0);
        for row in rows.iter() {
            row.received_at.parse::<jiff::Timestamp>().unwrap();
        }
        // Newest first, and the archive sits well behind the whole inbox page.
        for pair in rows.windows(2) {
            assert!(pair[0].received_at > pair[1].received_at);
        }
        let (archive, _) = page(SampleFolder::Archive, 0);
        assert!(archive[0].received_at < rows[rows.len() - 1].received_at);
    }
}
