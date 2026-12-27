use std::collections::VecDeque;

use gfx_ui::elements::TextSelection;

const DEFAULT_HISTORY_LIMIT: usize = 100;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct EditSnapshot {
    pub(super) text: String,
    pub(super) selection: TextSelection,
}

impl EditSnapshot {
    pub(super) fn new(text: String, selection: TextSelection) -> Self {
        Self { text, selection }
    }
}

#[derive(Debug)]
pub(super) struct EditHistory {
    undo: VecDeque<EditSnapshot>,
    redo: Vec<EditSnapshot>,
    limit: usize,
}

impl Default for EditHistory {
    fn default() -> Self {
        Self::with_limit(DEFAULT_HISTORY_LIMIT)
    }
}

impl EditHistory {
    fn with_limit(limit: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit,
        }
    }

    pub(super) fn record(&mut self, before: EditSnapshot) {
        self.redo.clear();
        if self.limit == 0 {
            return;
        }
        if self.undo.len() == self.limit {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
    }

    pub(super) fn undo(&mut self, current: EditSnapshot) -> Option<EditSnapshot> {
        let previous = self.undo.pop_back()?;
        self.redo.push(current);
        Some(previous)
    }

    pub(super) fn redo(&mut self, current: EditSnapshot) -> Option<EditSnapshot> {
        let next = self.redo.pop()?;
        self.undo.push_back(current);
        Some(next)
    }

    pub(super) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use gfx_ui::lib::cosmic_text::Cursor;

    use super::*;

    fn snapshot(text: &str, index: usize) -> EditSnapshot {
        EditSnapshot::new(
            text.to_string(),
            TextSelection::new(None, Some(Cursor::new(0, index))),
        )
    }

    #[test]
    fn undo_and_redo_restore_text_and_cursor_snapshots() {
        let mut history = EditHistory::default();
        history.record(snapshot("a", 1));
        history.record(snapshot("ab", 2));

        let previous = history.undo(snapshot("abc", 3)).unwrap();
        assert_eq!(previous, snapshot("ab", 2));
        let original = history.redo(previous).unwrap();
        assert_eq!(original, snapshot("abc", 3));
    }

    #[test]
    fn editing_after_undo_discards_the_redo_branch() {
        let mut history = EditHistory::default();
        history.record(snapshot("a", 1));
        let previous = history.undo(snapshot("ab", 2)).unwrap();
        assert!(history.can_redo());

        history.record(previous);

        assert!(!history.can_redo());
    }

    #[test]
    fn history_drops_the_oldest_snapshot_at_its_limit() {
        let mut history = EditHistory::with_limit(2);
        history.record(snapshot("a", 1));
        history.record(snapshot("ab", 2));
        history.record(snapshot("abc", 3));

        assert_eq!(
            history.undo(snapshot("abcd", 4)).unwrap(),
            snapshot("abc", 3)
        );
        assert_eq!(history.undo(snapshot("abc", 3)).unwrap(), snapshot("ab", 2));
        assert!(!history.can_undo());
    }
}
