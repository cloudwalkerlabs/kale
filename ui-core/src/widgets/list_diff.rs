//! Diff algorithm for comparing two [`ListData`] instances using a [`ListComparator`].
//!
//! Inspired by Android's [DiffUtil](https://developer.android.com/reference/androidx/recyclerview/widget/DiffUtil).
//!
//! The algorithm has two phases:
//!
//! 1. **Myers diff** — finds the longest common subsequence using [`ListComparator::is_same_item`]
//!    as the identity predicate. Items matched in the LCS are *keeps*; the rest become raw
//!    removes / inserts.
//! 2. **Move detection** — pairs each raw remove with a raw insert that shares identity (greedy,
//!    first-match). A matched pair becomes [`DiffOp::Move`]; the remainder are grouped into
//!    batched [`DiffOp::Remove`] / [`DiffOp::Insert`] operations.
//!
//! [`ListComparator::are_content_the_same`] is used on every matched pair (keep *or* move) to
//! decide whether to emit a [`DiffOp::Change`] or set [`DiffOp::Move::changed`].

use super::list::{ListComparator, ListData};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// A single operation produced by [`diff`].
#[derive(Debug, Clone, PartialEq)]
pub enum DiffOp {
    /// `count` new items were inserted starting at `index` in the **new** list.
    Insert { index: usize, count: usize },
    /// `count` old items were removed starting at `index` in the **old** list.
    Remove { index: usize, count: usize },
    /// An item moved from `old_index` to `new_index`.
    ///
    /// `changed` is `true` when [`ListComparator::are_content_the_same`] returns `false`
    /// for the pair, meaning the item also needs a content update.
    Move {
        old_index: usize,
        new_index: usize,
        changed: bool,
    },
    /// An item stayed at the same relative position but its content changed.
    ///
    /// [`ListComparator::is_same_item`] returned `true` for the pair while
    /// [`ListComparator::are_content_the_same`] returned `false`.
    Change { old_index: usize, new_index: usize },
}

/// The result of [`diff`].
pub struct DiffResult {
    pub ops: Vec<DiffOp>,
}

impl DiffResult {
    /// For each item of the new list (of `new_len` items), the index of the
    /// old item (of `old_len`) it continues: one the diff kept in place or
    /// moved. `None` marks an inserted item.
    pub fn old_index_for_new(&self, old_len: usize, new_len: usize) -> Vec<Option<usize>> {
        let mut sources = vec![None; new_len];
        let mut old_gone = vec![false; old_len];
        let mut new_fresh = vec![false; new_len];

        for op in &self.ops {
            match *op {
                DiffOp::Remove { index, count } => old_gone[index..index + count].fill(true),
                DiffOp::Insert { index, count } => new_fresh[index..index + count].fill(true),
                DiffOp::Move {
                    old_index,
                    new_index,
                    ..
                } => {
                    old_gone[old_index] = true;
                    new_fresh[new_index] = true;
                    sources[new_index] = Some(old_index);
                }
                DiffOp::Change { .. } => {}
            }
        }

        // What is left pairs up in order: the items the diff kept.
        let kept_old = (0..old_len).filter(|&i| !old_gone[i]);
        let kept_new = (0..new_len).filter(|&i| !new_fresh[i]);
        for (old, new) in kept_old.zip(kept_new) {
            sources[new] = Some(old);
        }
        sources
    }
}

/// One step of [`sequential_updates`]. Unlike in [`DiffOp`], each index refers
/// to the list as the steps before it left it, which is what
/// `RecyclerView.Adapter.notifyItem*` expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListUpdate {
    Remove {
        index: usize,
        count: usize,
    },
    Insert {
        index: usize,
        count: usize,
    },
    Move {
        from: usize,
        to: usize,
    },
    /// The items at `index..index + count` stayed but their content changed.
    Change {
        index: usize,
        count: usize,
    },
}

