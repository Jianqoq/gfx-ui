//! Read-only, opt-in projection of committed structural child order.
use super::DynChildId;
use crate::var::{State, WatchHandle};
#[derive(Clone)]
pub struct DynChildOrder {
    state: State<Vec<DynChildId>>,
}
impl DynChildOrder {
    pub(super) fn new(ids: impl IntoIterator<Item = DynChildId>) -> Self {
        Self {
            state: State::new(ids.into_iter().collect()),
        }
    }
    /// Stable IDs in committed layout order; queued reservations do not appear here.
    pub fn get(&self) -> Vec<DynChildId> {
        self.state.get_ref().clone()
    }
    /// Observe successful structural commits. Initial observation is explicit via get().
    /// The callback receives the authoritative snapshot and must not borrow/mutate live widgets.
    pub fn watch(&self, callback: impl Fn(&[DynChildId]) + 'static) -> WatchHandle {
        let state = self.state.clone();
        self.state.watch(move || callback(&state.get_ref()))
    }
    pub(super) fn publish(&self, ids: impl IntoIterator<Item = DynChildId>) {
        let ids = ids.into_iter().collect::<Vec<_>>();
        if self.state.get_ref().as_slice() != ids.as_slice() {
            self.state.set(ids);
        }
    }
}
