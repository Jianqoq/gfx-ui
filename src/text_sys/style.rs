//! Optional declarations shared by a native subtree, independently of layout/paint decoration.
use crate::{
    Brush,
    text::{Family, FontFeatures, TextAlign, TextEllipsize, TextWeight, TextWrap},
};
mod color;
mod registry;
pub use color::{TextColorReading, TextColorScope};
pub(crate) use registry::{StyleRevision, TextStyleRegistry, TextStyleSource};
/// Inheritable defaults for native Text descendants. None inherits the next outer declaration.
/// Explicit Text setters take priority. These values do not alter container layout or decoration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
    pub family: Option<Family>,
    pub weight: Option<TextWeight>,
    pub letter_spacing: Option<f32>,
    pub font_features: Option<FontFeatures>,
    pub align: Option<TextAlign>,
    pub wrap: Option<TextWrap>,
    pub ellipsize: Option<TextEllipsize>,
    pub color: Option<Brush>,
}
impl TextStyle {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        for (name, value) in [
            ("font size", self.font_size),
            ("line height", self.line_height),
        ] {
            if let Some(value) = value {
                anyhow::ensure!(
                    value.is_finite() && value > 0.0,
                    "inherited text {name} must be finite and positive"
                );
            }
        }
        if let Some(value) = self.letter_spacing {
            anyhow::ensure!(
                value.is_finite(),
                "inherited text letter spacing must be finite"
            );
        }
        Ok(())
    }
    pub(crate) fn overlay(&mut self, inner: &Self) {
        self.font_size = inner.font_size.or(self.font_size);
        self.line_height = inner.line_height.or(self.line_height);
        self.family = inner.family.or(self.family);
        self.weight = inner.weight.or(self.weight);
        self.letter_spacing = inner.letter_spacing.or(self.letter_spacing);
        self.align = inner.align.or(self.align);
        self.wrap = inner.wrap.or(self.wrap);
        self.ellipsize = inner.ellipsize.or(self.ellipsize);
        if let Some(value) = &inner.font_features {
            self.font_features = Some(value.clone());
        }
        if let Some(value) = &inner.color {
            self.color = Some(value.clone());
        }
    }
}
