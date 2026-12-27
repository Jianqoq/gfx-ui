//! One prepared source projection is shared by measurement, paint and text interaction.
pub(crate) mod ellipsis;
mod exclusion;
pub use exclusion::TextWrapExclusion;
mod inline_line_box;
mod motion;
mod objects;
pub(crate) use objects::{ObjectLayout, Objects};
pub use objects::{TextInlineObject, TextInlinePlacement};
#[cfg(test)]
mod tests;
use super::{
    TextAttr,
    clamp::LineClamp,
    font_matching::{FallbackProjection, InlineFallbacks},
    inline_ellipsis::InlineEllipsis,
    metrics::{FontLineMetrics, font_metrics_for_attrs},
};
use crate::{
    text::{Family, TextEllipsize, TextWrapStyle},
    text_sys::{
        balance::{MAX_BALANCED_LINES, WrapOptions, balanced_lines},
        bidi,
        scored_wrap::scored_lines,
        unwrapped,
    },
};
use cosmic_text::{Attrs, Buffer, FontSystem, LayoutLine, LayoutRun, Metrics};
pub(super) use motion::CaretColumn;
use std::sync::Arc;

#[derive(Clone, PartialEq)]
pub(super) struct Config {
    pub attrs: Attrs<'static>,
    family: Family,
    fallback_locale: Option<Arc<str>>,
    pub metrics: Metrics,
    pub ellipsize: TextEllipsize,
    pub wrap_style: TextWrapStyle,
    pub wrap_exclusion: Option<TextWrapExclusion>,
    compose_inline_leading: bool,
    pub(crate) objects: Objects,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            attrs: Attrs::new(),
            family: Family::SansSerif,
            fallback_locale: None,
            metrics: Metrics::new(16.0, 24.0),
            ellipsize: TextEllipsize::None,
            wrap_style: TextWrapStyle::Auto,
            wrap_exclusion: None,
            compose_inline_leading: false,
            objects: Objects::default(),
        }
    }
}
impl Config {
    fn object_strut(&self, fonts: &mut FontSystem, size: f32) -> Option<FontLineMetrics> {
        if self.objects.is_empty() {
            return None;
        }
        font_metrics_for_attrs(&self.attrs, size, fonts)
    }
}

#[derive(Default)]
struct Paragraph {
    ready: bool,
    start: usize,
    rows: Option<Vec<LayoutLine>>,
    bidi_rows: Option<Vec<LayoutLine>>,
    replaces_tail: bool,
}
#[derive(Default)]
pub(crate) struct Prepared {
    config: Config,
    fallback: FallbackProjection,
    pub(super) inline_fallbacks: InlineFallbacks,
    width: Option<Option<f32>>,
    height: Option<Option<f32>>,
    scroll: cosmic_text::Scroll,
    revision: u64,
    paragraphs: Vec<Paragraph>,
    end_marker: Option<Buffer>,
    object_glyphs: rustc_hash::FxHashSet<(usize, usize, usize, usize)>,
    object_strut: Option<FontLineMetrics>,
    inline_line_boxes: rustc_hash::FxHashMap<(usize, usize), inline_line_box::LineBox>,
    clamp_reflowed: bool,
    pub(super) clamp: LineClamp,
}
impl Prepared {
    /// Use the declarations of the prepared text with independent rows and placement caches.
    pub(crate) fn measurement_snapshot(&self) -> Self {
        Self {
            config: self.config.clone(),
            ..Self::default()
        }
    }

    pub(super) fn configure(
        &mut self,
        attr: &TextAttr,
        fonts: &FontSystem,
        compose_inline_leading: bool,
    ) {
        self.config = Config {
            attrs: attr.resolved_cosmic_attrs(fonts),
            family: attr.family,
            fallback_locale: attr.fallback_locale.clone(),
            metrics: Metrics::new(attr.effective_font_size(), attr.effective_line_height()),
            ellipsize: attr.ellipsize.get(),
            wrap_style: attr.wrap_style,
            wrap_exclusion: attr.wrap_exclusion,
            compose_inline_leading,
            objects: attr.inline_objects.clone(),
        };
        self.invalidate();
    }
    pub(super) fn restore_fallbacks(&mut self, buffer: &mut Buffer) -> bool {
        self.fallback.restore(buffer)
    }

