use super::{TextStyle, TextStyleInheritance, TextStyleOverlay, overlays::OverlaySlots};
use crate::{
    ids::ElementId,
    layout::{LayoutTree, LayoutTreeScope},
    var::{Derived, State, VarArg},
};
use rustc_hash::FxHashMap;
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

#[derive(Clone, Copy)]
pub(super) enum OwnerLayers {
    All,
    Excluded,
    BelowOverlay(u64),
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct StyleRevision {
    pub version: u64,
    pub has_scopes: bool,
}
#[derive(Clone, Copy)]
pub(crate) enum TextStyleLayer {
    Base,
    Defaults,
    Authored,
}
#[derive(Default)]
struct Declarations {
    base: Option<TextStyleSource>,
    defaults: Option<TextStyleSource>,
    authored: Option<TextStyleSource>,
    overlays: Option<Rc<OverlaySlots>>,
    inheritance: TextStyleInheritance,
}
impl Declarations {
    fn replace(
        &mut self,
        layer: TextStyleLayer,
        source: TextStyleSource,
    ) -> Option<TextStyleSource> {
        match layer {
            TextStyleLayer::Base => self.base.replace(source),
            TextStyleLayer::Defaults => self.defaults.replace(source),
            TextStyleLayer::Authored => self.authored.replace(source),
        }
    }
    fn append_to(&self, sources: &mut Vec<State<TextStyle>>, layers: OwnerLayers) {
        // Closest-first. Reverse overlay applies base, defaults, composition and then authored.
        let cutoff = match layers {
            OwnerLayers::Excluded => return,
            OwnerLayers::All => {
                sources.extend(self.authored.iter().map(|source| source.state.clone()));
                None
            }
            OwnerLayers::BelowOverlay(key) => Some(key),
        };
        if let Some(overlays) = &self.overlays {
            overlays.append_to(sources, cutoff);
        }
        sources.extend(
            self.defaults
                .iter()
                .chain(&self.base)
                .map(|source| source.state.clone()),
        );
    }
    fn has_sources(&self) -> bool {
        self.base.is_some() || self.defaults.is_some() || self.authored.is_some()
    }
}
#[derive(Default)]
pub(crate) struct TextStyleRegistry {
    sources: FxHashMap<ElementId, Declarations>,
    window: Declarations,
    pub revision: Rc<Cell<StyleRevision>>,
}
impl TextStyleRegistry {
    pub fn contains(&self, owner: ElementId) -> bool {
        self.sources.contains_key(&owner)
    }
    pub fn insert(&mut self, owner: ElementId, layer: TextStyleLayer, source: TextStyleSource) {
        let previous = self
            .sources
            .entry(owner)
            .or_default()
            .replace(layer, source);
        self.advance();
        drop(previous);
    }
    pub fn overlay(
        &mut self,
        owner: ElementId,
        window: LayoutTreeScope,
        redraw: Weak<Cell<bool>>,
    ) -> anyhow::Result<TextStyleOverlay> {
        let revision = Rc::downgrade(&self.revision);
        let lease = self
            .sources
            .entry(owner)
            .or_default()
            .overlays
            .get_or_insert_with(Default::default)
            .reserve(owner, window, revision, redraw)?;
        self.advance();
        Ok(lease)
    }

    pub fn insert_window(&mut self, layer: TextStyleLayer, source: TextStyleSource) {
        let previous = self.window.replace(layer, source);
        self.advance();
        drop(previous);
    }
    pub fn inheritance(&self, owner: ElementId) -> TextStyleInheritance {
        self.sources
            .get(&owner)
            .map_or(TextStyleInheritance::default(), |d| d.inheritance)
    }
    pub fn set_inheritance(&mut self, owner: ElementId, inheritance: TextStyleInheritance) {
        // Retain even an empty owner entry after reset: its single teardown lease remains
        // installed, so reset/rebind churn cannot accumulate unmount callbacks.
        self.sources.entry(owner).or_default().inheritance = inheritance;
        self.advance();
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
            has_scopes: !self.sources.is_empty() || self.window.has_sources(),
        });
    }
    pub fn sources(
        &self,
        tree: &LayoutTree,
        owner: ElementId,
    ) -> anyhow::Result<Vec<State<TextStyle>>> {
        self.scoped_sources(tree, owner, OwnerLayers::All)
    }
    pub(super) fn scoped_sources(
        &self,
        tree: &LayoutTree,
        owner: ElementId,
        owner_layers: OwnerLayers,
    ) -> anyhow::Result<Vec<State<TextStyle>>> {
        let mut sources = Vec::new();
        for (index, node) in tree.node(owner)?.ancestors().enumerate() {
            if let Some(declarations) = self.sources.get(&node.id()) {
                let layers = if index == 0 {
                    owner_layers
                } else {
                    OwnerLayers::All
                };
                declarations.append_to(&mut sources, layers);
                // Excluding an owner's style must still honor its physical parent policy.
                // Otherwise component recipe readers and ordinary Text disagree at a Portal.
                if declarations.inheritance == TextStyleInheritance::Window {
                    break;
                }
            }
        }
        self.window.append_to(&mut sources, OwnerLayers::All);
        Ok(sources)
    }
}

// Registry ownership keeps each optional producer alive; Text caches retain only values and
// subscriptions. Layer replacement/unmount releases its resources even with retained Text.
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
