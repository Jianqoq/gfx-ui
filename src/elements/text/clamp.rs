//! Block line clamping is a paint projection of complete prepared source, not re-ellipsizing
//! each paragraph or filling the last row with text pulled from its following soft wrap.
use super::TextAttr;
use crate::rendering::backend::{
    TextContext, TextLayout,
    kurbo::{Point, Rect},
};
use crate::text::TextUnderline;
use cosmic_text::{
    Attrs, Buffer, Cursor, FontSystem, LayoutGlyph, LayoutRun, Metrics, Shaping, Wrap,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Virtual block ellipsis and its unchanged-source cutoff cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLineClampMarker {
    pub bounds: (f32, f32, f32, f32),
    pub cursor: Cursor,
}
#[derive(Default)]
pub(super) struct LineClamp {
    dirty: bool,
    marker: Option<(Attrs<'static>, Buffer)>,
    projection: Option<Projection>,
}
struct Projection {
    line: usize,
    kept: Vec<Range<usize>>,
    info: TextLineClampMarker,
    origin: Point,
    baseline: f32,
}
pub(super) struct MarkerPaint {
    pub layout: TextLayout,
    pub line: usize,
    pub origin: Point,
}
impl LineClamp {
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub(super) fn info(&self) -> Option<TextLineClampMarker> {
        self.projection.as_ref().map(|p| p.info)
    }
    pub(super) fn includes(&self, line: usize, glyph: &LayoutGlyph) -> bool {
        let Some(p) = &self.projection else {
            return true;
        };
        if line != p.line {
            return true;
        }
        let index = p.kept.partition_point(|range| range.end <= glyph.start);
        p.kept
            .get(index)
            .is_some_and(|range| range.start <= glyph.start && range.end >= glyph.end)
    }
    pub(super) fn prepare(
        &mut self,
        fonts: &mut FontSystem,
        source: &Buffer,
        attr: &TextAttr,
        width: f32,
    ) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.projection = None;
        let Some(limit) = attr.ellipsize.get().line_limit() else {
            self.marker = None;
            return;
        };
        let mut runs = tileink::text_layout_runs(source);
        let Some(run) = runs.nth(limit.get() - 1) else {
            return;
        };
        if runs.next().is_none() {
            return;
        }
        let attrs = attr.cosmic_attrs();
        let metrics = Metrics::new(attr.effective_font_size(), attr.effective_line_height());
        let (old_attrs, marker) = self.marker.get_or_insert_with(|| {
            let mut marker = Buffer::new(fonts, metrics);
            marker.set_wrap(Wrap::None);
            marker.set_text("…", &attrs, Shaping::Advanced, None);
            (attrs.clone(), marker)
        });
        marker.set_metrics(metrics);
        if *old_attrs != attrs {
            marker.set_text("…", &attrs, Shaping::Advanced, None);
            *old_attrs = attrs;
        }
        marker.shape_until_scroll(fonts, false);
        let Some(marker_run) = tileink::text_layout_runs(marker).next() else {
            return;
        };
        let advance = marker_run.line_w;
        let mut clusters = clusters(&run);
        clusters.retain(|cluster| {
            if run.rtl {
                cluster.left >= advance
            } else {
                cluster.right <= width - advance
            }
        });
        let x = if run.rtl {
            clusters
                .iter()
                .map(|c| c.left)
                .reduce(f32::min)
                .unwrap_or(width)
                - advance
        } else {
            clusters
                .iter()
                .map(|c| c.right)
                .reduce(f32::max)
                .unwrap_or(0.)
        };
        let origin_y = if run.glyphs.is_empty() {
            run.line_top
        } else {
            run.line_y - marker_run.line_y
        };
        let cursor = tileink::text_hit(
            source,
            if run.rtl { x + advance } else { x },
            run.line_top + run.line_height * 0.5,
        )
        .unwrap_or_else(|| Cursor::new(run.line_i, 0));
        let mut kept: Vec<Range<usize>> = Vec::new();
        for c in clusters {
            if let Some(previous) = kept.last_mut()
                && previous.end == c.start
            {
                previous.end = c.end;
            } else {
                kept.push(c.start..c.end);
            }
        }
        self.projection = Some(Projection {
            line: limit.get() - 1,
            kept,
            info: TextLineClampMarker {
                bounds: (x, run.line_top, advance, run.line_height),
                cursor,
            },
            origin: Point::new(f64::from(x), f64::from(origin_y)),
            baseline: origin_y + marker_run.line_y,
        });
    }
    pub(super) fn paint(
        &mut self,
        fonts: &mut FontSystem,
        context: &mut TextContext,
    ) -> Option<MarkerPaint> {
        let p = self.projection.as_ref()?;
        Some(MarkerPaint {
            line: p.line,
            origin: p.origin,
            layout: context.layout_buffer(fonts, &mut self.marker.as_mut()?.1),
        })
    }
    pub(super) fn underline(&self, underline: TextUnderline) -> Option<Rect> {
        let p = self.projection.as_ref()?;
        let (x, _, width, _) = p.info.bounds;
        let y = p.baseline + underline.offset();
        Some(Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + underline.thickness()),
        ))
    }
}
struct Cluster {
    start: usize,
    end: usize,
    left: f32,
    right: f32,
}
fn clusters(run: &LayoutRun<'_>) -> Vec<Cluster> {
    let mut boundaries: Vec<_> = run.text.grapheme_indices(true).map(|(i, _)| i).collect();
    boundaries.push(run.text.len());
    let mut clusters: Vec<_> = run
        .glyphs
        .iter()
        .map(|glyph| {
            let start = boundaries[boundaries
                .partition_point(|b| *b <= glyph.start)
                .saturating_sub(1)];
            let end = boundaries[boundaries
                .partition_point(|b| *b < glyph.end)
                .min(boundaries.len() - 1)];
            Cluster {
                start,
                end,
                left: glyph.x.min(glyph.x + glyph.w),
                right: glyph.x.max(glyph.x + glyph.w),
            }
        })
        .collect();
    clusters.sort_unstable_by_key(|c| (c.start, c.end));
    let mut result: Vec<Cluster> = Vec::new();
    for c in clusters {
        if let Some(previous) = result.last_mut()
            && c.start < previous.end
        {
            previous.end = previous.end.max(c.end);
            previous.left = previous.left.min(c.left);
            previous.right = previous.right.max(c.right);
        } else {
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        build::Widget,
        elements::Text,
        layout::StyleExt,
        prelude::px,
        testing::{semantic_snapshot, with_build_context},
        text::TextEllipsize,
    };
    use std::num::NonZeroUsize;
    #[test]
    fn projections_keep_complete_graphemes_in_latin_rtl_and_mixed_visual_runs() {
        with_build_context(|ctx| {
            for source in [
                "office e\u{301} 👨‍👩‍👧‍👦 words continue\nTail",
                "אבגדהוז abc e\u{301} טיכלמנסעפצ\nTail",
            ] {
                let mut text = Text::build(ctx).unwrap();
                text.text(source.to_owned())
                    .font_size(14.)
                    .line_height(21.)
                    .ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(1).unwrap()));
                for width in [1., 10., 30., 80., 140.] {
                    text.width(px(width));
                    semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
                    let buffer = text.get_buffer();
                    let run = tileink::text_layout_runs(&buffer).next().unwrap();
                    let projection = text.line_clamp.projection.as_ref().unwrap();
                    let mut boundaries: Vec<_> =
                        run.text.grapheme_indices(true).map(|(i, _)| i).collect();
                    boundaries.push(run.text.len());
                    for range in &projection.kept {
                        assert!(
                            boundaries.contains(&range.start) && boundaries.contains(&range.end)
                        );
                    }
                    for (start, grapheme) in run.text.grapheme_indices(true) {
                        let end = start + grapheme.len();
                        let mut choices = run
                            .glyphs
                            .iter()
                            .filter(|g| g.start < end && g.end > start)
                            .map(|glyph| text.line_clamp.includes(0, glyph));
                        if let Some(first) = choices.next() {
                            assert!(choices.all(|choice| choice == first));
                        }
                    }
                    let (x, _, advance, _) = projection.info.bounds;
                    if run.rtl {
                        assert!(x + advance <= width + 0.001);
                    } else {
                        assert!(x >= 0.);
                    }
                }
            }
        });
    }
}
