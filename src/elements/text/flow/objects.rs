//! Atomic object metrics in the shared, already-shaped text flow.
use super::{super::metrics::FontLineMetrics, ellipsis};
use cosmic_text::{Buffer, BufferLine, LayoutGlyph, LayoutLine, Metrics, ShapeBuffer, ShapeLine};
use std::rc::Rc;

const OBJECT: &str = "\u{fffc}";

/// Metrics supplied by the owner of a native inline object. The paragraph contains one
/// U+FFFC cluster with matching span metadata. Sizes are in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInlineObject {
    metadata: usize,
    width: f32,
    height: f32,
    baseline: f32,
}

impl TextInlineObject {
    /// The baseline is measured from the object's top edge.
    pub fn new(metadata: usize, width: f32, height: f32, baseline: f32) -> anyhow::Result<Self> {
        anyhow::ensure!(
            width.is_finite()
                && width >= 0.0
                && height.is_finite()
                && height >= 0.0
                && baseline.is_finite()
                && (0.0..=height).contains(&baseline),
            "inline object metrics must be finite, nonnegative and contain the baseline"
        );
        Ok(Self {
            metadata,
            width,
            height,
            baseline,
        })
    }
}

/// An object's bounds and baseline in the prepared Text content coordinate system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInlinePlacement {
    pub metadata: usize,
    pub bounds: (f32, f32, f32, f32),
    pub baseline: f32,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Objects(Option<Rc<[TextInlineObject]>>);

impl Objects {
    pub(crate) fn new(objects: impl IntoIterator<Item = TextInlineObject>) -> anyhow::Result<Self> {
        let mut objects: Vec<_> = objects.into_iter().collect();
        objects.sort_unstable_by_key(|object| object.metadata);
        anyhow::ensure!(
            objects
                .windows(2)
                .all(|pair| pair[0].metadata != pair[1].metadata),
            "inline object metadata must be unique"
        );
        Ok(Self((!objects.is_empty()).then(|| objects.into())))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn get(&self, metadata: usize) -> Option<TextInlineObject> {
        let objects = self.0.as_ref()?;
        let index = objects
            .binary_search_by_key(&metadata, |object| object.metadata)
            .ok()?;
        Some(objects[index])
    }

    pub(super) fn glyph(&self, text: &str, glyph: &LayoutGlyph) -> Option<TextInlineObject> {
        if text.get(glyph.start..glyph.end) == Some(OBJECT) {
            self.get(glyph.metadata)
        } else {
            None
        }
    }
}

pub(crate) struct ObjectLayout<'a> {
    pub(crate) objects: &'a Objects,
    pub(crate) strut: Option<FontLineMetrics>,
}

impl ObjectLayout<'_> {
    pub(crate) fn shape(&self, source: &BufferLine, metrics: Metrics) -> Option<ShapeLine> {
        // Ordinary paragraphs can keep their retained rows without copying shaped glyphs.
        if self.objects.is_empty() || !source.text().contains(OBJECT) {
            return None;
        }
        let original = source.shape_opt()?;
        let object = |glyph: &cosmic_text::ShapeGlyph| {
            if source.text().get(glyph.start..glyph.end) == Some(OBJECT) {
                self.objects.get(glyph.metadata)
            } else {
                None
            }
        };
        if !original
            .spans
            .iter()
            .flat_map(|span| &span.words)
            .flat_map(|word| &word.glyphs)
            .any(|glyph| object(glyph).is_some())
        {
            return None;
        }
        let mut shaped = original.clone();
        crate::text_sys::bidi::correct_owned_shape(&mut shaped, source.attrs_list());
        for glyph in shaped
            .spans
            .iter_mut()
            .flat_map(|span| &mut span.words)
            .flat_map(|word| &mut word.glyphs)
        {
            if let Some(object) = object(glyph) {
                // The marker keeps its source cluster. Its own fallback face and authored span
                // metrics must not replace the paragraph's strut when the object wraps alone.
                glyph.x_advance = object.width / metrics.font_size;
                glyph.metrics_opt = Some(metrics);
                if let Some(strut) = self.strut {
                    glyph.ascent = strut.ascent / metrics.font_size;
                    glyph.descent = strut.descent / metrics.font_size;
                }
            }
        }
        Some(shaped)
    }

    pub(super) fn layout(
        &self,
        shape: &ShapeLine,
        source: &BufferLine,
        buffer: &Buffer,
        scratch: &mut ShapeBuffer,
    ) -> Vec<LayoutLine> {
        let metrics = buffer.metrics();
        let mut rows = Vec::new();
        let projected = ellipsis::with_distinct_initial_span(shape, buffer);
        projected.as_ref().unwrap_or(shape).layout_to_buffer(
            scratch,
            metrics.font_size,
            buffer.size().0,
            buffer.wrap(),
            buffer.ellipsize(),
            source.align(),
            &mut rows,
            buffer.monospace_width(),
            buffer.hinting(),
        );
        self.fit_rows(source.text(), metrics.line_height, &mut rows);
        rows
    }

    pub(crate) fn fit_rows(&self, text: &str, default_height: f32, rows: &mut [LayoutLine]) {
        for row in rows {
            let mut objects = row
                .glyphs
                .iter()
                .filter_map(|glyph| self.objects.glyph(text, glyph))
                .peekable();
            if objects.peek().is_none() {
                continue;
            }
            let height = row.line_height_opt.unwrap_or(default_height);
            let a = row.max_ascent.round();
            let d = row.max_descent.round();
            let baseline = a + ((height - a - d) * 0.5).floor();
            let mut above = baseline;
            let mut below = height - baseline;
            for object in objects {
                above = above.max(object.baseline.ceil());
                below = below.max((object.height - object.baseline).ceil());
            }
            if above > baseline || below > height - baseline {
                // Tileink uses the rounded ascent with floored upper half-leading.
                // Encode the grown strut with an exact integer baseline and retain
                // fractional trailing leading and object geometry.
                row.max_ascent = above;
                row.max_descent = below.floor();
                row.line_height_opt = Some(above + below);
            }
        }
    }
}

impl TextInlineObject {
    pub(super) fn placement(self, x: f32, baseline: f32) -> TextInlinePlacement {
        TextInlinePlacement {
            metadata: self.metadata,
            bounds: (x, baseline - self.baseline, self.width, self.height),
            baseline,
        }
    }
}

#[cfg(test)]
mod tests;
