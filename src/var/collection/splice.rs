use std::ops::Range;

use rustc_hash::FxHashSet;

use super::*;

impl<K: Clone + Eq + Hash + 'static, T: 'static> KeyedList<K, T> {
    /// Replace a contiguous range in one O(n + k) commit, without cloning surviving items.
    ///
    /// Keys must be unique in the resulting collection. Replacements start new row lifetimes,
    /// including keys removed and reinserted in this call; rows outside the range keep their
    /// tokens. Empty insertion into an empty range is a no-op. Validation is atomic.
    pub fn splice(
        &self,
        range: Range<usize>,
        rows: impl IntoIterator<Item = (K, T)>,
    ) -> Result<bool, ListError> {
        let rows: Vec<_> = rows.into_iter().collect();
        let keys = self.keys.borrow();
        if range.start > range.end || range.end > keys.order.len() {
            return Err(ListError::IndexOutOfBounds);
        }
        let mut inserted = FxHashSet::default();
        for (key, _) in &rows {
            if !inserted.insert(key)
                || keys
                    .positions
                    .get(key)
                    .is_some_and(|index| !range.contains(index))
            {
                return Err(ListError::DuplicateKey);
            }
        }
        drop(keys);
        if range.is_empty() && rows.is_empty() {
            return Ok(false);
        }
        let journal = self.journal.borrow();
        let revision = journal
            .change
            .to
            .checked_add(1)
            .ok_or(ListError::VersionExhausted)?;
        journal
            .next_identity
            .checked_add(rows.len() as u64)
            .ok_or(ListError::VersionExhausted)?;
        drop(journal);
        // Bulk splice moves the suffix and rebuilds its key index once, fixing the quadratic
        // repeated-insert/remove path for tree subranges. Notifications see only the final state.
        let retired = self.items.update(|items| {
            let mut keys = self.keys.borrow_mut();
            let mut journal = self.journal.borrow_mut();
            let mut change = ListChange {
                from: journal.change.to,
                to: revision,
                reset: false,
                edits: Vec::with_capacity(range.len() + rows.len()),
                previous: Vec::with_capacity(range.len()),
                segments: Vec::new(),
            };
            for index in range.clone().rev() {
                change.edits.push(ListEdit::Remove { index });
            }
            for index in range.start..range.start + rows.len() {
                change.edits.push(ListEdit::Insert { index });
            }
            let mut values = Vec::with_capacity(rows.len());
            let mut order = Vec::with_capacity(rows.len());
            let mut tokens = Vec::with_capacity(rows.len());
            for (key, value) in rows {
                order.push(key);
                values.push(value);
                tokens.push(RowStamp {
                    identity: journal.next_identity,
                    revision,
                });
                journal.next_identity += 1;
            }
            let removed_keys = keys.order.splice(range.clone(), order).collect::<Vec<_>>();
            for key in removed_keys {
                keys.positions.remove(&key);
            }
            // The splice iterator owns removed values until after all collection borrows end.
            change.previous.extend(
                items
                    .splice(range.clone(), values)
                    .enumerate()
                    .map(|(offset, value)| (range.start + offset, value)),
            );
            journal.tokens.splice(range.clone(), tokens);
            for index in range.start..keys.order.len() {
                let key = keys.order[index].clone();
                keys.positions.insert(key, index);
            }
            journal.publish(change)
        });
        drop(retired);
        Ok(true)
    }
}