    pub(super) fn prepare_fallbacks(&mut self, buffer: &mut Buffer, fonts: &mut FontSystem) {
        self.fallback.prepare(
            buffer,
            self.config.family,
            self.config.fallback_locale.as_deref(),
            &self.inline_fallbacks,
            fonts,
        );
    }

    pub(super) fn invalidate(&mut self) {
        self.width = None;
        self.paragraphs.clear();
        self.object_glyphs.clear();
        self.inline_line_boxes.clear();
        self.clamp_reflowed = false;
        self.clamp.invalidate();
    }

    pub(crate) fn prepare(&mut self, fonts: &mut FontSystem, buffer: &mut Buffer) {
        let (width, height) = buffer.size();
        let scroll = buffer.scroll();
        if self.width == Some(width) && self.height == Some(height) && self.scroll == scroll {
            return;
        }
        self.width = Some(width);
        self.height = Some(height);
        self.scroll = scroll;
        self.revision = self.revision.wrapping_add(1);
        self.paragraphs.clear();
        self.object_glyphs.clear();
        self.inline_line_boxes.clear();
        self.clamp_reflowed = false;
        self.clamp.invalidate();
        self.object_strut = self.config.object_strut(fonts, buffer.metrics().font_size);
        self.prepare_rows(fonts, buffer);
        self.prepare_inline_line_boxes(fonts, buffer);
    }

    fn prepare_rows(&mut self, fonts: &mut FontSystem, buffer: &mut Buffer) {
        let (width, height) = buffer.size();
        let scroll = buffer.scroll();
        if let Some(exclusion) = self.active_exclusion(buffer) {
            self.prepare_exclusion(fonts, buffer, exclusion);
            if self.config.objects.is_empty() {
                return;
            }
        }
        if !self.config.objects.is_empty() {
            self.prepare_with_objects(fonts, buffer);
            return;
        }
        self.prepare_bidi_rows(fonts, buffer);
        let unwrapped = unwrapped::enabled(buffer);
        if unwrapped {
            self.prepare_unwrapped(buffer);
        }
        let paragraphs = &self.paragraphs;
        self.clamp.prepare_using(
            fonts,
            buffer,
            &self.config,
            width.unwrap_or(f32::INFINITY),
            |paragraph, row| layout_row(buffer, paragraphs, paragraph, row),
        );
        if unwrapped {
            return;
        }
        if self.config.wrap_style == TextWrapStyle::Auto && !ellipsis::uses_initial_end_row(buffer)
        {
            return;
        }
        let boundary = self.clamp.boundary();
        let mut top = -scroll.vertical;
        for paragraph in scroll.line..buffer.lines.len() {
            if height.is_some_and(|height| top > height)
                || boundary.is_some_and(|(last, _)| paragraph > last)
            {
                break;
            }
            // Mixed-font reflow may reveal a paragraph outside Cosmic's greedy viewport.
            self.prepare_paragraph(fonts, buffer, paragraph);
            top += self.paragraph_height(buffer, paragraph);
        }
        self.clamp
            .place_marker(tileink::text_layout_runs_by(buffer, |paragraph, row| {
                layout_row(buffer, &self.paragraphs, paragraph, row)
            }));
    }

