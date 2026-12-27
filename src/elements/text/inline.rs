//! Font-content boxes share prepared source widths and UI baselines, not selection leading.
use super::metrics::resolved_font_metrics;
use super::{Text, TextRangeGeometry, TextSelection, selection};
use crate::rendering::backend::kurbo::Affine;
use cosmic_text::FontSystem;
impl Text {
    /// Inline owner font-content fragments before clipping, through the current complete affine.
    /// Font metrics use this Text's resolved default family, size and weight. Larger styled child
    /// glyphs affect the prepared line baseline, not their owner's font box. Use the same font
    /// system that prepared this Text; this only reads cached faces and never shapes or edits it.
    pub fn inline_range_geometry(
        &self,
        range: TextSelection,
        fonts: &mut FontSystem,
    ) -> Option<TextRangeGeometry> {
        if !self.prepared_geometry_is_ready() {
            return None;
        }
        let transform = self.content_transform();
        self.inverse_content_transform()?;
        let mut extents = None;
        let rects = selection::range_rects_with_metrics(
            &self.display_buffer().borrow(),
            Some(&self.flow.borrow()),
            self.display_range(range)?,
            Affine::IDENTITY,
            |run| {
                let (ascent, descent) = match extents {
                    Some(value) => value,
                    None => {
                        let metrics = resolved_font_metrics(self, fonts)?;
                        let value = (metrics.ascent, metrics.descent);
                        extents = Some(value);
                        value
                    }
                };
                Some((run.line_y - ascent, ascent + descent))
            },
        )?;
        Some(TextRangeGeometry { transform, rects })
    }
}
