//! One local selection reading is shared by its background and glyph foreground.
use super::TextSelectionHandle;
use crate::elements::text::paint::Placement;
use crate::{
    Brush, Color,
    core::RenderCtx,
    elements::scene_cache::CachedScene,
    ids::ElementId,
    rendering::backend::{
        Brush as SceneBrush, Canvas, PaintColor,
        kurbo::{Affine, BezPath, Rect, Shape, Vec2},
    },
    text::{TextOverflow, TextSelectionColors, TextUnderlinePaint},
    utils::brush::{sync_image_brush, to_tileink_brush},
};
use smallvec::SmallVec;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::elements::text) struct UnderlineSelection {
    pub line: usize,
    pub left: f64,
    pub right: f64,
}

#[derive(Clone, PartialEq)]
pub(in crate::elements::text) struct SelectionDecoration {
    pub(super) color: Color,
    pub(super) rects: SmallVec<[Rect; 2]>,
}

impl SelectionDecoration {
    pub(in crate::elements::text) fn record(&self, scene: &mut Canvas) {
        let Color { r, g, b, a } = self.color;
        fill_rects(
            scene,
            &self.rects,
            SceneBrush::Solid(PaintColor::from_rgba8(r, g, b, a)),
        );
    }
}

pub(crate) struct PaintReading {
    pub rects: Vec<Rect>,
    pub foreground: Option<Brush>,
    pub(in crate::elements::text) underlines: SmallVec<[UnderlineSelection; 2]>,
    pub(super) brush: Brush,
    pub(in crate::elements::text) decoration: Option<SelectionDecoration>,
}
impl PaintReading {
    pub(in crate::elements::text) fn new(
        handle: &TextSelectionHandle,
        content: Rect,
        overflow: TextOverflow,
        scale: f32,
        placement: Placement,
        defaults: Option<TextSelectionColors>,
        selection_underline: Option<TextUnderlinePaint>,
    ) -> Self {
        let (brush, foreground) = handle.paint_colors(defaults);
        let mut underlines = SmallVec::new();
        let mut decoration_rects = SmallVec::new();
        let selection_underline =
            selection_underline.filter(|paint| paint.underline.thickness() > 0.);
        let clip = (overflow == TextOverflow::Clip).then_some(content);
        let rects: Vec<_> = handle
            .paint_style
            .rects(handle)
            .into_iter()
            .filter_map(|entry| {
                // Selection background and foreground share the glyphs' horizontal origin.
                let rect = snap(
                    entry.rect + Vec2::new(placement.glyph_x_phase, 0.0),
                    f64::from(scale),
                );
                let rect = clip.map_or(rect, |clip| rect.intersect(clip));
                if let (Some(paint), Some((left, right))) = (selection_underline, entry.ink) {
                    let y = f64::from(entry.baseline)
                        + placement.underline_offset(entry.baseline).y
                        + f64::from(paint.underline.offset());
                    let x = |edge| snap_edge(edge + placement.glyph_x_phase, f64::from(scale));
                    let stroke = Rect::new(
                        x(left),
                        y,
                        x(right),
                        y + f64::from(paint.underline.thickness()),
                    );
                    let stroke = clip.map_or(stroke, |clip| stroke.intersect(clip));
                    if stroke.width() > 0. && stroke.height() > 0. {
                        decoration_rects.push(stroke);
                    }
                }
                if foreground.is_some() && rect.width() > 0. {
                    underlines.push(UnderlineSelection {
                        line: entry.line,
                        left: rect.x0,
                        right: rect.x1,
                    });
                }
                (rect.width() > 0. && rect.height() > 0.).then_some(rect)
            })
            .collect();
        let foreground = foreground.filter(|_| !rects.is_empty() || !underlines.is_empty());
        Self {
            rects,
            foreground,
            underlines,
            brush,
            decoration: selection_underline
                .filter(|_| !decoration_rects.is_empty())
                .map(|paint| SelectionDecoration {
                    color: paint.color,
                    rects: decoration_rects,
                }),
        }
    }
}
pub(crate) struct SelectionPaint {
    scene: CachedScene,
    rects: Vec<Rect>,
    brush: Option<Brush>,
    extent: Option<Rect>,
}
impl SelectionPaint {
    pub(crate) fn new() -> Self {
        Self {
            scene: CachedScene::new(1.),
            rects: Vec::new(),
            brush: None,
            extent: None,
        }
    }
    pub(crate) fn record(
        &mut self,
        reading: &PaintReading,
        ctx: &mut RenderCtx<'_>,
        id: ElementId,
        content: Rect,
        transform: Affine,
    ) -> crate::errors::Result<()> {
        let extent = (!matches!(&reading.brush, Brush::Solid(_))).then_some(content);
        let rebuild = self.extent != extent
            || !self.scene.is_ready_for(ctx.target_canvas.scale_factor())
            || self.rects != reading.rects
            || self.brush.as_ref() != Some(&reading.brush);
        if rebuild || ctx.renderer_resources_are_fresh() {
            sync_image_brush(ctx.renderer, &reading.brush)?;
        }
        if rebuild {
            let brush = to_tileink_brush(
                &reading.brush,
                0.,
                0.,
                content.width() as f32,
                content.height() as f32,
            )?;
            self.scene.rebuild_with_size(
                content.width() as f32,
                content.height() as f32,
                ctx.target_canvas.scale_factor(),
                |scene| {
                    fill_rects(scene, &reading.rects, brush);
                    Ok(())
                },
            )?;
            self.extent = extent;
            self.rects.clone_from(&reading.rects);
            self.brush = Some(reading.brush.clone());
        }
        self.scene
            .prepared(ctx.target_canvas.scale_factor())?
            .append_to_transform_slot(ctx, id, 2, transform)
    }
}

fn fill_rects(scene: &mut Canvas, rects: &[Rect], brush: SceneBrush) {
    if rects.is_empty() {
        return;
    }
    // Font overflow and adjacent decoration rows can overlap. Fill their union once.
    let mut path = BezPath::new();
    for rect in rects {
        path.extend(rect.path_elements(0.1));
    }
    scene.push_path(
        path,
        brush,
        Affine::IDENTITY,
        tileink::FillRule::NonZero,
        0.1,
    );
}

// The glyph foreground partitions the same local device-pixel domain. Snap both paint
// edges once; antialiasing an already rasterized highlight creates a second soft fringe.
fn snap(rect: Rect, scale: f64) -> Rect {
    Rect::new(
        snap_edge(rect.x0, scale),
        snap_edge(rect.y0, scale),
        snap_edge(rect.x1, scale),
        snap_edge(rect.y1, scale),
    )
}

fn snap_edge(edge: f64, scale: f64) -> f64 {
    (edge * scale).round() / scale
}
#[cfg(test)]
mod tests;
