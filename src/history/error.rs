/// Playback direction reported by a failed application edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Undo,
    Redo,
}
impl Direction {
    pub(super) fn index(self, step: usize, len: usize) -> usize {
        match self {
            Self::Undo => len - 1 - step,
            Self::Redo => step,
        }
    }
    pub(super) fn opposite(self) -> Self {
        match self {
            Self::Undo => Self::Redo,
            Self::Redo => Self::Undo,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("history is already applying or publishing an edit")]
    Busy,
    #[error("history recovery was incomplete; reconcile application data and clear history first")]
    Poisoned,
    #[error("{direction:?} of '{label}' failed: {cause}")]
    Action {
        label: String,
        direction: Direction,
        #[source]
        cause: anyhow::Error,
    },
    #[error("{direction:?} of '{label}' failed: {cause}; rollback also failed: {rollback:?}")]
    Rollback {
        label: String,
        direction: Direction,
        #[source]
        cause: anyhow::Error,
        rollback: Vec<anyhow::Error>,
    },
}