/// Turns `sources` (from [`DiffResult::old_index_for_new`]) into steps that
/// take a list of `old_len` items to the new one: removes first, then inserts
/// and moves front to back, then content changes at their final positions.
/// `changed(old, new)` says whether a kept item's content differs.
///
/// Placing each item scans the list, so a heavily reordered list costs time
/// quadratic in its length.
pub fn sequential_updates(
    sources: &[Option<usize>],
    old_len: usize,
    mut changed: impl FnMut(usize, usize) -> bool,
) -> Vec<ListUpdate> {
    let mut updates = Vec::new();

    let mut kept = vec![false; old_len];
    for &old in sources.iter().flatten() {
        kept[old] = true;
    }

    // Removes, back to front so earlier indices stay valid.
    let mut end = old_len;
    while end > 0 {
        if kept[end - 1] {
            end -= 1;
            continue;
        }
        let mut start = end - 1;
        while start > 0 && !kept[start - 1] {
            start -= 1;
        }
        updates.push(ListUpdate::Remove {
            index: start,
            count: end - start,
        });
        end = start;
    }

    // What the list holds after each step: an old index, or `None` for an
    // inserted item.
    let mut current: Vec<Option<usize>> = (0..old_len).filter(|&i| kept[i]).map(Some).collect();
    let mut index = 0;
    while index < sources.len() {
        match sources[index] {
            None => {
                let count = sources[index..]
                    .iter()
                    .take_while(|source| source.is_none())
                    .count();
                updates.push(ListUpdate::Insert { index, count });
                current.splice(index..index, std::iter::repeat_n(None, count));
                index += count;
            }
            Some(old) => {
                let from = index
                    + current[index..]
                        .iter()
                        .position(|&item| item == Some(old))
                        .expect("a kept item is still in the list");
                if from != index {
                    updates.push(ListUpdate::Move { from, to: index });
                    current.remove(from);
                    current.insert(index, Some(old));
                }
                index += 1;
            }
        }
    }

    let mut is_changed = |i: usize| sources[i].is_some_and(|old| changed(old, i));
    let mut index = 0;
    while index < sources.len() {
        if !is_changed(index) {
            index += 1;
            continue;
        }
        let start = index;
        while index < sources.len() && is_changed(index) {
            index += 1;
        }
        updates.push(ListUpdate::Change {
            index: start,
            count: index - start,
        });
    }

    updates
}

