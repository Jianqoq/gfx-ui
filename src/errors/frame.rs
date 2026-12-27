//! Sticky, owner-scoped failures from synchronous reactive observers.
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
    sync::Arc,
};

use super::{AppError, Result, TeardownErrors};

struct Failure {
    owner: Weak<()>,
    error: Arc<AppError>,
}

/// One window's active reactive failures, in first-publication order.
#[derive(Default)]
pub(crate) struct FrameErrors(Rc<RefCell<Vec<Failure>>>);

impl FrameErrors {
    pub(crate) fn reporter(&self, redraw: Rc<Cell<bool>>) -> FrameErrorReporter {
        FrameErrorReporter(Rc::new(Owner {
            identity: Rc::new(()),
            failures: self.0.clone(),
            redraw,
        }))
    }

    pub(crate) fn check(&self) -> Result<()> {
        let active = self
            .0
            .borrow()
            .iter()
            .map(|failure| failure.error.clone())
            .collect::<Vec<_>>();
        let mut errors = TeardownErrors::default();
        for error in active {
            errors.record_error(anyhow::Error::new(SharedFrameError(error)).into());
        }
        errors.finish()
    }
}

/// Reports a component's reactive failure at the frame/automation boundary.
///
/// Observers cannot return `Result`. Report their actual error here and clear it only after a
/// successful source update. Failed frames stay failed until recovery; cloning shares one owner,
/// and dropping its final handle retires only that owner's failure. Handles stay on the UI thread.
#[derive(Clone)]
pub struct FrameErrorReporter(Rc<Owner>);

impl FrameErrorReporter {
    /// Create an independent failure owner in the same window.
    ///
    /// Use this when replacing a model or operation outside a BuildContext. Clearing or dropping
    /// either owner never clears the other's error; cloning still shares the existing owner.
    pub fn new_owner(&self) -> Self {
        Self(Rc::new(Owner {
            identity: Rc::new(()),
            failures: self.0.failures.clone(),
            redraw: self.0.redraw.clone(),
        }))
    }

    /// Check this owner's active failure before an imperative component operation.
    pub fn check(&self) -> Result<()> {
        let owner = Rc::downgrade(&self.0.identity);
        let error = self
            .0
            .failures
            .borrow()
            .iter()
            .find(|failure| failure.owner.ptr_eq(&owner))
            .map(|failure| failure.error.clone());
        match error {
            Some(error) => Err(anyhow::Error::new(SharedFrameError(error)).into()),
            None => Ok(()),
        }
    }

    pub fn report(&self, error: impl Into<AppError>) {
        let error = Arc::new(error.into());
        let owner = Rc::downgrade(&self.0.identity);
        let previous = {
            let mut failures = self.0.failures.borrow_mut();
            if let Some(failure) = failures
                .iter_mut()
                .find(|failure| failure.owner.ptr_eq(&owner))
            {
                Some(std::mem::replace(&mut failure.error, error))
            } else {
                failures.push(Failure { owner, error });
                None
            }
        };
        self.0.redraw.set(true);
        // An authored error may have a reentrant destructor. Never retire it under the registry borrow.
        drop(previous);
    }

    pub fn clear(&self) {
        self.0.clear();
    }
}

struct Owner {
    identity: Rc<()>,
    failures: Rc<RefCell<Vec<Failure>>>,
    redraw: Rc<Cell<bool>>,
}

impl Owner {
    fn clear(&self) {
        let owner = Rc::downgrade(&self.identity);
        let retired = {
            let mut failures = self.failures.borrow_mut();
            failures
                .iter()
                .position(|failure| failure.owner.ptr_eq(&owner))
                .map(|index| failures.remove(index))
        };
        if retired.is_some() {
            self.redraw.set(true);
        }
        drop(retired);
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.clear();
    }
}

#[derive(Debug)]
pub(super) struct SharedFrameError(pub(super) Arc<AppError>);

impl fmt::Display for SharedFrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl std::error::Error for SharedFrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}
