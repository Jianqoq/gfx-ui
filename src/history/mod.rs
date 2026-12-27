//! Application-owned undo/redo history shared by controls and scoped commands.
//!
//! Each `Edit` stores reversible application diffs. There is no global document snapshot or
//! automatic recording of arbitrary state writes. Keep one history per document or editing scope.
use crate::{
    Command,
    var::{State, StateCell, batch},
};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
};
mod edit;
mod error;
pub use edit::{Edit, MergeKey};
pub use error::{Direction, HistoryError};

/// Published after an operation and before its observers run. Capacity bounds entries, not the
/// byte size of application captures or the number of diffs merged during one gesture.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryStatus {
    pub undo_depth: usize,
    pub redo_depth: usize,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub poisoned: bool,
}
impl HistoryStatus {
    pub fn can_undo(&self) -> bool {
        !self.poisoned && self.undo_depth != 0
    }
    pub fn can_redo(&self) -> bool {
        !self.poisoned && self.redo_depth != 0
    }
}

struct Core {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    capacity: usize,
    merge_allowed: bool,
    poisoned: bool,
}
struct Inner {
    core: RefCell<Core>,
    busy: Cell<bool>,
    publication: Rc<Cell<bool>>,
    status: State<HistoryStatus>,
    undo_enabled: StateCell<bool>,
    redo_enabled: StateCell<bool>,
    undo_label: State<String>,
    redo_label: State<String>,
}
/// Cloneable handle. Callbacks run without a history borrow, but reentrant mutation is rejected.
#[derive(Clone)]
pub struct History(Rc<Inner>);
/// Non-owning handle for callbacks stored by this history or by the application's model.
#[derive(Clone)]
pub struct WeakHistory(std::rc::Weak<Inner>);
impl WeakHistory {
    pub fn upgrade(&self) -> Option<History> {
        self.0.upgrade().map(History)
    }
}
impl Default for History {
    fn default() -> Self {
        Self::new(100)
    }
}
impl History {
    pub fn new(capacity: usize) -> Self {
        Self(Rc::new(Inner {
            core: RefCell::new(Core {
                undo: VecDeque::new(),
                redo: Vec::new(),
                capacity,
                merge_allowed: false,
                poisoned: false,
            }),
            busy: Cell::new(false),
            publication: Rc::new(Cell::new(false)),
            status: State::default(),
            undo_enabled: StateCell::new(false),
            redo_enabled: StateCell::new(false),
            undo_label: State::new("Undo".into()),
            redo_label: State::new("Redo".into()),
        }))
    }
    pub fn downgrade(&self) -> WeakHistory {
        WeakHistory(Rc::downgrade(&self.0))
    }
    pub fn status(&self) -> &State<HistoryStatus> {
        &self.0.status
    }
    pub fn capacity(&self) -> usize {
        self.0.core.borrow().capacity
    }
    pub fn is_busy(&self) -> bool {
        self.0.busy.get() || self.0.publication.get() && crate::var::is_batch_flushing()
    }
    pub fn can_undo(&self) -> bool {
        self.0.status.get_ref().can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.0.status.get_ref().can_redo()
    }

    /// Apply redo and then retain the edit. On an ordinary callback error, completed group diffs
    /// are rolled back and existing history is preserved. A failed rollback or panic poisons it.
    pub fn execute(&self, mut edit: Edit) -> Result<(), HistoryError> {
        let _busy = self.enter(false)?;
        batch(|| {
            if edit.is_empty() {
                return Ok(());
            }
            // Empty operations have no deferred effects and must not claim unrelated observers.
            crate::var::defer_flag_reset(&self.0.publication);
            let label = edit.label.clone();
            let outcome = catch_unwind(AssertUnwindSafe(|| edit.apply(Direction::Redo)));
            let retired = if matches!(&outcome, Ok(Ok(()))) {
                self.retain(edit)
            } else {
                self.0.core.borrow_mut().merge_allowed = false;
                Vec::new()
            };
            let result = self.finish(outcome, label, Direction::Redo);
            drop(retired);
            result
        })
    }
    /// Retain an already applied edit, e.g. a drag sample. Recording does not call either callback.
    pub fn record(&self, edit: Edit) -> Result<(), HistoryError> {
        let _busy = self.enter(false)?;
        batch(|| {
            if !edit.is_empty() {
                crate::var::defer_flag_reset(&self.0.publication);
                let retired = self.retain(edit);
                self.publish();
                drop(retired);
            }
            Ok(())
        })
    }
    pub fn undo(&self) -> Result<bool, HistoryError> {
        self.travel(Direction::Undo)
    }
    pub fn redo(&self) -> Result<bool, HistoryError> {
        self.travel(Direction::Redo)
    }

    /// Discard entries after the application has reconciled any incomplete recovery. This does
    /// not change application data and is the only operation allowed on poisoned history.
    pub fn clear(&self) -> Result<(), HistoryError> {
        let _busy = self.enter(true)?;
        batch(|| {
            let (retired, changed) = {
                let mut core = self.0.core.borrow_mut();
                let changed = core.poisoned || !core.undo.is_empty() || !core.redo.is_empty();
                core.merge_allowed = false;
                core.poisoned = false;
                (
                    (
                        std::mem::take(&mut core.undo),
                        std::mem::take(&mut core.redo),
                    ),
                    changed,
                )
            };
            if changed {
                crate::var::defer_flag_reset(&self.0.publication);
            }
            // Captures can have application-defined destructors. Drop outside the core borrow.
            self.publish();
            drop(retired);
            Ok(())
        })
    }
    /// Register on the application's editing scope. Add platform/localized shortcuts as needed;
    /// nearer Input definitions keep their existing text history through normal command routing.
    pub fn undo_command(&self) -> Command {
        self.command(Direction::Undo)
    }
    pub fn redo_command(&self) -> Command {
        self.command(Direction::Redo)
    }

