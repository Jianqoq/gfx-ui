//! Optional glyph paint overrides reuse positioned glyphs and original span paint.
use super::{Geometry, Highlight, PreparedPaint};
use crate::{
    Brush,
    core::RenderCtx,
    elements::{
        scene_cache::CachedScene,
        text::selection::{PaintReading, SelectionDecoration, UnderlineSelection},
    },
    rendering::backend::kurbo::Rect,
    text::TextGlyphFill,
    utils::brush::{sync_image_brush, to_tileink_brush},
};
use smallvec::SmallVec;

struct Ink {
    brush: Brush,
    ranges: Vec<Rect>,
    underlines: SmallVec<[UnderlineSelection; 2]>,
    extent: Option<Rect>,
}
pub(in crate::elements::text) struct RepaintableGlyphs {
    prepared: PreparedPaint,
    ink: Option<Ink>,
    glyph_fill: Option<TextGlyphFill>,
    decoration: Option<Box<SelectionDecoration>>,
    dirty: bool,
}
impl RepaintableGlyphs {
    pub(in crate::elements::text) fn new(prepared: PreparedPaint) -> Self {
        Self {
            prepared,
            ink: None,
            glyph_fill: None,
            decoration: None,
            dirty: true,
        }
    }
    pub(in crate::elements::text) fn repaint(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        scene: &mut CachedScene,
        reading: Option<&PaintReading>,
        glyph_fill: Option<TextGlyphFill>,
        geometry: Geometry,
    ) -> crate::errors::Result<()> {
        let (foreground, ranges, underlines) =
            reading.map_or((None, &[][..], &[][..]), |reading| {
                (
                    reading.foreground.as_ref(),
                    reading.rects.as_slice(),
                    reading.underlines.as_slice(),
                )
            });
        let foreground = foreground.filter(|_| !ranges.is_empty() || !underlines.is_empty());
        let extent = foreground
            .filter(|b| !matches!(b, Brush::Solid(_)))
            .map(|_| geometry.content);
        let unchanged = match (&self.ink, foreground) {
            (None, None) => true,
            (Some(old), Some(brush)) => {
                old.brush == *brush
                    && old.ranges == ranges
                    && old.underlines.as_slice() == underlines
                    && old.extent == extent
            }
            _ => false,
        };
        let decoration = reading.and_then(|reading| reading.decoration.as_ref());
        let rebuild = self.dirty
            || geometry.phase_changed
            || !unchanged
            || self.glyph_fill != glyph_fill
            || self.decoration.as_deref() != decoration
            || !scene.is_ready_for(ctx.target_canvas.scale_factor());
        if let Some(brush) = foreground
            && (rebuild || ctx.renderer_resources_are_fresh())
        {
            sync_image_brush(ctx.renderer, brush)?;
        }
        if !rebuild {
            return Ok(());
        }
        let brush = foreground
            .map(|brush| {
                to_tileink_brush(
                    brush,
                    0.,
                    0.,
                    geometry.content.width() as f32,
                    geometry.content.height() as f32,
                )
            })
            .transpose()?;
        let highlight = brush.as_ref().map(|brush| Highlight {
            brush,
            ranges,
            underlines,
        });
        let glyph_brush = glyph_fill.as_ref().map(TextGlyphFill::brush).transpose()?;
        scene.rebuild(
            geometry.size.0,
            geometry.size.1,
            ctx.target_canvas.scale_factor(),
            |scene| {
                self.prepared.record(
                    scene,
                    geometry.placement,
                    highlight.as_ref(),
                    glyph_brush.as_ref(),
                    decoration,
                )
            },
        )?;
        self.ink = foreground.map(|brush| Ink {
            brush: brush.clone(),
            ranges: ranges.to_vec(),
            underlines: SmallVec::from_slice(underlines),
            extent,
        });
        self.glyph_fill = glyph_fill;
        self.decoration = decoration.cloned().map(Box::new);
        self.dirty = false;
        Ok(())
    }
}
