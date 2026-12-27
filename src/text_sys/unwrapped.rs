//! Unellipsized no-wrap compatibility for the official Cosmic Text layout.
use cosmic_text::{Align, Buffer, BufferLine, Ellipsize, Hinting, LayoutLine, ShapeLine, Wrap};

pub(crate) fn project_row(buffer: &Buffer, source: &BufferLine) -> Option<LayoutLine> {
    let shape = source.shape_opt()?;
    let [row] = source.layout_opt()?.as_slice() else {
        return None;
    };
    let width = corrected_width(buffer, shape, row.w)?;
    let mut row = row.clone();
    repair(buffer, shape, source.align(), &mut row, width);
    Some(row)
}

/// An initial run opposite the paragraph direction enters Cosmic's continuation branch
/// with a zero glyph offset. Its first word is drawn in full but omitted from the row's
/// logical advance. Sum the already shaped words only for affected paragraphs.
pub(crate) fn corrected_width(buffer: &Buffer, shape: &ShapeLine, reported: f32) -> Option<f32> {
    if !enabled(buffer)
        || shape
            .spans
            .first()
            .is_none_or(|span| span.level.is_rtl() == shape.rtl)
    {
        return None;
    }
    let width = shape
        .spans
        .iter()
        .flat_map(|span| &span.words)
        .map(|word| word.width(buffer.metrics().font_size))
        .sum::<f32>();
    (width - reported > (width.abs() * f32::EPSILON * 4.0).max(0.001)).then_some(width)
}

pub(crate) fn enabled(buffer: &Buffer) -> bool {
    buffer.wrap() == Wrap::None
        && (buffer.ellipsize() == Ellipsize::None || buffer.size().0.is_none())
}

pub(crate) fn repair(
    buffer: &Buffer,
    shape: &ShapeLine,
    alignment: Option<Align>,
    row: &mut LayoutLine,
    width: f32,
) {
    let align = alignment.unwrap_or(if shape.rtl { Align::Right } else { Align::Left });
    let origin = |advance: f32| {
        let host = buffer.size().0.unwrap_or(advance.max(0.0));
        let slack = (host - advance).max(0.0);
        let offset = match (align, shape.rtl) {
            (Align::Left, false) | (Align::Right, true) | (Align::Justified, _) => 0.0,
            (Align::Center, _) => slack * 0.5,
            _ => slack,
        };
        let x = if shape.rtl { host - offset } else { offset };
        if buffer.hinting() == Hinting::Enabled {
            x.round()
        } else {
            x
        }
    };
    let dx = origin(width) - origin(row.w);
    row.w = width;
    for glyph in &mut row.glyphs {
        glyph.x += dx;
    }
}
