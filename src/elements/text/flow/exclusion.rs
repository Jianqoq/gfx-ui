//! An authored obstacle reserves space only on the word-wrapped rows it intersects.
use super::objects::ObjectLayout;
use cosmic_text::{Buffer, BufferLine, Ellipsize, LayoutLine, ShapeBuffer, ShapeLine};

use crate::text::TextAlignDirection;

/// Space occupied by a separate element at the inline start of a text block.
/// Width and height are measured in the text's logical layout units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextWrapExclusion {
    pub width: f32,
    pub height: f32,
    pub direction: TextAlignDirection,
}

impl TextWrapExclusion {
    pub(in crate::elements::text) fn is_valid(self) -> bool {
        self.width.is_finite() && self.width > 0.0 && self.height.is_finite() && self.height > 0.0
    }
}

pub(super) struct Projection {
    pub rows: Vec<LayoutLine>,
    pub block_height: f32,
}

pub(super) fn layout(
    source: &BufferLine,
    buffer: &Buffer,
    width: f32,
    exclusion: TextWrapExclusion,
    remaining_height: f32,
    scratch: &mut ShapeBuffer,
    objects: ObjectLayout<'_>,
) -> Option<Projection> {
    let shaped = objects.shape(source, buffer.metrics());
    let original = source.shape_opt()?;
    let corrected = if shaped.is_none() {
        crate::text_sys::bidi::corrected_shape(original, source.attrs_list())
    } else {
        None
    };
    let shape = shaped.as_ref().or(corrected.as_ref()).unwrap_or(original);
    let narrow = (width - exclusion.width).max(0.0);
    let mut rows = Vec::new();
    let mut reflow = |shape: &ShapeLine, width: f32, result: &mut Vec<LayoutLine>| {
        shape.layout_to_buffer(
            scratch,
            buffer.metrics().font_size,
            Some(width),
            buffer.wrap(),
            Ellipsize::None,
            source.align(),
            result,
            buffer.monospace_width(),
            buffer.hinting(),
        );
        if shaped.is_some() {
            objects.fit_rows(source.text(), buffer.metrics().line_height, result);
        }
    };
    reflow(shape, narrow, &mut rows);

    let mut block_height = 0.0;
    let mut count = 0;
    for row in &mut rows {
        if block_height >= remaining_height || row.w > narrow {
            break;
        }
        if exclusion.direction == TextAlignDirection::Ltr {
            for glyph in &mut row.glyphs {
                glyph.x += exclusion.width;
            }
        }
        row.w += exclusion.width;
        block_height += row.line_height_opt.unwrap_or(buffer.metrics().line_height);
        count += 1;
    }
    if count == rows.len() {
        return Some(Projection { rows, block_height });
    }

    // The first rejected row is still in the original shaped paragraph. Its logical start
    // excludes break whitespace consumed by shaping, regardless of visual bidi order.
    let start = rows[count].glyphs.iter().map(|glyph| glyph.start).min();
    let mut projection = rows;
    projection.truncate(count);
    if block_height < remaining_height {
        // An unbreakable item wider than the reduced row starts at the obstacle's bottom.
        // A glyphless visual gap advances block flow without adding a synthetic source item.
        projection.push(LayoutLine {
            w: exclusion.width,
            max_ascent: 0.0,
            max_descent: 0.0,
            line_height_opt: Some(remaining_height - block_height),
            glyphs: Vec::new(),
            decorations: Vec::new(),
        });
        block_height = remaining_height;
    }
    let mut tail = Vec::new();
    if count == 0 {
        reflow(shape, width, &mut tail);
    } else if let Some(start) = start {
        let mut remainder = shape.clone();
        remainder.spans.retain_mut(|span| {
            span.words.retain_mut(|word| {
                word.glyphs.retain(|glyph| glyph.end > start);
                !word.glyphs.is_empty()
            });
            span.decoration_spans.retain(|(range, _)| range.end > start);
            !span.words.is_empty()
        });
        reflow(&remainder, width, &mut tail);
    }
    block_height += tail
        .iter()
        .map(|row| row.line_height_opt.unwrap_or(buffer.metrics().line_height))
        .sum::<f32>();
    projection.extend(tail);
    Some(Projection {
        rows: projection,
        block_height,
    })
}

#[cfg(test)]
mod tests;