    fn prepare_inline_line_boxes(&mut self, fonts: &mut FontSystem, buffer: &Buffer) {
        if !self.config.compose_inline_leading
            || !self.config.objects.is_empty()
            || self.active_exclusion(buffer).is_some()
        {
            return;
        }
        let metrics = buffer.metrics();
        let Some(strut) = font_metrics_for_attrs(&self.config.attrs, metrics.font_size, fonts)
            .map(|font| inline_line_box::LineBox::with_leading(font, metrics.line_height))
        else {
            return;
        };
        let mut boxes = std::mem::take(&mut self.inline_line_boxes);
        let mut styles = inline_line_box::RunStyles::default();
        let scroll = buffer.scroll();
        let mut top = -scroll.vertical;
        let viewport_height = buffer.size().1;
        'visible: for paragraph in scroll.line..buffer.lines.len() {
            if buffer.lines[paragraph].shape_opt().is_none() {
                break;
            }
            for visual in 0.. {
                let Some(row) = self.row(buffer, paragraph, visual) else {
                    break;
                };
                let composed =
                    inline_line_box::compose(row, strut, metrics.line_height, fonts, &mut styles);
                let raw_height = row.line_height_opt.unwrap_or(metrics.line_height);
                let (ascent, descent) = (row.max_ascent.round(), row.max_descent.round());
                let raw_baseline = ascent + ((raw_height - ascent - descent) * 0.5).floor();
                if composed.placement().is_some()
                    && (composed.height() != raw_height || composed.above != raw_baseline)
                {
                    boxes.insert((paragraph, visual), composed);
                }
                let row_box = boxes.get(&(paragraph, visual));
                let baseline = top + row_box.map_or(raw_baseline, |line| line.above);
                if viewport_height.is_some_and(|height| top.min(baseline - ascent) > height) {
                    break 'visible;
                }
                top += row_box.map_or(raw_height, |line| line.height());
            }
        }
        self.inline_line_boxes = boxes;
        if !self.inline_line_boxes.is_empty() {
            self.clamp.place_marker(placed_runs(
                buffer,
                &self.paragraphs,
                Some(&self.inline_line_boxes),
            ));
        }
    }
    fn paragraph_height(&self, buffer: &Buffer, paragraph: usize) -> f32 {
        (0..row_count(buffer, &self.paragraphs, paragraph))
            .filter_map(|row| self.row(buffer, paragraph, row))
            .map(|row| row.line_height_opt.unwrap_or(buffer.metrics().line_height))
            .sum()
    }

    fn prepare_bidi_rows(&mut self, fonts: &mut FontSystem, buffer: &mut Buffer) {
        let scroll = buffer.scroll();
        let height = buffer.size().1;
        let mut top = -scroll.vertical;
        for index in scroll.line..buffer.lines.len() {
            if height.is_some_and(|height| top > height) {
                break;
            }
            let source = &buffer.lines[index];
            if source.layout_opt().is_none()
                && (!self.has_bidi_projection() || buffer.line_layout(fonts, index).is_none())
            {
                break;
            }
            let source = &buffer.lines[index];
            if let Some(shape) = source
                .shape_opt()
                .and_then(|shape| bidi::corrected_shape(shape, source.attrs_list()))
            {
                self.set_bidi_rows(buffer, index, &shape);
            }
            top += self.paragraph_height(buffer, index);
        }
    }

    fn set_bidi_rows(&mut self, buffer: &Buffer, index: usize, shape: &cosmic_text::ShapeLine) {
        let source = &buffer.lines[index];
        let initial = ellipsis::with_distinct_initial_span(shape, buffer);
        let shape = initial.as_ref().unwrap_or(shape);
        let mut rows = Vec::new();
        shape.layout_to_buffer(
            &mut cosmic_text::ShapeBuffer::default(),
            buffer.metrics().font_size,
            buffer.size().0,
            buffer.wrap(),
            buffer.ellipsize(),
            source.align(),
            &mut rows,
            buffer.monospace_width(),
            buffer.hinting(),
        );
        if let [row] = rows.as_mut_slice()
            && let Some(width) = unwrapped::corrected_width(buffer, shape, row.w)
        {
            unwrapped::repair(buffer, shape, source.align(), row, width);
        }
        self.paragraph_mut(index).bidi_rows = Some(rows);
    }

    fn prepare_unwrapped(&mut self, buffer: &Buffer) {
        for run in buffer.layout_runs() {
            if self
                .paragraphs
                .get(run.line_i)
                .is_some_and(|paragraph| paragraph.bidi_rows.is_some())
            {
                continue;
            }
            let source = &buffer.lines[run.line_i];
            if let Some(row) = unwrapped::project_row(buffer, source) {
                self.store_projected_paragraph(run.line_i, vec![row]);
            }
        }
    }

    pub(crate) fn active_exclusion(&self, buffer: &Buffer) -> Option<TextWrapExclusion> {
        self.config.wrap_exclusion.filter(|_| {
            buffer.wrap() == cosmic_text::Wrap::Word && !self.config.ellipsize.has_line_budget()
        })
    }

    fn prepare_exclusion(
        &mut self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        exclusion: TextWrapExclusion,
    ) {
        let width = buffer.size().0.unwrap_or_else(|| {
            // Unconstrained text shares its max-content row with the obstacle.
            let intrinsic = buffer
                .layout_runs()
                .map(|row| row.line_w)
                .fold(0.0, f32::max);
            intrinsic + exclusion.width
        });
        let mut remaining = exclusion.height;
        let mut scratch = cosmic_text::ShapeBuffer::default();
        for index in 0..buffer.lines.len() {
            if remaining <= 0.0 || buffer.line_layout(fonts, index).is_none() {
                break;
            }
            let Some(projected) = exclusion::layout(
                &buffer.lines[index],
                buffer,
                width,
                exclusion,
                remaining,
                &mut scratch,
                self.object_layout(),
            ) else {
                break;
            };
            remaining -= projected.block_height;
            self.store_projected_paragraph(index, projected.rows);
        }
    }

    fn prepare_with_objects(&mut self, fonts: &mut FontSystem, buffer: &mut Buffer) {
        let scroll = buffer.scroll();
        let mut top = -scroll.vertical;
        for paragraph in scroll.line..buffer.lines.len() {
            if buffer.size().1.is_some_and(|height| top > height) {
                break;
            }
            self.prepare_paragraph(fonts, buffer, paragraph);
            let height = buffer.metrics().line_height;
            top += (0..row_count(buffer, &self.paragraphs, paragraph))
                .filter_map(|row| self.row(buffer, paragraph, row))
                .map(|row| row.line_height_opt.unwrap_or(height))
                .sum::<f32>();
        }

        let paragraphs = &self.paragraphs;
        self.clamp.prepare_using(
            fonts,
            buffer,
            &self.config,
            buffer.size().0.unwrap_or(f32::INFINITY),
            |paragraph, row| layout_row(buffer, paragraphs, paragraph, row),
        );
        self.record_object_glyphs(buffer);
    }

    fn record_object_glyphs(&mut self, buffer: &Buffer) {
        if self.config.objects.is_empty() {
            return;
        }
        let paragraphs = &self.paragraphs;
        for (line, run) in tileink::text_layout_runs_by(buffer, |paragraph, row| {
            layout_row(buffer, paragraphs, paragraph, row)
        })
        .enumerate()
        {
            self.object_glyphs
                .extend(run.glyphs.iter().filter_map(|glyph| {
                    self.config
                        .objects
                        .glyph(run.text, glyph)
                        .map(|_| (line, glyph.start, glyph.end, glyph.metadata))
                }));
        }
    }

    pub(crate) fn inline_object_metrics(&self) -> &Objects {
        &self.config.objects
    }

    pub(crate) fn measure_object_layout(
        &self,
        fonts: &mut FontSystem,
        size: f32,
    ) -> ObjectLayout<'_> {
        ObjectLayout {
            objects: &self.config.objects,
            strut: self.config.object_strut(fonts, size),
        }
    }

    fn object_layout(&self) -> ObjectLayout<'_> {
        ObjectLayout {
            objects: &self.config.objects,
            strut: self.object_strut,
        }
    }

    // Navigation can prepare one offscreen paragraph without changing viewport or visible caches.
    fn prepare_paragraph(&mut self, fonts: &mut FontSystem, buffer: &mut Buffer, paragraph: usize) {
        if self.paragraphs.get(paragraph).is_some_and(|p| p.ready)
            || self
                .clamp
                .boundary()
                .is_some_and(|(last, _)| paragraph > last)
        {
            return;
        }
        if buffer.line_layout(fonts, paragraph).is_none() {
            return;
        }
        let source = &buffer.lines[paragraph];
        let Some(rows) = source.layout_opt() else {
            return;
        };
        let objects = self.object_layout();
        let balance = self.config.wrap_style == TextWrapStyle::Balance
            && self.active_exclusion(buffer).is_none();
        let score = self.config.wrap_style != TextWrapStyle::Auto
            && self.active_exclusion(buffer).is_none()
            && !self.config.ellipsize.has_line_budget()
            && self
                .clamp
                .boundary()
                .is_none_or(|(last, _)| paragraph < last);
        if let Some(shape) = objects.shape(source, buffer.metrics()) {
            let mut scratch = cosmic_text::ShapeBuffer::default();
            let mut rows = objects.layout(&shape, source, buffer, &mut scratch);
            if let [row] = rows.as_mut_slice()
                && let Some(width) = unwrapped::corrected_width(buffer, &shape, row.w)
            {
                unwrapped::repair(buffer, &shape, source.align(), row, width);
            }
            if score
                && let Some(mut scored) = scored_lines(
                    fonts,
                    buffer,
                    &shape,
                    source.text(),
                    source.align(),
                    &rows,
                    self.config.wrap_style,
                )
            {
                objects.fit_rows(
                    source.text(),
                    buffer.metrics().line_height,
                    &mut scored.rows,
                );
                rows.truncate(scored.start);
                rows.extend(scored.rows);
            } else if balance
                && !matches!(self.config.ellipsize, TextEllipsize::End(_))
                && let Some(width) = buffer.size().0
                && let Some(mut balanced) = balanced_lines(
                    &shape,
                    source.text(),
                    source.align(),
                    WrapOptions::from_buffer(buffer),
                    width,
                    &rows,
                )
            {
                objects.fit_rows(source.text(), buffer.metrics().line_height, &mut balanced);
                rows = balanced;
            }
            self.store_projected_paragraph(paragraph, rows);
            return;
        }

        // Prepare the same reordered geometry for keyboard navigation before the paragraph
        // enters the viewport. Existing visible rows are already available.
        let corrected = source
            .shape_opt()
            .and_then(|shape| bidi::corrected_shape(shape, source.attrs_list()));
        if let Some(shape) = corrected.as_ref()
            && self
                .paragraphs
                .get(paragraph)
                .is_none_or(|entry| entry.bidi_rows.is_none())
        {
            self.set_bidi_rows(buffer, paragraph, shape);
        }
        if corrected.is_none()
            && let Some(row) = unwrapped::project_row(buffer, source)
        {
            self.store_projected_paragraph(paragraph, vec![row]);
            return;
        }

        if corrected.is_none()
            && let Some(shape) = source
                .shape_opt()
                .and_then(|shape| ellipsis::with_distinct_initial_span(shape, buffer))
        {
            let mut rows = Vec::new();
            shape.layout_to_buffer(
                &mut cosmic_text::ShapeBuffer::default(),
                buffer.metrics().font_size,
                buffer.size().0,
                buffer.wrap(),
                buffer.ellipsize(),
                source.align(),
                &mut rows,
                buffer.monospace_width(),
                buffer.hinting(),
            );
            self.store_projected_paragraph(paragraph, rows);
            return;
        }

        let shape = corrected.as_ref().or_else(|| source.shape_opt());
        let rows = self
            .paragraphs
            .get(paragraph)
            .and_then(|paragraph| paragraph.bidi_rows.as_deref())
            .unwrap_or(rows);
        let clamped = self
            .clamp
            .boundary()
            .is_some_and(|(last, _)| paragraph == last);
        let reference = if clamped {
            self.clamp.source_lines(rows)
        } else {
            None
        };
        let reference = reference.as_deref().unwrap_or(rows);
        let scored = if score {
            shape.and_then(|shape| {
                scored_lines(
                    fonts,
                    buffer,
                    shape,
                    source.text(),
                    source.align(),
                    rows,
                    self.config.wrap_style,
                )
            })
        } else {
            None
        };
        let can_balance =
            scored.is_none() && balance && (2..=MAX_BALANCED_LINES).contains(&reference.len());
        let projected = if !can_balance {
            None
        } else if clamped {
            shape.and_then(|shape| self.clamp.shape(shape, source.text().len()))
        } else if matches!(self.config.ellipsize, TextEllipsize::End(_)) {
            shape.and_then(|shape| {
                ellipsis::project(fonts, buffer, source, rows, shape, &mut self.end_marker)
            })
        } else {
            None
        };
        let shape = projected.as_ref().or(shape);
        let result = if can_balance {
            shape.and_then(|shape| {
                buffer.size().0.and_then(|width| {
                    balanced_lines(
                        shape,
                        source.text(),
                        source.align(),
                        WrapOptions::from_buffer(buffer),
                        width,
                        reference,
                    )
                })
            })
        } else {
            None
        };
        let result = result.map(|mut rows| {
            if clamped {
                self.clamp.take_marker(&mut rows, source.text().len());
            }
            rows
        });
        self.clamp_reflowed |= clamped && result.is_some();
        let (start, result) =
            scored.map_or((0, result), |scored| (scored.start, Some(scored.rows)));
        let entry = self.paragraph_mut(paragraph);
        entry.ready = true;
        entry.start = start;
        entry.rows = result;
        entry.replaces_tail = false;
    }
    fn paragraph_mut(&mut self, paragraph: usize) -> &mut Paragraph {
        if self.paragraphs.len() <= paragraph {
            self.paragraphs
                .resize_with(paragraph + 1, Paragraph::default);
        }
        &mut self.paragraphs[paragraph]
    }
    fn store_projected_paragraph(&mut self, paragraph: usize, rows: Vec<LayoutLine>) {
        *self.paragraph_mut(paragraph) = Paragraph {
            ready: true,
            start: 0,
            rows: Some(rows),
            replaces_tail: true,
            ..Default::default()
        };
    }

    pub(crate) fn runs<'a>(&'a self, buffer: &'a Buffer) -> impl Iterator<Item = LayoutRun<'a>> {
        placed_runs(buffer, &self.paragraphs, Some(&self.inline_line_boxes))
    }
    fn row<'a>(
        &'a self,
        buffer: &'a Buffer,
        paragraph: usize,
        row: usize,
    ) -> Option<&'a LayoutLine> {
        layout_row(buffer, &self.paragraphs, paragraph, row)
    }
    pub(super) fn inline_ellipsis(
        &self,
        fonts: &mut FontSystem,
        buffer: &Buffer,
    ) -> InlineEllipsis {
        if self.config.ellipsize == TextEllipsize::InlineEnd
            && let Some(width) = buffer.size().0
        {
            InlineEllipsis::prepare(fonts, &self.config, self.runs(buffer), width)
        } else {
            InlineEllipsis::default()
        }
    }

    pub(super) fn includes(&self, line: usize, glyph: &cosmic_text::LayoutGlyph) -> bool {
        !self
            .object_glyphs
            .contains(&(line, glyph.start, glyph.end, glyph.metadata))
            && (self.clamp_reflowed || self.clamp.includes(line, glyph))
    }
    pub(super) fn is_ready(&self) -> bool {
        self.width.is_some()
    }
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
    pub(super) fn has_projection(&self) -> bool {
        self.paragraphs
            .iter()
            .any(|paragraph| paragraph.rows.is_some() || paragraph.bidi_rows.is_some())
    }
    pub(crate) fn has_bidi_projection(&self) -> bool {
        self.paragraphs
            .iter()
            .any(|paragraph| paragraph.bidi_rows.is_some())
    }
}

