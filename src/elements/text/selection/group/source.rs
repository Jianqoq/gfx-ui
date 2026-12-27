//! Structural retirement and known source edits preserve unrelated native leaf selections.
use super::*;
impl TextSelectionGroup {
    /// Retire an existing native owner immediately, retaining surviving endpoints.
    pub fn remove_member(&self, id: ElementId) -> bool {
        let next = {
            let state = self.0.state.borrow();
            if !state.indices.contains_key(&id) {
                return false;
            }
            state
                .members
                .iter()
                .filter(|m| m.id != id)
                .cloned()
                .collect()
        };
        self.replace_members(next)
            .expect("a subset of unique native members remains valid");
        true
    }
    /// Reconcile known source edits without republishing unrelated leaf ranges.
    /// Retired IDs are ignored. Invalid endpoints still clear the entire invalid selection.
    pub fn reconcile_members(&self, members: impl IntoIterator<Item = ElementId>) {
        let pending = {
            let mut state = self.0.state.borrow_mut();
            let ordered = state.range.and_then(|range| state.ordered(range).ok());
            if state.range.is_some() && ordered.is_none() {
                state.range = None;
                Some((
                    self.advance(),
                    state.projections(0..state.members.len(), None),
                ))
            } else if let Some(ordered) = ordered {
                let mut indices: Vec<_> = members
                    .into_iter()
                    .filter_map(|id| state.indices.get(&id).copied())
                    .filter(|index| (ordered.first..=ordered.last).contains(index))
                    .collect();
                indices.sort_unstable();
                indices.dedup();
                (!indices.is_empty())
                    .then(|| (self.advance(), state.projections(indices, Some(ordered))))
            } else {
                None
            }
        };
        if let Some((generation, projections)) = pending {
            self.publish(generation, projections);
        } else {
            self.refresh_commands(self.0.generation.get());
        }
    }
}
