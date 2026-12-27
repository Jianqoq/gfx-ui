use super::TextStyle;
use crate::{
    ids::ElementId,
    layout::LayoutTree,
    var::{Derived, State, VarArg},
};
use fxhash::FxHashMap;
use std::{cell::Cell, rc::Rc};
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct StyleRevision {
    pub version: u64,
    pub has_scopes: bool,
}
#[derive(Default)]
pub(crate) struct TextStyleRegistry {
    sources: FxHashMap<ElementId, TextStyleSource>,
    pub revision: Rc<Cell<StyleRevision>>,
}
impl TextStyleRegistry {
    pub fn contains(&self, owner: ElementId) -> bool {
        self.sources.contains_key(&owner)
    }
    pub fn insert(&mut self, owner: ElementId, source: TextStyleSource) {
        let previous = self.sources.insert(owner, source);
        self.advance();
        drop(previous);
    }
    pub fn remove(&mut self, owner: ElementId) {
        let previous = self.sources.remove(&owner);
        if previous.is_some() {
            self.advance();
        }
        drop(previous);
    }
    fn advance(&self) {
        self.revision.set(StyleRevision {
            version: self.revision.get().version.wrapping_add(1),
            has_scopes: !self.sources.is_empty(),
        });
    }
    pub fn sources(
        &self,
        tree: &LayoutTree,
        owner: ElementId,
    ) -> anyhow::Result<Vec<State<TextStyle>>> {
        self.scoped_sources(tree, owner, true)
    }
    pub(super) fn scoped_sources(
        &self,
        tree: &LayoutTree,
        owner: ElementId,
        include_owner: bool,
    ) -> anyhow::Result<Vec<State<TextStyle>>> {
        Ok(tree
            .node(owner)?
            .ancestors()
            .skip(usize::from(!include_owner))
            .filter_map(|node| {
                self.sources
                    .get(&node.id())
                    .map(|source| source.state.clone())
            })
            .collect())
    }
}

// Registry ownership keeps an optional producer alive; Text caches retain only its value and
// subscriptions. Rebinding/unmount releases captured application resources even with retained Text.
pub(crate) struct TextStyleSource {
    pub state: State<TextStyle>,
    _producer: Option<Derived<TextStyle>>,
}
impl<'a> From<VarArg<'a, TextStyle>> for TextStyleSource {
    fn from(source: VarArg<'a, TextStyle>) -> Self {
        match source {
            VarArg::Value(value) => Self {
                state: State::new(value),
                _producer: None,
            },
            VarArg::State(state) => Self {
                state: state.clone(),
                _producer: None,
            },
            VarArg::StateVal(producer) => Self {
                state: producer.as_state().clone(),
                _producer: Some(producer),
            },
        }
    }
}