fn placed_runs<'a>(
    buffer: &'a Buffer,
    paragraphs: &'a [Paragraph],
    boxes: Option<&'a rustc_hash::FxHashMap<(usize, usize), inline_line_box::LineBox>>,
) -> impl Iterator<Item = LayoutRun<'a>> {
    let boxes = boxes.filter(|boxes| !boxes.is_empty());
    tileink::text_layout_runs_with_placement(buffer, move |paragraph, row| {
        let line = layout_row(buffer, paragraphs, paragraph, row)?;
        let placement = boxes
            .and_then(|boxes| boxes.get(&(paragraph, row)))
            .and_then(|line| line.placement());
        Some((line, placement))
    })
}

fn layout_row<'a>(
    buffer: &'a Buffer,
    paragraphs: &'a [Paragraph],
    paragraph: usize,
    row: usize,
) -> Option<&'a LayoutLine> {
    if let Some(projected) = paragraphs.get(paragraph) {
        if let Some(index) = row.checked_sub(projected.start) {
            let row = projected.rows.as_ref().and_then(|rows| rows.get(index));
            if row.is_some() || projected.replaces_tail {
                return row;
            }
        }
        if let Some(rows) = projected.bidi_rows.as_ref() {
            return rows.get(row);
        }
    }
    buffer.lines.get(paragraph)?.layout_opt()?.get(row)
}

