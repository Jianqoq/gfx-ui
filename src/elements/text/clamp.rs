//! Block line clamping is a paint projection of complete prepared source, not re-ellipsizing
//! each paragraph or filling the last row with text pulled from its following soft wrap.
use super::{
    flow::Config,
    paint::{MarkerPaint, MarkerPosition},
    visual_clusters,
};
use crate::rendering::backend::{
    TextContext,
    kurbo::{Point, Rect},
};
use crate::text::TextUnderline;
use cosmic_text::{
    Attrs, Buffer, Cursor, FontSystem, LayoutGlyph, LayoutLine, LayoutRun, ShapeLine, Shaping, Wrap,
};
use std::ops::Range;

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
    paragraph: usize,
    row: usize,
    prefix: usize,
    kept: Vec<Range<usize>>,
    info: TextLineClampMarker,
    origin: Point,
    baseline: f32,
}
impl LineClamp {
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
        self.projection = None;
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
        visual_clusters::includes(&p.kept, glyph)
    }
    pub(super) fn prepare_using<'a>(
        &mut self,
        fonts: &mut FontSystem,
        source: &'a Buffer,
        config: &Config,
        width: f32,
        row: impl Fn(usize, usize) -> Option<&'a LayoutLine>,
    ) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.projection = None;
        let Some(limit) = config.ellipsize.line_limit() else {
            self.marker = None;
            return;
        };
        let mut runs = tileink::text_layout_runs_by(source, &row);
        let Some(run) = runs.nth(limit.get() - 1) else {
            return;
        };
        if runs.next().is_none() {
            return;
        }
        let attrs = config.attrs.clone();
        let metrics = config.metrics;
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
        marker.set_direction(if run.rtl {
            cosmic_text::Direction::RightToLeft
        } else {
            cosmic_text::Direction::LeftToRight
        });
        marker.shape_until_scroll(fonts, false);
        let Some(marker_run) = tileink::text_layout_runs(marker).next() else {
            return;
        };
        let advance = marker_run.line_w;
        let mut clusters = visual_clusters::clusters(&run);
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
        let cursor = tileink::text_hit_runs(
            tileink::text_layout_runs_by(source, &row),
            if run.rtl { x + advance } else { x },
            run.line_top + run.line_height * 0.5,
        )
        .unwrap_or_else(|| Cursor::new(run.line_i, 0));
        self.projection = Some(Projection {
            line: limit.get() - 1,
            paragraph: run.line_i,
            row: (0..)
                .map_while(|index| row(run.line_i, index))
                .position(|layout| std::ptr::eq(layout.glyphs.as_slice(), run.glyphs))
                .unwrap_or(0),
            prefix: run
                .glyphs
                .iter()
                .map(|glyph| glyph.start)
                .min()
                .unwrap_or(run.text.len()),
            kept: visual_clusters::ranges(clusters),
            info: TextLineClampMarker {
                bounds: (x, run.line_top, advance, run.line_height),
                cursor,
            },
            origin: Point::new(f64::from(x), f64::from(origin_y)),
            baseline: origin_y + marker_run.line_y,
        });
    }
    pub(super) fn boundary(&self) -> Option<(usize, usize)> {
        self.projection.as_ref().map(|p| (p.paragraph, p.row))
    }
    /// Project cached shaped words rather than shaping a rewritten logical prefix. This also
    /// retains the whitespace consumed by earlier soft wraps and the paragraph's original bidi.
    pub(super) fn shape(&self, source: &ShapeLine, end: usize) -> Option<ShapeLine> {
        let p = self.projection.as_ref()?;
        let marker = self.marker.as_ref()?.1.lines.first()?.shape_opt()?;
        Some(super::flow::ellipsis::visible_shape(
            source, p.prefix, &p.kept, marker, end,
        ))
    }
    pub(super) fn source_lines(&self, source: &[LayoutLine]) -> Option<Vec<LayoutLine>> {
        let p = self.projection.as_ref()?;
        let mut lines = source.get(..=p.row)?.to_vec();
        let line = lines.last_mut()?;
        super::flow::retain_glyphs(line, |glyph| self.includes(p.line, glyph));
        let left = line
            .glyphs
            .iter()
            .map(|g| g.x)
            .reduce(f32::min)
            .unwrap_or(p.info.bounds.0);
        let right = line
            .glyphs
            .iter()
            .map(|g| g.x + g.w)
            .reduce(f32::max)
            .unwrap_or(p.info.bounds.0);
        line.w = right.max(p.info.bounds.0 + p.info.bounds.2) - left.min(p.info.bounds.0);
        Some(lines)
    }
    /// Virtual zero-length marker clusters are private to line breaking. The prepared view keeps
    /// original source clusters; marker hit/paint remains owned by the existing clamp surface.
    pub(super) fn take_marker(&mut self, lines: &mut [LayoutLine], end: usize) {
        let Some(p) = &mut self.projection else {
            return;
        };
        let Some(last) = lines.last_mut() else {
            return;
        };
        let Some(x) = last
            .glyphs
            .iter()
            .filter(|g| g.start == end && g.end == end)
            .map(|g| g.x)
            .reduce(f32::min)
        else {
            return;
        };
        super::flow::retain_glyphs(last, |g| g.start != end || g.end != end);
        p.info.bounds.0 = x;
    }
    pub(super) fn place_marker<'a>(&mut self, mut runs: impl Iterator<Item = LayoutRun<'a>>) {
        let Some(p) = &mut self.projection else {
            return;
        };
        let Some(run) = runs.nth(p.line) else {
            return;
        };
        let marker_y = self
            .marker
            .as_ref()
            .and_then(|(_, marker)| tileink::text_layout_runs(marker).next())
            .map_or(0.0, |run| run.line_y);
        p.info.bounds.1 = run.line_top;
        p.info.bounds.3 = run.line_height;
        p.origin = Point::new(f64::from(p.info.bounds.0), f64::from(run.line_y - marker_y));
        p.baseline = run.line_y;
    }
    pub(super) fn paint(
        &mut self,
        fonts: &mut FontSystem,
        context: &mut TextContext,
    ) -> Option<MarkerPaint> {
        let p = self.projection.as_ref()?;
        Some(MarkerPaint {
            positions: smallvec::SmallVec::from([MarkerPosition {
                line: p.line,
                origin: p.origin,
                baseline: p.baseline,
            }]),
            layout: context.layout_buffer(fonts, &mut self.marker.as_mut()?.1),
        })
    }
    pub(super) fn underline(&self, underline: TextUnderline) -> Option<(usize, f32, Rect)> {
        let p = self.projection.as_ref()?;
        let (x, _, width, _) = p.info.bounds;
        let y = p.baseline + underline.offset();
        Some((
            p.line,
            p.baseline,
            Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + width),
                f64::from(y + underline.thickness()),
            ),
        ))
    }
}
#[cfg(test)]
mod tests {
    use crate::{
        build::Widget,
        elements::Text,
        layout::StyleExt,
        prelude::px,
        testing::{semantic_snapshot, with_build_context},
        text::TextEllipsize,
    };
    use std::num::NonZeroUsize;
    use unicode_segmentation::UnicodeSegmentation;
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
                    let flow = text.flow.borrow();
                    let projection = flow.clamp.projection.as_ref().unwrap();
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
                            .map(|glyph| flow.clamp.includes(0, glyph));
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
