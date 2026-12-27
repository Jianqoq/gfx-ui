//! Presentation changes have a UI-thread-local clock, independent of Taffy generations.
use std::cell::Cell;
thread_local! {static REVISION:Cell<u64>=const{Cell::new(0)};}
pub(super) fn revision() -> u64 {
    REVISION.get()
}
pub(super) fn changed() {
    REVISION.set(REVISION.get().wrapping_add(1));
}
