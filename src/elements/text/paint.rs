//! Uniform labels keep their compact path; changing glyph ink reuses prepared span glyphs.
use super::selection::{SelectionDecoration, UnderlineSelection};
use crate::elements::pixel_snap::LayoutBaselineGrid;
use crate::rendering::backend::{
    Brush, Canvas, PaintColor, TextLayout, TextLayoutRun,
    kurbo::{Point, Rect, Vec2},
};
use crate::{text::TextSpanPaints, text_sys::decoration::UnderlineFragment};
use smallvec::SmallVec;
mod repaint;
pub(super) use repaint::RepaintableGlyphs;

pub(super) enum PreparedText {
    Uniform(TextLayout),
    Runs(Vec<TextLayoutRun>),
}

pub(super) struct Geometry {
    pub size: (f32, f32),
    pub content: Rect,
    pub placement: Placement,
    pub phase_changed: bool,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Placement {
    pub glyph_x_phase: f64,
    pub baseline_grid: Option<LayoutBaselineGrid>,
}

fn cached_baseline(y: f64) -> f64 {
    let (carry, bin) = cosmic_text::SubpixelBin::new(y.fract() as f32);
    y.trunc() + f64::from(carry) + f64::from(bin.as_float())
}

impl Placement {
    fn glyph_offset(self, baseline: Option<f32>) -> Vec2 {
        let y = self.baseline_grid.zip(baseline).map_or(0., |(grid, line)| {
            // Tileink adds this after preparing the glyph's logical cache phase.
            grid.line_y(line) - cached_baseline(f64::from(line))
        });
        Vec2::new(self.glyph_x_phase, y)
    }

    fn marker_origin(self, marker: &MarkerPosition) -> Point {
        let y = self.baseline_grid.map_or(marker.origin.y, |grid| {
            let marker_local_baseline = f64::from(marker.baseline) - marker.origin.y;
            grid.line_y(marker.baseline) - cached_baseline(marker_local_baseline)
        });
        Point::new(marker.origin.x + self.glyph_x_phase, y)
    }

    pub(super) fn underline_offset(self, baseline: f32) -> Vec2 {
        let y = self
            .baseline_grid
            .map_or(0., |grid| grid.line_y(baseline) - f64::from(baseline));
        Vec2::new(self.glyph_x_phase, y)
    }
}

#[derive(Clone, Copy)]
pub(super) struct MarkerPosition {
    pub line: usize,
    pub origin: Point,
    pub baseline: f32,
}

pub(super) struct MarkerPaint {
    pub layout: TextLayout,
    pub positions: SmallVec<[MarkerPosition; 1]>,
}

pub(super) struct PreparedPaint {
    pub layout: PreparedText,
    pub line_baselines: SmallVec<[f32; 1]>,
    pub brush: Brush,
    pub clip: Option<Rect>,
    pub marker: Option<MarkerPaint>,
    pub paints: TextSpanPaints,
    pub underlines: Vec<UnderlineFragment>,
}
pub(super) struct Highlight<'a> {
    pub brush: &'a Brush,
    pub ranges: &'a [Rect],
    pub underlines: &'a [UnderlineSelection],
}
impl PreparedPaint {
    pub(super) fn record(
        &self,
        scene: &mut Canvas,
        placement: Placement,
        highlight: Option<&Highlight<'_>>,
        glyph_fill: Option<&Brush>,
        decoration: Option<&SelectionDecoration>,
    ) {
        underlines(
            scene,
            &self.underlines,
            &self.brush,
            self.clip,
            placement,
            highlight,
        );
        if let Some(decoration) = decoration {
            decoration.record(scene);
        }
        self.layout
            .record(scene, self, placement, highlight, glyph_fill);
    }
}
impl PreparedText {
    fn record(
        &self,
        scene: &mut Canvas,
        paint: &PreparedPaint,
        placement: Placement,
        highlight: Option<&Highlight<'_>>,
        glyph_fill: Option<&Brush>,
    ) {
        let record = |scene: &mut Canvas, layout: &TextLayout, origin: Point, brush: &Brush| {
            let brush = glyph_fill.unwrap_or(brush);
            if let Some(highlight) = highlight {
                scene.push_text_layout_highlighted(
                    layout,
                    origin,
                    brush.clone(),
                    highlight.brush.clone(),
                    highlight.ranges,
                    paint.clip,
                );
            } else if let Some(clip) = paint.clip {
                scene.push_text_layout_clipped(layout, origin, clip, brush.clone());
            } else {
                scene.push_text_layout(layout, origin, brush.clone());
            }
        };
        match self {
            Self::Uniform(layout) => record(
                scene,
                layout,
                Point::ORIGIN + placement.glyph_offset(None),
                &paint.brush,
            ),
            Self::Runs(runs) => {
                let mut markers = paint
                    .marker
                    .iter()
                    .flat_map(|marker| {
                        marker
                            .positions
                            .iter()
                            .map(|position| (&marker.layout, position))
                    })
                    .peekable();
                for run in runs {
                    while markers
                        .peek()
                        .is_some_and(|(_, position)| position.line < run.line)
                    {
                        let (layout, position) = markers.next().unwrap();
                        record(
                            scene,
                            layout,
                            placement.marker_origin(position),
                            &paint.brush,
                        );
                    }
                    let color = if glyph_fill.is_none() {
                        color_brush(paint.paints.rgba(run.metadata, run.color))
                    } else {
                        None
                    };
                    record(
                        scene,
                        &run.layout,
                        Point::ORIGIN
                            + placement.glyph_offset(paint.line_baselines.get(run.line).copied()),
                        color.as_ref().unwrap_or(&paint.brush),
                    );
                }
                for (layout, position) in markers {
                    record(
                        scene,
                        layout,
                        placement.marker_origin(position),
                        &paint.brush,
                    );
                }
            }
        }
    }
}

