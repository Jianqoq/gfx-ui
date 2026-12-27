//! One font metric policy feeds default-font line boxes and inline font-content geometry.
use super::*;
use cosmic_text::{FontSystem, fontdb};

#[derive(Clone, Copy)]
pub(crate) struct FontLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}
impl FontLineMetrics {
    pub(super) fn height(&self) -> f32 {
        self.ascent + self.descent + self.leading
    }
}
fn font_id(attrs: &Attrs<'_>, fonts: &FontSystem) -> Option<fontdb::ID> {
    fonts.db().query(&fontdb::Query {
        families: &[attrs.family, cosmic_text::Family::SansSerif],
        weight: attrs.weight,
        stretch: attrs.stretch,
        style: attrs.style,
    })
}
pub(super) fn font_metrics_at(
    id: fontdb::ID,
    attrs: &Attrs<'_>,
    size: f32,
    fonts: &mut FontSystem,
) -> Option<FontLineMetrics> {
    let font = fonts.get_font(id, attrs.weight)?;
    let metrics = font.metrics();
    let scale = size / f32::from(metrics.units_per_em);
    // Share the established logical baseline policy across Text, inline font boxes and spans.
    // Authored pixel heights remain fractional and never pass through this conversion.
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
pub(super) fn font_metrics_for_attrs(
    attrs: &Attrs<'_>,
    size: f32,
    fonts: &mut FontSystem,
) -> Option<FontLineMetrics> {
    font_metrics_at(font_id(attrs, fonts)?, attrs, size, fonts)
}
pub(super) fn resolved_font_metrics(
    text: &Text,
    fonts: &mut FontSystem,
) -> Option<FontLineMetrics> {
    let attrs = text.props.attr.resolved_cosmic_attrs(fonts);
    let id = font_id(&attrs, fonts).or_else(|| {
        // Preserve the prepared fallback without shaping a probe or changing content authority.
        let display_buffer = text.display_buffer();
        let buffer = display_buffer.borrow();
        tileink::text_layout_runs(&buffer)
            .find_map(|run| run.glyphs.first().map(|glyph| glyph.font_id))
    })?;
    font_metrics_at(id, &attrs, text.props.attr.effective_font_size(), fonts)
}
impl BuildContext<'_> {
    /// Measure the horizontal advance of the resolved font's zero glyph.
    ///
    /// This is the CSS-style ch metric: it excludes added letter spacing and has a
    /// half-em fallback if the glyph cannot be measured. Cache it with typography.
    pub fn text_zero_advance(&mut self, style: &crate::text::TextStyle) -> anyhow::Result<f32> {
        style.validate()?;
        let size = style.font_size.unwrap_or(16.);
        let mut attrs = Attrs::new()
            .family(
                style
                    .family
                    .unwrap_or(self.default_font)
                    .at_size(size, self.font_system),
            )
            .weight(style.weight.unwrap_or(TextWeight::NORMAL).to_cosmic());
        let features = style.font_features.as_ref().map(FontFeatures::to_cosmic);
        if let Some(features) = features {
            attrs = attrs.font_features(features);
        }
        font_matching::resolve_weight(&mut attrs, self.font_system);
        let mut buffer = Buffer::new(self.font_system, cosmic_text::Metrics::new(size, size));
        buffer.set_text("0", &attrs, cosmic_text::Shaping::Advanced, None);
        buffer.shape_until_scroll(self.font_system, false);
        Ok(buffer
            .layout_runs()
            .next()
            .and_then(|run| run.glyphs.first().map(|glyph| glyph.w))
            .filter(|advance| advance.is_finite() && *advance > 0.)
            .unwrap_or(size * 0.5))
    }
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
