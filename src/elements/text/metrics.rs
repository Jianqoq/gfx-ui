//! One font metric policy feeds default-font line boxes and inline font-content geometry.
use super::*;
use cosmic_text::{FontSystem, fontdb};
pub(super) struct FontLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}
impl FontLineMetrics {
    fn height(&self) -> f32 {
        self.ascent + self.descent + self.leading
    }
}
pub(super) fn resolved_font_metrics(
    text: &Text,
    fonts: &mut FontSystem,
) -> Option<FontLineMetrics> {
    let attrs = text.props.attr.cosmic_attrs();
    let id = fonts
        .db()
        .query(&fontdb::Query {
            families: &[attrs.family, cosmic_text::Family::SansSerif],
            weight: attrs.weight,
            stretch: attrs.stretch,
            style: attrs.style,
        })
        .or_else(|| {
            // Generic aliases can be absent despite a prepared fallback face. Reuse it without
            // shaping a probe or changing the text/selection source (same rule as inline geometry).
            let buffer = text.buffer.borrow();
            tileink::text_layout_runs(&buffer)
                .find_map(|run| run.glyphs.first().map(|glyph| glyph.font_id))
        })?;
    let font = fonts.get_font(id, attrs.weight)?;
    let metrics = font.metrics();
    let scale = text.props.attr.effective_font_size() / f32::from(metrics.units_per_em);
    // Shared UI baselines fit font extents in logical units before DPI/affine projection.
    // Authored pixel line heights remain fractional and never pass through this conversion.
    let result = FontLineMetrics {
        ascent: (metrics.ascent * scale).round(),
        descent: (-metrics.descent * scale).round(),
        leading: (metrics.leading * scale).round(),
    };
    (result.ascent.is_finite()
        && result.descent.is_finite()
        && result.leading.is_finite()
        && result.ascent + result.descent > 0.)
        .then_some(result)
}
impl Text {
    /// Use the resolved default font's ascent, descent and leading for the line height.
    /// Resolves after inherited font declarations, during layout preparation. Retires a previous
    /// pixel-height binding; `line_height` or `inherit_text_style` leaves this mode. Explicit
    /// styled-span metrics and devtools pixel overrides retain their own precedence.
    pub fn line_height_normal(&mut self) -> &mut Self {
        self.inheritance.declared |= inheritance::HEIGHT;
        if !self.props.attr.normal_line_height {
            self.props.attr.normal_line_height = true;
            let value = self.props.attr.line_height.get();
            self.props.attr.line_height.set_value(value);
            self.props.base.add_dirty(Self::TEXT_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }
    pub(super) fn resolve_normal_line_height(
        &mut self,
        fonts: &mut FontSystem,
    ) -> anyhow::Result<()> {
        if self.props.attr.normal_line_height && self.props.base.is_dirty(Self::TEXT_DIRTY) {
            let metrics = resolved_font_metrics(self, fonts)
                .filter(|m| m.height().is_finite() && m.height() > 0.)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "normal text line height requires finite, positive resolved font metrics"
                    )
                })?;
            self.props.attr.line_height.replace_local(metrics.height());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
