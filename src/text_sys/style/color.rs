//! Owner-scoped currentColor reads without observing unused font metrics.
pub use super::reading::TextStyleScope as TextColorScope;
use super::{reading::Reading, registry::OwnerLayers};
use crate::{Brush, build::BuildContext, ids::ElementId, var::State};

/// A live native color source. Call prepare in the consumer's preparation hook.
/// None means no native ancestor declared a color; retain the consumer's own normal default.
/// This shares the style reader's ancestry/lifetime protocol while projecting only currentColor.
pub struct TextColorReading(Reading<Option<Brush>>);
impl TextColorReading {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        owner: ElementId,
        scope: TextColorScope,
    ) -> anyhow::Result<Self> {
        Self::with_layers(ctx, owner, scope.into())
    }

    pub(super) fn below_overlay(
        ctx: &mut BuildContext,
        owner: ElementId,
        key: u64,
    ) -> anyhow::Result<Self> {
        Self::with_layers(ctx, owner, OwnerLayers::BelowOverlay(key))
    }

    fn with_layers(
        ctx: &mut BuildContext,
        owner: ElementId,
        layers: OwnerLayers,
    ) -> anyhow::Result<Self> {
        Ok(Self(Reading::new(ctx, owner, layers, |sources| {
            Ok(sources
                .iter()
                .find_map(|source| source.get_ref().color.clone()))
        })?))
    }
    pub fn source(&self) -> State<Option<Brush>> {
        self.0.source()
    }
    pub fn is_alive(&self) -> bool {
        self.0.is_alive()
    }
    pub fn prepare(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        self.0.prepare(ctx)
    }
    pub(crate) fn suspend(&self) {
        self.0.suspend();
    }
    pub(crate) fn is_pending(&self) -> bool {
        self.0.is_pending()
    }
}
#[cfg(test)]
mod tests;