fn underline(scene: &mut Canvas, rect: Rect, brush: &Brush, clip: Option<Rect>) {
    let rect = clip.map_or(rect, |clip| rect.intersect(clip));
    if rect.width() > 0. && rect.height() > 0. {
        scene.push_rect(
            rect,
            crate::rendering::backend::Radius::all(0.),
            brush.clone(),
        );
    }
}
fn color_brush(color: Option<[u8; 4]>) -> Option<Brush> {
    color.map(|[r, g, b, a]| Brush::Solid(PaintColor::from_rgba8(r, g, b, a)))
}
fn underlines(
    scene: &mut Canvas,
    entries: &[UnderlineFragment],
    inherited: &Brush,
    clip: Option<Rect>,
    placement: Placement,
    highlight: Option<&Highlight<'_>>,
) {
    for entry in entries {
        let brush = color_brush(entry.color);
        let brush = brush.as_ref().unwrap_or(inherited);
        let rect = entry.rect + placement.underline_offset(entry.baseline);
        let Some(highlight) = highlight else {
            underline(scene, rect, brush, clip);
            continue;
        };
        let rect = clip.map_or(rect, |clip| rect.intersect(clip));
        underline_parts(rect, entry.line, highlight.underlines, |part, selected| {
            underline(
                scene,
                part,
                if selected { highlight.brush } else { brush },
                None,
            );
        });
    }
}

fn underline_parts(
    rect: Rect,
    line: usize,
    selection: &[UnderlineSelection],
    mut paint: impl FnMut(Rect, bool),
) {
    // Horizontal ranges belong to a visual row, even if its underline extends past the
    // selection background. Partition the stroke so transparent ink never blends over it.
    let mut left = rect.x0;
    let start = selection.partition_point(|span| span.line < line);
    for span in selection[start..]
        .iter()
        .take_while(|span| span.line == line)
    {
        let begin = span.left.max(left);
        let end = span.right.min(rect.x1);
        if end <= begin {
            continue;
        }
        if left < begin {
            paint(Rect::new(left, rect.y0, begin, rect.y1), false);
        }
        paint(Rect::new(begin, rect.y0, end, rect.y1), true);
        left = end;
    }
    if left < rect.x1 {
        paint(Rect::new(left, rect.y0, rect.x1, rect.y1), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underline_paint_partitions_selected_ink_by_visual_row_without_overlap() {
        let rect = Rect::new(2., 31., 28., 33.);
        let spans = [
            UnderlineSelection {
                line: 0,
                left: 2.,
                right: 30.,
            },
            UnderlineSelection {
                line: 1,
                left: 7.,
                right: 14.,
            },
            UnderlineSelection {
                line: 1,
                left: 17.,
                right: 32.,
            },
            UnderlineSelection {
                line: 2,
                left: 3.,
                right: 29.,
            },
        ];
        let mut parts = Vec::new();
        underline_parts(rect, 1, &spans, |rect, selected| {
            parts.push((rect, selected))
        });
        assert_eq!(
            parts,
            [
                (Rect::new(2., 31., 7., 33.), false),
                (Rect::new(7., 31., 14., 33.), true),
                (Rect::new(14., 31., 17., 33.), false),
                (Rect::new(17., 31., 28., 33.), true),
            ]
        );
        parts.clear();
        underline_parts(rect, 3, &spans, |rect, selected| {
            parts.push((rect, selected))
        });
        assert_eq!(parts, [(rect, false)]);
    }
}