    fn command(&self, direction: Direction) -> Command {
        let history = self.clone();
        let (id, label, enabled) = match direction {
            Direction::Undo => ("edit.undo", &self.0.undo_label, &self.0.undo_enabled),
            Direction::Redo => ("edit.redo", &self.0.redo_label, &self.0.redo_enabled),
        };
        Command::new(id, label.get_ref().clone(), move |_| {
            history.travel(direction)?;
            Ok(())
        })
        .with_label_state(label)
        .with_enabled_state(enabled)
        .group("Edit")
    }
    fn enter(&self, allow_poisoned: bool) -> Result<BusyGuard<'_>, HistoryError> {
        if self.is_busy() {
            return Err(HistoryError::Busy);
        }
        if !allow_poisoned && self.0.core.borrow().poisoned {
            return Err(HistoryError::Poisoned);
        }
        self.0.busy.set(true);
        Ok(BusyGuard(&self.0.busy))
    }
    fn travel(&self, direction: Direction) -> Result<bool, HistoryError> {
        // The guard outlives batch's observer flush, preventing replay feedback from being recorded.
        let _busy = self.enter(false)?;
        batch(|| {
            let edit = {
                let mut core = self.0.core.borrow_mut();
                core.merge_allowed = false;
                match direction {
                    Direction::Undo => core.undo.pop_back(),
                    Direction::Redo => core.redo.pop(),
                }
            };
            let Some(mut edit) = edit else {
                return Ok(false);
            };
            crate::var::defer_flag_reset(&self.0.publication);
            let label = edit.label.clone();
            let outcome = catch_unwind(AssertUnwindSafe(|| edit.apply(direction)));
            let destination = if matches!(&outcome, Ok(Ok(()))) {
                direction.opposite()
            } else {
                direction
            };
            {
                let mut core = self.0.core.borrow_mut();
                match destination {
                    Direction::Undo => core.undo.push_back(edit),
                    Direction::Redo => core.redo.push(edit),
                }
            }
            self.finish(outcome, label, direction).map(|()| true)
        })
    }
    fn retain(&self, edit: Edit) -> Vec<Edit> {
        let mut retired = Vec::new();
        {
            let mut core = self.0.core.borrow_mut();
            retired.append(&mut core.redo);
            if core.capacity == 0 {
                retired.push(edit);
            } else {
                let merge_allowed = core.merge_allowed;
                let previous = core.undo.back_mut().filter(|previous| {
                    merge_allowed
                        && previous
                            .merge_key
                            .as_ref()
                            .zip(edit.merge_key.as_ref())
                            .is_some_and(|(a, b)| a.matches(b))
                });
                if let Some(previous) = previous {
                    previous.append(edit);
                } else {
                    core.undo.push_back(edit);
                }
                if core.undo.len() > core.capacity {
                    retired.extend(core.undo.pop_front());
                }
                core.merge_allowed = true;
            }
        }
        retired
    }
    fn finish(
        &self,
        outcome: Outcome,
        label: String,
        direction: Direction,
    ) -> Result<(), HistoryError> {
        let result = match outcome {
            Ok(Ok(())) => Ok(()),
            Ok(Err(edit::Failure { cause, rollback })) => {
                if rollback.is_empty() {
                    Err(HistoryError::Action {
                        label,
                        direction,
                        cause,
                    })
                } else {
                    self.0.core.borrow_mut().poisoned = true;
                    Err(HistoryError::Rollback {
                        label,
                        direction,
                        cause,
                        rollback,
                    })
                }
            }
            Err(panic) => {
                self.0.core.borrow_mut().poisoned = true;
                self.publish();
                resume_unwind(panic)
            }
        };
        self.publish();
        result
    }
    fn publish(&self) {
        let status = {
            let core = self.0.core.borrow();
            HistoryStatus {
                undo_depth: core.undo.len(),
                redo_depth: core.redo.len(),
                undo_label: core.undo.back().map(|edit| edit.label.clone()),
                redo_label: core.redo.last().map(|edit| edit.label.clone()),
                poisoned: core.poisoned,
            }
        };
        self.0.undo_enabled.set_if_changed(status.can_undo());
        self.0.redo_enabled.set_if_changed(status.can_redo());
        self.0.undo_label.set_if_changed(
            status
                .undo_label
                .as_ref()
                .map_or_else(|| "Undo".into(), |label| format!("Undo {label}")),
        );
        self.0.redo_label.set_if_changed(
            status
                .redo_label
                .as_ref()
                .map_or_else(|| "Redo".into(), |label| format!("Redo {label}")),
        );
        self.0.status.set_if_changed(status);
    }
}

type Outcome = Result<Result<(), edit::Failure>, Box<dyn Any + Send>>;
struct BusyGuard<'a>(&'a Cell<bool>);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}
#[cfg(test)]
mod tests;
