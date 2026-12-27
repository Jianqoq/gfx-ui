//! Reversible application diffs. Grouping and gesture merging keep every diff in order.
use std::rc::Rc;

use super::Direction;

type Action = Box<dyn FnMut() -> anyhow::Result<()>>;

/// Identity shared only by edits from one gesture. Create a fresh key when the gesture begins.
#[derive(Clone, Debug, Default)]
pub struct MergeKey(Rc<()>);
impl MergeKey {
    pub fn new() -> Self {
        Self::default()
    }
    pub(super) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

struct Diff {
    undo: Action,
    redo: Action,
}
impl Diff {
    fn apply(&mut self, direction: Direction) -> anyhow::Result<()> {
        match direction {
            Direction::Undo => (self.undo)(),
            Direction::Redo => (self.redo)(),
        }
    }
}

/// One undo step, expressed as reversible diffs rather than a framework-owned document snapshot.
///
/// Each callback must leave its application data unchanged when it returns `Err`. Successful
/// callbacks can mutate `State`, a keyed collection, or other application-owned data. Do not
/// perform irreversible external effects here. Group rollback uses the opposite callbacks.
pub struct Edit {
    pub(super) label: String,
    pub(super) merge_key: Option<MergeKey>,
    diffs: Vec<Diff>,
}
impl Edit {
    pub fn new(
        label: impl Into<String>,
        undo: impl FnMut() -> anyhow::Result<()> + 'static,
        redo: impl FnMut() -> anyhow::Result<()> + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            merge_key: None,
            diffs: vec![Diff {
                undo: Box::new(undo),
                redo: Box::new(redo),
            }],
        }
    }
    /// Flatten a group. Undo runs in reverse order; redo runs in forward order. Empty groups do
    /// nothing and do not clear an existing redo branch or create an undo entry.
    pub fn group(label: impl Into<String>, edits: impl IntoIterator<Item = Edit>) -> Self {
        Self {
            label: label.into(),
            merge_key: None,
            diffs: edits.into_iter().flat_map(|edit| edit.diffs).collect(),
        }
    }
    pub fn merge_key(mut self, key: &MergeKey) -> Self {
        self.merge_key = Some(key.clone());
        self
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub(super) fn is_empty(&self) -> bool {
        self.diffs.is_empty()
    }
    pub(super) fn append(&mut self, mut edit: Self) {
        // Keeping only the first undo and last redo loses intermediate incremental diffs.
        self.diffs.append(&mut edit.diffs);
        self.label = edit.label;
    }
    pub(super) fn apply(&mut self, direction: Direction) -> Result<(), Failure> {
        let len = self.diffs.len();
        for completed in 0..len {
            let index = direction.index(completed, len);
            if let Err(cause) = self.diffs[index].apply(direction) {
                // Roll back every completed diff, even if one rollback fails. The caller disables
                // replay after incomplete recovery; it cannot infer the application's data state.
                let rollback = (0..completed)
                    .rev()
                    .filter_map(|step| {
                        self.diffs[direction.index(step, len)]
                            .apply(direction.opposite())
                            .err()
                    })
                    .collect();
                return Err(Failure { cause, rollback });
            }
        }
        Ok(())
    }
}

pub(super) struct Failure {
    pub cause: anyhow::Error,
    pub rollback: Vec<anyhow::Error>,
}