/// Returns `true` when the new list is non-empty and its leading item (`index 0`)
/// is not the same item that previously occupied `index 0` (initial population,
/// prepend at `0`, replacing `0`, dataset replacement, or moving another item
/// into `0`).
#[cfg(any(test, feature = "android", feature = "winui"))]
pub(crate) fn leading_item_changed(old_indices: &[Option<usize>]) -> bool {
    matches!(old_indices.first(), Some(first) if *first != Some(0))
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Maximum edit distance explored by Myers before falling back to replacing the
/// differing middle slice. Keeps diff time and memory bounded on 10,000+ item
/// dataset replacements and search filters while preserving exact minimal diffs
/// for incremental edits.
const MAX_MYERS_D: usize = 512;

/// Compute the diff between `old` and `new` using the provided `comparator`.
///
/// The returned [`DiffResult`] describes a set of operations transforming
/// `old` into `new`: minimal Myers + move detection when the differing slice
/// is within [`MAX_MYERS_D`], and a bounded range replace of the differing
/// middle slice otherwise.
pub fn diff<T, L, C>(old: &L, new: &L, comparator: &C) -> DiffResult
where
    L: ListData<T> + ?Sized,
    C: ListComparator<T>,
{
    let n = old.count();
    let m = new.count();
    let mut changes: Vec<(usize, usize)> = Vec::new();

    // Strip matching prefix and suffix in O(min(n, m)) so prepends, appends,
    // and localized edits on large lists never touch the unchanged spans.
    let mut prefix = 0;
    let min_len = n.min(m);
    while prefix < min_len {
        let a = old.get_item(prefix).expect("old index in bounds");
        let b = new.get_item(prefix).expect("new index in bounds");
        if !comparator.is_same_item(a, b) {
            break;
        }
        if !comparator.are_content_the_same(a, b) {
            changes.push((prefix, prefix));
        }
        prefix += 1;
    }

    let mut suffix = 0;
    let max_suffix = (n - prefix).min(m - prefix);
    let mut suffix_changes: Vec<(usize, usize)> = Vec::new();
    while suffix < max_suffix {
        let oi = n - 1 - suffix;
        let ni = m - 1 - suffix;
        let a = old.get_item(oi).expect("old index in bounds");
        let b = new.get_item(ni).expect("new index in bounds");
        if !comparator.is_same_item(a, b) {
            break;
        }
        if !comparator.are_content_the_same(a, b) {
            suffix_changes.push((oi, ni));
        }
        suffix += 1;
    }
    suffix_changes.reverse();

    let n_mid = n - prefix - suffix;
    let m_mid = m - prefix - suffix;

    // Fast paths when the differing middle is empty on at least one side.
    if n_mid == 0 || m_mid == 0 {
        let mut ops: Vec<DiffOp> = Vec::new();
        if n_mid > 0 {
            ops.push(DiffOp::Remove {
                index: prefix,
                count: n_mid,
            });
        }
        if m_mid > 0 {
            ops.push(DiffOp::Insert {
                index: prefix,
                count: m_mid,
            });
        }
        for (oi, ni) in changes.into_iter().chain(suffix_changes) {
            ops.push(DiffOp::Change {
                old_index: oi,
                new_index: ni,
            });
        }
        return DiffResult { ops };
    }

    // Phase 1 — Bounded Myers diff on the differing middle slice.
    let Some(raw) = myers_edits_bounded(n_mid, m_mid, MAX_MYERS_D, |x, y| {
        comparator.is_same_item(
            old.get_item(prefix + x).expect("old index in bounds"),
            new.get_item(prefix + y).expect("new index in bounds"),
        )
    }) else {
        let mut ops = Vec::with_capacity(2 + changes.len() + suffix_changes.len());
        ops.push(DiffOp::Remove {
            index: prefix,
            count: n_mid,
        });
        ops.push(DiffOp::Insert {
            index: prefix,
            count: m_mid,
        });
        for (oi, ni) in changes.into_iter().chain(suffix_changes) {
            ops.push(DiffOp::Change {
                old_index: oi,
                new_index: ni,
            });
        }
        return DiffResult { ops };
    };

    let mut removes: Vec<usize> = Vec::new();
    let mut inserts: Vec<usize> = Vec::new();

    for edit in raw {
        match edit {
            RawEdit::Keep(oi, ni) => {
                let oi = prefix + oi;
                let ni = prefix + ni;
                let a = old.get_item(oi).expect("old index in bounds");
                let b = new.get_item(ni).expect("new index in bounds");
                if !comparator.are_content_the_same(a, b) {
                    changes.push((oi, ni));
                }
            }
            RawEdit::Remove(oi) => removes.push(prefix + oi),
            RawEdit::Insert(ni) => inserts.push(prefix + ni),
        }
    }
    changes.extend(suffix_changes);

    // Phase 2 — Move detection: pair removes with inserts sharing identity.
    let mut matched_inserts = vec![false; inserts.len()];
    let mut move_ops: Vec<DiffOp> = Vec::new();
    let mut unmatched_removes: Vec<usize> = Vec::new();

    'removes: for &old_i in &removes {
        let old_item = old.get_item(old_i).expect("old index in bounds");
        for (j, &new_i) in inserts.iter().enumerate() {
            if !matched_inserts[j] {
                let new_item = new.get_item(new_i).expect("new index in bounds");
                if comparator.is_same_item(old_item, new_item) {
                    let changed = !comparator.are_content_the_same(old_item, new_item);
                    move_ops.push(DiffOp::Move {
                        old_index: old_i,
                        new_index: new_i,
                        changed,
                    });
                    matched_inserts[j] = true;
                    continue 'removes;
                }
            }
        }
        unmatched_removes.push(old_i);
    }

    let unmatched_inserts: Vec<usize> = inserts
        .iter()
        .enumerate()
        .filter(|(j, _)| !matched_inserts[*j])
        .map(|(_, &i)| i)
        .collect();

    // Assemble final ops.
    let mut ops: Vec<DiffOp> = Vec::new();

    group_consecutive(&unmatched_removes, |index, count| {
        ops.push(DiffOp::Remove { index, count });
    });
    group_consecutive(&unmatched_inserts, |index, count| {
        ops.push(DiffOp::Insert { index, count });
    });
    ops.extend(move_ops);
    for (oi, ni) in changes {
        ops.push(DiffOp::Change {
            old_index: oi,
            new_index: ni,
        });
    }

    DiffResult { ops }
}

