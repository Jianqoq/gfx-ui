//! Prepared highlight extents. Fonts are read here, never while dragging a selection.
use super::{TextSelectionHandle, caret, cursor_is_valid, ordered_range};
use crate::{
    elements::text::{
        Text,
        metrics::{font_metrics_at, resolved_font_metrics},
    },
    rendering::backend::kurbo::Rect,
};
use cosmic_text::{AttrsOwned, Buffer, FontSystem, Metrics, Shaping};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextSelectionBox {
    /// Cover the prepared line plus font overflow. Used by document text and multiline editors.
    #[default]
    Line,
    /// Cover font ascent/descent at the prepared baseline. Used by single-line editors.
    Font,
}
struct Row {
    line: (f64, f64),
    font: (f64, f64),
    end: usize,
    hard: bool,
    edge: f64,
    gap: f64,
    hanging: Vec<Hanging>,
}
struct Hanging {
    start: usize,
    end: usize,
    edge: f64,
    width: f64,
}
#[derive(Clone, Copy)]
pub(super) struct PaintRect {
    pub line: usize,
    pub baseline: f32,
    pub rect: Rect,
    pub ink: Option<(f64, f64)>,
}
#[derive(Default)]
pub(super) struct Prepared {
    revision: Option<u64>,
    rows: Vec<Row>,
}
impl Prepared {
    pub(super) fn prepare(&mut self, text: &Text, fonts: &mut FontSystem) {
        let flow = text.flow.borrow();
        if !flow.is_ready() || self.revision == Some(flow.revision()) {
            return;
        }
        let display = text.display_buffer();
        let buffer = display.borrow();
        let default = resolved_font_metrics(text, fonts).map(|m| (m.ascent, m.descent));
        let mut faces = HashMap::new();
        let mut spaces = HashMap::new();
        self.rows.clear();
        let mut blanks: HashMap<usize, Vec<&cosmic_text::ShapeGlyph>> = HashMap::new();
        let mut runs = flow.runs(&buffer).peekable();
        while let Some(run) = runs.next() {
            let mut extents = default;
            for glyph in run.glyphs {
                let key = (
                    glyph.font_id,
                    glyph.font_weight.0,
                    glyph.font_size.to_bits(),
                );
                let metrics = faces.entry(key).or_insert_with(|| {
                    let mut attrs = buffer.lines[run.line_i].attrs_list().get_span(glyph.start);
                    attrs.weight = glyph.font_weight;
                    font_metrics_at(glyph.font_id, &attrs, glyph.font_size, fonts)
                        .map(|m| (m.ascent, m.descent))
                });
                if let Some((a, d)) = *metrics {
                    extents =
                        Some(extents.map_or((a, d), |(old_a, old_d)| (old_a.max(a), old_d.max(d))));
                }
            }
            let baseline = f64::from(run.line_y);
            let line = (
                f64::from(run.line_top),
                f64::from(run.line_top + run.line_height),
            );
            let font = extents.map_or(line, |(a, d)| {
                (baseline - f64::from(a), baseline + f64::from(d))
            });
            let last = run.glyphs.iter().max_by_key(|glyph| glyph.end);
            let end = last.map_or(0, |g| g.end);
            // Official Word/WordOrGlyph layout omits a trailing blank word. Keep its
            // source selection using original cached ShapeGlyph advances, without reflow.
            let logical_end = runs
                .peek()
                .filter(|next| next.line_i == run.line_i)
                .and_then(|next| next.glyphs.iter().map(|g| g.start).min())
                .filter(|&next| next >= end)
                .unwrap_or(end);
            let mut hanging: Vec<_> = if logical_end > end {
                let omitted = blanks.entry(run.line_i).or_insert_with(|| {
                    let mut glyphs: Vec<_> = buffer.lines[run.line_i]
                        .shape_opt()
                        .into_iter()
                        .flat_map(|shape| &shape.spans)
                        .flat_map(|span| &span.words)
                        .filter(|word| word.blank)
                        .flat_map(|word| &word.glyphs)
                        .collect();
                    glyphs.sort_unstable_by_key(|g| g.start);
                    glyphs
                });
                let omitted = &omitted[omitted.partition_point(|g| g.end <= end)..];
                let omitted = omitted
                    .iter()
                    .copied()
                    .take_while(|g| g.start < logical_end);
                omitted
                    .filter(|g| g.start >= end && g.end <= logical_end)
                    .map(|g| Hanging {
                        start: g.start,
                        end: g.end,
                        edge: 0.,
                        width: f64::from(g.width(buffer.metrics().font_size)),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let attr_at = hanging
                .last()
                .map(|g| g.start)
                .or_else(|| last.map(|g| g.start))
                .unwrap_or(0);
            let attrs = buffer.lines[run.line_i].attrs_list().get_span(attr_at);
            let mut attrs = AttrsOwned::new(&attrs);
            // Ink and application metadata cannot change the advance of a space.
            attrs.color_opt = None;
            attrs.metadata = 0;
            attrs.text_decoration = Default::default();
            attrs.metrics_opt.get_or_insert(buffer.metrics().into());
            let gap = *spaces
                .entry(attrs.clone())
                .or_insert_with(|| space_advance(&attrs, buffer.metrics(), fonts));
            let edge = if run.glyphs.is_empty() {
                caret::empty_x(&buffer, &run)
            } else if run.rtl {
                run.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min)
            } else {
                run.glyphs
                    .iter()
                    .map(|g| g.x + g.w)
                    .fold(f32::NEG_INFINITY, f32::max)
            };
            let mut edge = f64::from(edge);
            for space in &mut hanging {
                space.edge = edge;
                edge += if run.rtl { -space.width } else { space.width };
            }
            self.rows.push(Row {
                line,
                font,
                end: logical_end,
                hard: logical_end == run.text.len(),
                edge,
                gap: f64::from(gap),
                hanging,
            });
        }
        self.revision = Some(flow.revision());
    }
    pub(super) fn rects(&self, handle: &TextSelectionHandle) -> Vec<PaintRect> {
        let flow = handle.flow.borrow();
        if !handle.is_visible()
            || !flow.is_ready()
            || self.revision != Some(flow.revision())
            || handle.hit_layout.get_val().inverse.is_none()
        {
            return Vec::new();
        }
        let Some((display, range)) = handle.visual_range(handle.get()) else {
            return Vec::new();
        };
        let buffer = display.borrow();
        let Some((start, end)) = ordered_range(range) else {
            return Vec::new();
        };
        if !cursor_is_valid(&buffer, start) || !cursor_is_valid(&buffer, end) {
            return Vec::new();
        }
        let mut rects = Vec::new();
        for (line, (run, row)) in flow.runs(&buffer).zip(&self.rows).enumerate() {
            if run.line_i < start.line || run.line_i > end.line {
                continue;
            }
            let (top, bottom) = match handle.paint_box() {
                TextSelectionBox::Line => (row.line.0.min(row.font.0), row.line.1.max(row.font.1)),
                TextSelectionBox::Font => row.font,
            };
            let first = rects.len();
            let mut push = |left, right, paints_ink: bool| {
                rects.push(PaintRect {
                    line,
                    baseline: run.line_y,
                    rect: Rect::new(left, top, right, bottom),
                    ink: paints_ink.then_some((left, right)),
                })
            };
            for (x, width) in run.highlight(start, end) {
                push(f64::from(x), f64::from(x + width), true);
            }
            for space in &row.hanging {
                let cluster = &run.text[space.start..space.end];
                let count = cluster.graphemes(true).count().max(1);
                let width = space.width / count as f64;
                for (i, (byte, c)) in cluster.grapheme_indices(true).enumerate() {
                    if (start.line < run.line_i || space.start + byte + c.len() > start.index)
                        && (end.line > run.line_i || space.start + byte < end.index)
                    {
                        let edge = space.edge
                            + if run.rtl {
                                -(i as f64) * width
                            } else {
                                (i as f64) * width
                            };
                        let other = edge + if run.rtl { -width } else { width };
                        push(edge.min(other), edge.max(other), true);
                    }
                }
            }
            // Only a range crossing this visual row owns the line-end gap. Starting at a soft
            // wrap belongs to the next row; starting at a hard break still selects its newline.
            let begins = start.line < run.line_i
                || start.index < row.end
                || row.hard && start.index == row.end;
            let continues = begins && (end.line > run.line_i || end.index > row.end);
            if continues && row.gap > 0. {
                let (left, right) = if run.rtl {
                    (row.edge - row.gap, row.edge)
                } else {
                    (row.edge, row.edge + row.gap)
                };
                // The synthetic background gap is not selected text decoration.
                push(left, right, false);
            }
            merge_row(&mut rects, first);
        }
        rects
    }
}
fn merge_row(rects: &mut Vec<PaintRect>, first: usize) {
    rects[first..].sort_unstable_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
    let mut write = first;
    for i in first..rects.len() {
        let rect = rects[i];
        if write > first && rects[write - 1].rect.x1 >= rect.rect.x0 {
            let previous = &mut rects[write - 1];
            previous.rect.x1 = previous.rect.x1.max(rect.rect.x1);
            if let Some((left, right)) = rect.ink {
                previous.ink = Some(
                    previous
                        .ink
                        .map_or((left, right), |(a, b)| (a.min(left), b.max(right))),
                );
            }
        } else {
            rects[write] = rect;
            write += 1;
        }
    }
    rects.truncate(write);
}
fn space_advance(attrs: &AttrsOwned, metrics: Metrics, fonts: &mut FontSystem) -> f32 {
    let metrics = attrs.metrics_opt.map(Into::into).unwrap_or(metrics);
    let mut probe = Buffer::new(fonts, metrics);
    probe.set_text(" ", &attrs.as_attrs(), Shaping::Advanced, None);
    probe.shape_until_scroll(fonts, false);
    probe
        .layout_runs()
        .next()
        .map_or(0., |r| r.glyphs.iter().map(|g| g.w).sum())
}
#[derive(Default)]
pub(super) struct PaintState {
    extent: Cell<TextSelectionBox>,
    geometry: RefCell<Option<Box<Prepared>>>,
}
impl PaintState {
    pub(super) fn rects(&self, handle: &TextSelectionHandle) -> Vec<PaintRect> {
        self.geometry
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |g| g.rects(handle))
    }
}
impl Text {
    /// Set only the selection's paint extent; logical range/caret/hit geometry stays unchanged.
    pub fn selection_paint_box(&mut self, value: TextSelectionBox) -> &mut Self {
        self.selection_handle().set_paint_box(value);
        self
    }
    pub(in crate::elements::text) fn prepare_selection_paint(&self, fonts: &mut FontSystem) {
        if let Some(selection) = &self.selection
            && selection.handle.get().has_range()
            && selection.handle.is_visible()
        {
            // Ordinary labels and collapsed editors never allocate row/font paint caches.
            selection
                .handle
                .paint_style
                .geometry
                .borrow_mut()
                .get_or_insert_with(Default::default)
                .prepare(self, fonts);
        }
    }
}
impl TextSelectionHandle {
    pub fn paint_box(&self) -> TextSelectionBox {
        self.paint_style.extent.get()
    }
    /// Painting only. The next frame reuses prepared font metrics and glyphs.
    pub fn set_paint_box(&self, value: TextSelectionBox) {
        if self.paint_style.extent.replace(value) != value {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        build::Widget,
        testing::{semantic_snapshot, with_build_context},
    };
    #[test]
    fn collapsed_editors_do_not_allocate_selection_font_rows() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("unselected".to_owned())
                .font_size(14.)
                .line_height(20.);
            let handle = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
            assert!(handle.paint_style.geometry.borrow().is_none());
        });
    }
}
