//! Shadow property ownership. Ordinary rectangles allocate no dormant shadow storage.
use super::{RectShadow, RectShadowLayer};
use crate::{
    Brush,
    var::{Variable, VariableCell},
};
#[derive(Clone)]
pub(crate) enum Shadows {
    Single {
        geometry: VariableCell<RectShadow>,
        color: Variable<Brush>,
    },
    Layers(Variable<Vec<RectShadowLayer>>),
}
impl Shadows {
    pub fn single(shadow: RectShadow, color: Brush) -> Self {
        Self::Single {
            geometry: shadow.into(),
            color: color.into(),
        }
    }
    pub fn single_mut(&mut self) -> (&mut VariableCell<RectShadow>, &mut Variable<Brush>) {
        if !matches!(self, Self::Single { .. }) {
            *self = Self::single(
                RectShadow::new(0.0, 0.0, 0.0),
                Brush::Solid(crate::Color::TRANSPARENT),
            );
        }
        match self {
            Self::Single { geometry, color } => (geometry, color),
            _ => unreachable!(),
        }
    }
    pub fn layers_mut(&mut self) -> &mut Variable<Vec<RectShadowLayer>> {
        if !matches!(self, Self::Layers(_)) {
            *self = Self::Layers(Vec::new().into());
        }
        match self {
            Self::Layers(layers) => layers,
            _ => unreachable!(),
        }
    }
    pub fn first(&self) -> Option<RectShadow> {
        match self {
            Self::Single { geometry, .. } => Some(geometry.get()),
            Self::Layers(layers) => layers.get().first().map(|v| v.shadow),
        }
    }
    /// Borrow colors in paint order: the first authored CSS layer is nearest the viewer.
    /// No per-frame allocation, brush clone or independent scene/layout node is introduced.
    pub fn try_for_each(
        &self,
        mut visit: impl FnMut(RectShadow, &Brush) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        match self {
            Self::Single { geometry, color } => visit(geometry.get(), &color.get()),
            Self::Layers(layers) => {
                for layer in layers.get().iter().rev() {
                    visit(layer.shadow, &layer.color)?;
                }
                Ok(())
            }
        }
    }
    pub fn try_for_each_paint(
        &self,
        mut visit: impl FnMut(RectShadow, &Brush) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.try_for_each(|geometry, color| {
            if geometry.has_paint() {
                visit(geometry, color)
            } else {
                Ok(())
            }
        })
    }
    pub fn any_geometry(&self, mut predicate: impl FnMut(RectShadow) -> bool) -> bool {
        match self {
            Self::Single { geometry, .. } => predicate(geometry.get()),
            Self::Layers(layers) => layers.get().iter().any(|v| predicate(v.shadow)),
        }
    }
    pub fn to_vec(&self) -> Vec<RectShadowLayer> {
        match self {
            Self::Single { geometry, color } => {
                vec![RectShadowLayer::new(geometry.get(), color.get().clone())]
            }
            Self::Layers(layers) => layers.get().clone(),
        }
    }
}