// ---------------------------------------------------------------------------
// Myers diff — internal
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum RawEdit {
    /// Matched pair: `old[oi]` corresponds to `new[ni]` via `is_same_item`.
    Keep(usize, usize),
    /// `new[ni]` has no counterpart in `old`.
    Insert(usize),
    /// `old[oi]` has no counterpart in `new`.
    Remove(usize),
}

/// Bounded Myers' diff algorithm.
///
/// Returns `Some(edits)` with the shortest edit script when the edit distance
/// is at most `max_d`, or `None` when the distance exceeds `max_d`.
/// Each trace snapshot stores only the active `2 * d + 1` diagonals so space is
/// O(d²) and strictly bounded by `max_d²`.
fn myers_edits_bounded(
    n: usize,
    m: usize,
    max_d: usize,
    equals: impl Fn(usize, usize) -> bool,
) -> Option<Vec<RawEdit>> {
    if n == 0 && m == 0 {
        return Some(vec![]);
    }
    if n == 0 {
        return (m <= max_d).then(|| (0..m).map(RawEdit::Insert).collect());
    }
    if m == 0 {
        return (n <= max_d).then(|| (0..n).map(RawEdit::Remove).collect());
    }
    if n.abs_diff(m) > max_d {
        return None;
    }

    let limit = (n + m).min(max_d);
    // `v[k + offset]` holds the furthest x-coordinate reached on diagonal k.
    let offset = (limit + 1) as i64;
    let mut v: Vec<i64> = vec![0; 2 * (limit + 1) + 1];
    // `trace[d]` stores diagonals `-d..=d` of `v` *before* the d-th pass.
    let mut trace: Vec<Vec<i64>> = Vec::with_capacity(limit + 1);
    let mut found = false;

    'outer: for d in 0..=(limit as i64) {
        let start = (offset - d) as usize;
        let end = (offset + d) as usize;
        trace.push(v[start..=end].to_vec());
        let mut k = -d;
        while k <= d {
            let k_idx = (k + offset) as usize;
            // Choose the move that maximises x on diagonal k.
            let x: i64 = if k == -d
                || (k != d && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
            {
                // Insert: arrived from diagonal k+1 (y increases, x unchanged).
                v[(k + 1 + offset) as usize]
            } else {
                // Delete: arrived from diagonal k-1 (x increases).
                v[(k - 1 + offset) as usize] + 1
            };
            let mut x = x;
            let mut y = x - k;
            // Extend the snake along matching items.
            while x < n as i64 && y < m as i64 && equals(x as usize, y as usize) {
                x += 1;
                y += 1;
            }
            v[k_idx] = x;
            if x >= n as i64 && y >= m as i64 {
                found = true;
                break 'outer;
            }
            k += 2;
        }
    }

    if !found {
        return None;
    }

    // Backtrack through the saved trace to reconstruct the edit sequence in
    // reverse, then flip it at the end.
    let mut edits: Vec<RawEdit> = Vec::new();
    let mut x = n as i64;
    let mut y = m as i64;

    for (d, v_snap) in trace.iter().enumerate().rev() {
        if x == 0 && y == 0 {
            break;
        }
        let d = d as i64;
        if d == 0 {
            // Everything remaining is the initial snake (pure keeps from (0,0)).
            while x > 0 {
                x -= 1;
                y -= 1;
                edits.push(RawEdit::Keep(x as usize, y as usize));
            }
            break;
        }

        let k = x - y;

        // Determine whether the d-th edit was an insert (prev_k = k+1) or a delete
        // (prev_k = k-1) by replaying the forward-pass decision with v_snap.
        let prev_k: i64 =
            if k == -d || (k != d && v_snap[(k - 1 + d) as usize] < v_snap[(k + 1 + d) as usize]) {
                k + 1 // insert
            } else {
                k - 1 // delete
            };

        let prev_x = v_snap[(prev_k + d) as usize];
        let prev_y = prev_x - prev_k;

        // (mid_x, mid_y) is the point immediately after the edit, before the snake.
        let (mid_x, _mid_y) = if prev_k == k + 1 {
            (prev_x, prev_y + 1) // after insert: y advanced by 1
        } else {
            (prev_x + 1, prev_y) // after delete: x advanced by 1
        };

        // Walk back along the snake from (x, y) to (mid_x, mid_y).
        while x > mid_x {
            x -= 1;
            y -= 1;
            edits.push(RawEdit::Keep(x as usize, y as usize));
        }

        // Emit the single edit that preceded the snake.
        if prev_k == k + 1 {
            edits.push(RawEdit::Insert(prev_y as usize));
        } else {
            edits.push(RawEdit::Remove(prev_x as usize));
        }

        x = prev_x;
        y = prev_y;
    }

    edits.reverse();
    Some(edits)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Calls `on_group(start, count)` for each run of consecutive indices.
///
/// Expects `indices` to be in ascending order (guaranteed by Myers output).
fn group_consecutive(indices: &[usize], mut on_group: impl FnMut(usize, usize)) {
    let mut i = 0;
    while i < indices.len() {
        let start = indices[i];
        let mut count = 1;
        while i + count < indices.len() && indices[i + count] == start + count {
            count += 1;
        }
        on_group(start, count);
        i += count;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- test helpers -------------------------------------------------------

    /// Item with separate identity (`id`) and content (`val`) fields so we can
    /// exercise all four diff operations independently.
    #[derive(Debug, Clone, PartialEq)]
    struct Item {
        id: u32,
        val: u32,
    }

    fn item(id: u32, val: u32) -> Item {
        Item { id, val }
    }

    struct IdComparator;

    impl ListComparator<Item> for IdComparator {
        fn is_same_item(&self, a: &Item, b: &Item) -> bool {
            a.id == b.id
        }
        fn are_content_the_same(&self, a: &Item, b: &Item) -> bool {
            a.val == b.val
        }
    }

    fn ops(old: &[Item], new: &[Item]) -> Vec<DiffOp> {
        // Pass &old so L = &[Item] (Sized), which satisfies the AsRef<[Item]> bound.
        diff(&old, &new, &IdComparator).ops
    }

    // Collect ops of a single kind for assertions that don't care about order.
    fn removes(ops: &[DiffOp]) -> Vec<(usize, usize)> {
        ops.iter()
            .filter_map(|o| {
                if let DiffOp::Remove { index, count } = o {
                    Some((*index, *count))
                } else {
                    None
                }
            })
            .collect()
    }

    fn inserts(ops: &[DiffOp]) -> Vec<(usize, usize)> {
        ops.iter()
            .filter_map(|o| {
                if let DiffOp::Insert { index, count } = o {
                    Some((*index, *count))
                } else {
                    None
                }
            })
            .collect()
    }

    fn moves(ops: &[DiffOp]) -> Vec<(usize, usize, bool)> {
        ops.iter()
            .filter_map(|o| {
                if let DiffOp::Move {
                    old_index,
                    new_index,
                    changed,
                } = o
                {
                    Some((*old_index, *new_index, *changed))
                } else {
                    None
                }
            })
            .collect()
    }

    fn changes(ops: &[DiffOp]) -> Vec<(usize, usize)> {
        ops.iter()
            .filter_map(|o| {
                if let DiffOp::Change {
                    old_index,
                    new_index,
                } = o
                {
                    Some((*old_index, *new_index))
                } else {
                    None
                }
            })
            .collect()
    }

    // --- tests --------------------------------------------------------------

    #[test]
    fn empty_to_empty() {
        let result: Vec<Item> = vec![];
        assert!(ops(&result, &result).is_empty());
    }

    #[test]
    fn identical_lists_produce_no_ops() {
        let list = vec![item(1, 10), item(2, 20), item(3, 30)];
        assert!(ops(&list, &list).is_empty());
    }

    #[test]
    fn insert_into_empty() {
        let new = vec![item(1, 1), item(2, 2), item(3, 3)];
        let result = ops(&[], &new);
        assert_eq!(inserts(&result), [(0, 3)]);
        assert!(removes(&result).is_empty());
    }

    #[test]
    fn remove_all() {
        let old = vec![item(1, 1), item(2, 2), item(3, 3)];
        let result = ops(&old, &[]);
        assert_eq!(removes(&result), [(0, 3)]);
        assert!(inserts(&result).is_empty());
    }

    #[test]
    fn append_items() {
        let old = vec![item(1, 1)];
        let new = vec![item(1, 1), item(2, 2), item(3, 3)];
        let result = ops(&old, &new);
        assert!(removes(&result).is_empty());
        assert_eq!(inserts(&result), [(1, 2)]);
    }

    #[test]
    fn prepend_items() {
        let old = vec![item(3, 3)];
        let new = vec![item(1, 1), item(2, 2), item(3, 3)];
        let result = ops(&old, &new);
        assert!(removes(&result).is_empty());
        assert_eq!(inserts(&result), [(0, 2)]);
    }

    #[test]
    fn remove_from_middle() {
        let old = vec![item(1, 1), item(2, 2), item(3, 3)];
        let new = vec![item(1, 1), item(3, 3)];
        let result = ops(&old, &new);
        assert_eq!(removes(&result), [(1, 1)]);
        assert!(inserts(&result).is_empty());
    }

    #[test]
    fn insert_in_middle() {
        let old = vec![item(1, 1), item(3, 3)];
        let new = vec![item(1, 1), item(2, 2), item(3, 3)];
        let result = ops(&old, &new);
        assert!(removes(&result).is_empty());
        assert_eq!(inserts(&result), [(1, 1)]);
    }

    #[test]
    fn replace_no_identity_match() {
        // Old and new share no ids, so everything is remove + insert (no moves).
        let old = vec![item(1, 1), item(2, 2)];
        let new = vec![item(3, 3), item(4, 4)];
        let result = ops(&old, &new);
        assert_eq!(removes(&result), [(0, 2)]);
        assert_eq!(inserts(&result), [(0, 2)]);
        assert!(moves(&result).is_empty());
    }

    #[test]
    fn content_change_same_position() {
        let old = vec![item(1, 10), item(2, 20)];
        let new = vec![item(1, 10), item(2, 99)]; // id=2 content changed
        let result = ops(&old, &new);
        assert!(removes(&result).is_empty());
        assert!(inserts(&result).is_empty());
        assert!(moves(&result).is_empty());
        assert_eq!(changes(&result), [(1, 1)]);
    }

    #[test]
    fn move_without_content_change() {
        // Item id=2 moves from index 1 to index 0.
        let old = vec![item(1, 1), item(2, 2)];
        let new = vec![item(2, 2), item(1, 1)];
        let result = ops(&old, &new);
        // One of the two items must be detected as a move; the other is kept.
        // (Exactly which one depends on which side Myers happens to keep.)
        let m = moves(&result);
        assert_eq!(m.len(), 1);
        assert!(!m[0].2, "content did not change");
    }

    #[test]
    fn move_with_content_change() {
        let old = vec![item(1, 1), item(2, 2), item(3, 3)];
        // id=3 moves to front and its value changes.
        let new = vec![item(3, 99), item(1, 1), item(2, 2)];
        let result = ops(&old, &new);
        let m = moves(&result);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].0, 2); // old_index of id=3
        assert_eq!(m[0].1, 0); // new_index of id=3
        assert!(m[0].2, "content changed");
    }

    #[test]
    fn interleaved_inserts_and_removes() {
        // [A, B, C, D] → [B, D, E]  (remove A and C, insert E at end)
        let old = vec![item(1, 1), item(2, 2), item(3, 3), item(4, 4)];
        let new = vec![item(2, 2), item(4, 4), item(5, 5)];
        let result = ops(&old, &new);
        // Removes: indices 0 (A) and 2 (C) — not consecutive so two ops.
        let r = removes(&result);
        assert!(r.contains(&(0, 1)));
        assert!(r.contains(&(2, 1)));
        // Insert: index 2 in new list (E).
        assert_eq!(inserts(&result), [(2, 1)]);
    }

    #[test]
    fn consecutive_removes_are_batched() {
        // Remove B and C together.
        let old = vec![item(1, 1), item(2, 2), item(3, 3), item(4, 4)];
        let new = vec![item(1, 1), item(4, 4)];
        let result = ops(&old, &new);
        assert_eq!(removes(&result), [(1, 2)]);
    }

    #[test]
    fn consecutive_inserts_are_batched() {
        let old = vec![item(1, 1), item(4, 4)];
        let new = vec![item(1, 1), item(2, 2), item(3, 3), item(4, 4)];
        let result = ops(&old, &new);
        assert_eq!(inserts(&result), [(1, 2)]);
    }

    #[test]
    fn myers_edits_simple() {
        // Internal unit test: [A, B] → [B, C] should yield Remove(0), Keep, Insert.
        let edits = myers_edits_bounded(2, 2, MAX_MYERS_D, |x, y| x == 1 && y == 0).unwrap(); // old[1]==new[0] (B==B)
        let removes: Vec<_> = edits
            .iter()
            .filter(|e| matches!(e, RawEdit::Remove(_)))
            .collect();
        let inserts: Vec<_> = edits
            .iter()
            .filter(|e| matches!(e, RawEdit::Insert(_)))
            .collect();
        let keeps: Vec<_> = edits
            .iter()
            .filter(|e| matches!(e, RawEdit::Keep(_, _)))
            .collect();
        assert_eq!(removes.len(), 1);
        assert_eq!(inserts.len(), 1);
        assert_eq!(keeps.len(), 1);
    }

    fn sources(old: &[Item], new: &[Item]) -> Vec<Option<usize>> {
        diff(&old, &new, &IdComparator).old_index_for_new(old.len(), new.len())
    }

    #[test]
    fn sources_follow_keeps_and_changes() {
        let old = [item(1, 0), item(2, 0), item(3, 0)];
        let new = [item(1, 0), item(2, 9), item(3, 0)];
        assert_eq!(sources(&old, &new), [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn sources_skip_inserts_and_removes() {
        let old = [item(1, 0), item(2, 0), item(3, 0)];
        let new = [item(0, 0), item(1, 0), item(3, 0), item(4, 0)];
        assert_eq!(sources(&old, &new), [None, Some(0), Some(2), None]);
    }

    #[test]
    fn sources_follow_moves() {
        let old = [item(1, 0), item(2, 0), item(3, 0), item(4, 0)];
        let new = [item(4, 1), item(3, 0), item(2, 0), item(1, 0)];
        assert_eq!(sources(&old, &new), [Some(3), Some(2), Some(1), Some(0)]);
    }

    #[test]
    fn sources_mix_every_op() {
        let old = [item(1, 0), item(2, 0), item(3, 0), item(4, 0), item(5, 0)];
        let new = [item(5, 0), item(1, 1), item(6, 0), item(3, 0)];
        assert_eq!(sources(&old, &new), [Some(4), Some(0), None, Some(2)]);
    }

    // --- sequential_updates -------------------------------------------------

    /// Applies the updates for `old` → `new` the way a list view would, taking
    /// inserted and changed content from `new`, and returns them.
    fn replay(old: &[Item], new: &[Item]) -> Vec<ListUpdate> {
        let updates = sequential_updates(&sources(old, new), old.len(), |o, n| {
            old[o].val != new[n].val
        });
        let mut list = old.to_vec();
        for update in &updates {
            match *update {
                ListUpdate::Remove { index, count } => {
                    list.drain(index..index + count);
                }
                ListUpdate::Insert { index, count } => {
                    list.splice(index..index, new[index..index + count].iter().cloned());
                }
                ListUpdate::Move { from, to } => {
                    let moved = list.remove(from);
                    list.insert(to, moved);
                }
                ListUpdate::Change { index, count } => {
                    list[index..index + count].clone_from_slice(&new[index..index + count]);
                }
            }
        }
        assert_eq!(list, new, "replaying {updates:?}");
        updates
    }

    #[test]
    fn updates_for_no_change_are_empty() {
        let old = [item(1, 0), item(2, 0)];
        assert_eq!(replay(&old, &old), []);
    }

    #[test]
    fn updates_batch_removes_back_to_front() {
        let old = [item(1, 0), item(2, 0), item(3, 0), item(4, 0), item(5, 0)];
        let new = [item(1, 0), item(4, 0)];
        assert_eq!(
            replay(&old, &new),
            [
                ListUpdate::Remove { index: 4, count: 1 },
                ListUpdate::Remove { index: 1, count: 2 },
            ]
        );
    }

    #[test]
    fn updates_batch_inserts() {
        let old = [item(1, 0)];
        let new = [item(2, 0), item(3, 0), item(1, 0), item(4, 0)];
        assert_eq!(
            replay(&old, &new),
            [
                ListUpdate::Insert { index: 0, count: 2 },
                ListUpdate::Insert { index: 3, count: 1 },
            ]
        );
    }

    #[test]
    fn updates_report_changes_at_final_positions() {
        let old = [item(1, 0), item(2, 0), item(3, 0)];
        let new = [item(3, 1), item(1, 1), item(2, 1)];
        assert_eq!(
            replay(&old, &new),
            [
                ListUpdate::Move { from: 2, to: 0 },
                ListUpdate::Change { index: 0, count: 3 },
            ]
        );
    }

    #[test]
    fn updates_replay_reverse_and_mixed_edits() {
        let reversed: Vec<_> = (0..6).rev().map(|id| item(id, 0)).collect();
        let old: Vec<_> = (0..6).map(|id| item(id, 0)).collect();
        replay(&old, &reversed);

        let old = [item(1, 0), item(2, 0), item(3, 0), item(4, 0), item(5, 0)];
        let new = [item(5, 0), item(1, 1), item(6, 0), item(3, 0), item(7, 2)];
        replay(&old, &new);
        replay(&new, &old);
        replay(&old, &[]);
        replay(&[], &new);
    }

    #[test]
    fn leading_item_changed_matches_start_of_list_anchoring_contract() {
        assert!(!leading_item_changed(&[]));
        assert!(leading_item_changed(&[None, None])); // initial population / full replace
        assert!(leading_item_changed(&[None, Some(0), Some(1)])); // prepend at 0
        assert!(leading_item_changed(&[None, Some(1)])); // replace item 0
        assert!(leading_item_changed(&[Some(1), Some(0)])); // move another item to 0
        assert!(leading_item_changed(&[Some(1)])); // remove item 0
        assert!(!leading_item_changed(&[Some(0), Some(1)])); // unchanged or in-place content change
        assert!(!leading_item_changed(&[Some(0), Some(1), None])); // append after 0
    }

    #[test]
    fn large_10k_dataset_replace_filter_and_prepend_stay_bounded() {
        let ten_k: Vec<Item> = (0..10_000).map(|id| item(id, id)).collect();

        // 1. Disjoint 10,000-item dataset replacement (e.g. switching vault groups):
        // falls back cleanly without allocating O((n+m)^2) trace memory.
        let replacement: Vec<Item> = (10_000..20_000).map(|id| item(id, id)).collect();
        let replaced = ops(&ten_k, &replacement);
        assert_eq!(removes(&replaced), [(0, 10_000)]);
        assert_eq!(inserts(&replaced), [(0, 10_000)]);
        assert!(moves(&replaced).is_empty());
        assert_eq!(
            replay(&ten_k, &replacement),
            [
                ListUpdate::Remove {
                    index: 0,
                    count: 10_000,
                },
                ListUpdate::Insert {
                    index: 0,
                    count: 10_000,
                },
            ]
        );

        // 2. Search filter narrowing 10,000 items to 50 scattered matches and
        // clearing back to 10,000 stays bounded and replays identically.
        let filtered: Vec<Item> = ten_k.iter().step_by(200).cloned().collect();
        assert_eq!(filtered.len(), 50);
        replay(&ten_k, &filtered);
        replay(&filtered, &ten_k);

        // 3. Prepending 3 items ahead of 10,000 existing items strips the common
        // suffix in O(n) and emits a single exact insert at index 0.
        let mut prepended = vec![item(99_001, 1), item(99_002, 2), item(99_003, 3)];
        prepended.extend_from_slice(&ten_k);
        let prepend_ops = ops(&ten_k, &prepended);
        assert_eq!(inserts(&prepend_ops), [(0, 3)]);
        assert!(removes(&prepend_ops).is_empty());
        assert!(moves(&prepend_ops).is_empty());
        assert!(leading_item_changed(&sources(&ten_k, &prepended)));

        // 4. Editing content in-place on 10,000 items strips the whole slice in O(n).
        let mut edited = ten_k.clone();
        edited[0].val = 999;
        edited[9_999].val = 888;
        let edit_ops = ops(&ten_k, &edited);
        assert!(removes(&edit_ops).is_empty());
        assert!(inserts(&edit_ops).is_empty());
        assert_eq!(changes(&edit_ops), [(0, 0), (9_999, 9_999)]);
        assert!(!leading_item_changed(&sources(&ten_k, &edited)));
    }
}
