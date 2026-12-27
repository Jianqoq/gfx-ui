//! Allocation ownership for lexical construction scopes, independent of candidate isolation.
use super::*;

#[derive(Default)]
pub(super) struct ConstructionLog {
    depth: usize,
    created: Vec<ElementId>,
}

pub(crate) struct ConstructionScope {
    start: usize,
}

impl ConstructionLog {
    pub(super) fn record(&mut self, id: ElementId) {
        if self.depth != 0 {
            self.created.push(id);
        }
    }
}

impl LayoutTree {
    pub(crate) fn begin_construction(&mut self) -> ConstructionScope {
        let scope = ConstructionScope {
            start: self.construction.created.len(),
        };
        self.construction.depth += 1;
        scope
    }

    pub(crate) fn construction_nodes(&self, scope: &ConstructionScope) -> Vec<ElementId> {
        self.construction.created[scope.start..].to_vec()
    }

    pub(crate) fn construction_node_count(&self, scope: &ConstructionScope) -> usize {
        self.construction.created.len() - scope.start
    }

    pub(crate) fn finish_construction(&mut self) {
        // Only the private BuildContext guard closes scopes. Lexical nesting bounds this depth
        // by the call stack, and its Drop runs on every return or unwind.
        self.construction.depth -= 1;
        if self.construction.depth == 0 {
            self.construction.created.clear();
        }
    }
}
