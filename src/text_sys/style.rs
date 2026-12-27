//! Optional declarations shared by a native subtree, independently of layout/paint decoration.
use crate::{
    Brush, Color,
    text::{
        Family, FontFeatures, TextAlign, TextAlignDirection, TextDirection, TextEllipsize,
        TextUnderlinePaint, TextWeight, TextWrap, TextWrapStyle,
    },
};
use std::sync::Arc;

mod color;
mod line_height;
pub use line_height::TextLineHeight;
#[cfg(test)]
mod layers_tests;
#[cfg(test)]
mod overlay_tests;
mod overlays;
mod reading;
pub use overlays::TextStyleOverlay;
#[cfg(test)]
mod reading_tests;
mod registry;
mod resolved;
#[cfg(test)]
mod window_tests;
pub use color::{TextColorReading, TextColorScope};
pub use reading::TextStyleScope;
pub(crate) use registry::{StyleRevision, TextStyleLayer, TextStyleRegistry, TextStyleSource};
pub use resolved::TextStyleReading;

/// The physical ancestry used for inherited text fields, independently of widget ownership.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextStyleInheritance {
    /// Follow the native widget tree. Generic rendering portals retain this default.
    #[default]
    NativeAncestors,
    /// Keep this owner's declarations, then inherit the explicit window/body text scope.
    /// Use for content physically rendered outside its logical parent's styling subtree.
    Window,
}

/// Paint-only vertical positioning for Text that opts into pixel fitting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBaselineFit {
    /// Fit the content origin as a unit.
    #[default]
    ContentOrigin,
    /// Round each resting absolute baseline in logical pixels, then fit its raster
    /// to the device pixel grid. This keeps CSS label placement at fractional DPI.
    LayoutThenDevice,
}

/// Inherited paint defaults for an existing, visible text selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionColors {
    pub background: Color,
    /// None preserves each original span's foreground.
    pub foreground: Option<Color>,
}

/// Sparse native Text declarations. None continues through same-owner defaults, then ancestors.
/// Explicit Text setters take priority. These values do not alter container layout or decoration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub font_size: Option<f32>,
    pub line_height: Option<TextLineHeight>,
    pub baseline_fit: Option<TextBaselineFit>,
    pub family: Option<Family>,
    pub weight: Option<TextWeight>,
    pub letter_spacing: Option<f32>,
    pub font_features: Option<FontFeatures>,
    /// Locale for a font family's preferred script fallbacks. None inherits from
    /// the next outer declaration, ultimately using the owning window's locale.
    pub fallback_locale: Option<Arc<str>>,
    pub align: Option<TextAlign>,
    pub align_direction: Option<TextAlignDirection>,
    pub direction: Option<TextDirection>,
    pub wrap: Option<TextWrap>,
    pub wrap_style: Option<TextWrapStyle>,
    pub ellipsize: Option<TextEllipsize>,
    pub color: Option<Brush>,
    /// Local selection brush declarations take priority over these colors.
    pub selection_colors: Option<TextSelectionColors>,
    /// Optional replacement for the default palette while the containing window lacks focus.
    pub inactive_selection_colors: Option<TextSelectionColors>,
    /// An extra underline restricted to a visible selected range.
    pub selection_underline: Option<TextUnderlinePaint>,
}
impl TextStyle {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        if let Some(value) = self.font_size {
            anyhow::ensure!(
                value.is_finite() && value > 0.0,
                "inherited text font size must be finite and positive"
            );
        }
        if let Some(value) = self.line_height {
            value.validate()?;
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
        self.baseline_fit = inner.baseline_fit.or(self.baseline_fit);
        self.family = inner.family.or(self.family);
        self.weight = inner.weight.or(self.weight);
        self.letter_spacing = inner.letter_spacing.or(self.letter_spacing);
        self.align = inner.align.or(self.align);
        self.align_direction = inner.align_direction.or(self.align_direction);
        self.direction = inner.direction.or(self.direction);
        self.wrap = inner.wrap.or(self.wrap);
        self.wrap_style = inner.wrap_style.or(self.wrap_style);
        self.ellipsize = inner.ellipsize.or(self.ellipsize);
        self.selection_colors = inner.selection_colors.or(self.selection_colors);
        self.inactive_selection_colors = inner
            .inactive_selection_colors
            .or(self.inactive_selection_colors);
        self.selection_underline = inner.selection_underline.or(self.selection_underline);
        if let Some(value) = &inner.fallback_locale {
            self.fallback_locale = Some(value.clone());
        }
        if let Some(value) = &inner.font_features {
            self.font_features = Some(value.clone());
        }
        if let Some(value) = &inner.color {
            self.color = Some(value.clone());
        }
    }
}