fn row_count(buffer: &Buffer, paragraphs: &[Paragraph], paragraph: usize) -> usize {
    let original = || {
        buffer
            .lines
            .get(paragraph)
            .and_then(|line| line.layout_opt())
            .map_or(0, Vec::len)
    };
    let Some(projected) = paragraphs.get(paragraph) else {
        return original();
    };
    let count = projected.start + projected.rows.as_ref().map_or(0, Vec::len);
    // A clamped or balanced prefix can borrow later rows. Exclusion instead rewraps
    // the entire affected paragraph, whose old trailing row indices are no longer valid.
    if projected.replaces_tail {
        count
    } else {
        count.max(projected.bidi_rows.as_ref().map_or_else(original, Vec::len))
    }
}

/// A read-only prepared native layout. It borrows original source text and cached visual glyphs.
pub struct TextPreparedLayout<'a> {
    pub(super) buffer: &'a Buffer,
    pub(super) prepared: &'a Prepared,
    pub(super) content_to_window: crate::rendering::backend::kurbo::Affine,
}
impl TextPreparedLayout<'_> {
    /// Opaque revision of this Text's prepared rows and glyph geometry.
    ///
    /// Compare revisions from the same Text when caching local geometry. Paint and
    /// presentation-only changes retain the revision. Read content_to_window separately.
    pub fn revision(&self) -> u64 {
        self.prepared.revision()
    }

    /// Retained display source. Password text exposes the prepared mask here.
    pub fn buffer(&self) -> &Buffer {
        self.buffer
    }
    pub fn runs(&self) -> impl Iterator<Item = LayoutRun<'_>> {
        self.prepared.runs(self.buffer)
    }

    /// Maps prepared Text content coordinates to the retained window presentation.
    pub fn content_to_window(&self) -> crate::rendering::backend::kurbo::Affine {
        self.content_to_window
    }

    /// Prepared visible object placements. The iterator borrows the same visual rows used for
    /// text painting and hit testing. Ordinary glyphs with the same metadata are unaffected.
    pub fn inline_objects(&self) -> impl Iterator<Item = TextInlinePlacement> + '_ {
        self.prepared
            .runs(self.buffer)
            .enumerate()
            .flat_map(move |(line, run)| {
                run.glyphs.iter().filter_map(move |glyph| {
                    if !self.prepared.clamp_reflowed && !self.prepared.clamp.includes(line, glyph) {
                        return None;
                    }
                    self.prepared
                        .config
                        .objects
                        .glyph(run.text, glyph)
                        .map(|object| object.placement(glyph.x, run.line_y))
                })
            })
    }
}

pub(super) fn runs<'a>(
    buffer: &'a Buffer,
    prepared: Option<&'a Prepared>,
) -> impl Iterator<Item = LayoutRun<'a>> {
    let paragraphs = prepared.map_or(&[][..], |prepared| &prepared.paragraphs[..]);
    let boxes = prepared.map(|prepared| &prepared.inline_line_boxes);
    placed_runs(buffer, paragraphs, boxes)
}

/// Reindex native decoration spans with their retained glyphs, including a removed virtual marker.
pub(super) fn retain_glyphs(
    line: &mut LayoutLine,
    mut include: impl FnMut(&cosmic_text::LayoutGlyph) -> bool,
) {
    let mut prefix = Vec::with_capacity(line.glyphs.len() + 1);
    prefix.push(0);
    let mut index = 0;
    line.glyphs.retain(|glyph| {
        let keep = include(glyph);
        prefix.push(prefix[index] + usize::from(keep));
        index += 1;
        keep
    });
    line.decorations.retain_mut(|decoration| {
        decoration.glyph_range =
            prefix[decoration.glyph_range.start]..prefix[decoration.glyph_range.end];
        !decoration.glyph_range.is_empty()
    });
}
