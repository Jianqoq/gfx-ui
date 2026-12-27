//! Reflow only visible shaped content; never rewrite or re-shape the logical source.
use cosmic_text::{
    Buffer, BufferLine, Direction, Ellipsize, EllipsizeHeightLimit, FontSystem, LayoutLine,
    ShapeLine, ShapeSpan, ShapeWord, Shaping, Wrap,
};
use std::ops::Range;

pub(crate) fn uses_initial_end_row(buffer: &Buffer) -> bool {
    matches!(buffer.ellipsize(), Ellipsize::End(limit)
        if limit == EllipsizeHeightLimit::Lines(1) || buffer.wrap() == Wrap::None)
}

pub(super) fn with_distinct_initial_span(shape: &ShapeLine, buffer: &Buffer) -> Option<ShapeLine> {
    if !uses_initial_end_row(buffer) {
        return None;
    }
    let first = shape.spans.first()?;
    if first.level.is_rtl() == shape.rtl || first.words.is_empty() {
        return None;
    }

    // Cosmic's fresh-line span-zero position is also interpreted as a continuation of
    // an opposing first word. An empty layout-only span reserves that position without
    // changing the shaped text, source ranges, or the ellipsis's original attributes.
    let mut projection = shape.clone();
    projection.spans.insert(
        0,
        ShapeSpan {
            level: first.level,
            words: Vec::new(),
            decoration_spans: Vec::new(),
        },
    );
    Some(projection)
}

pub(super) fn project(
    fonts: &mut FontSystem,
    buffer: &Buffer,
    line: &BufferLine,
    rows: &[LayoutLine],
    shape: &ShapeLine,
    cached_marker: &mut Option<Buffer>,
) -> Option<ShapeLine> {
    let last = rows.last()?;
    let seam = last.glyphs.iter().find(|g| g.start == g.end)?.start;
    let prefix = last
        .glyphs
        .iter()
        .filter(|g| g.start < g.end)
        .map(|g| g.start)
        .min()
        .unwrap_or(seam);
    let ranges: Vec<_> = last
        .glyphs
        .iter()
        .filter(|g| g.start < g.end)
        .map(|g| g.start..g.end)
        .collect();
    // Cosmic's paragraph ellipsis uses the first source span's attributes. Keep those
    // exact family/features/metrics/colors, independently of the owner's default text.
    let attrs = line.attrs_list().get_span(0);
    let direction = if shape.rtl {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    };
    let marker = cached_marker.get_or_insert_with(|| Buffer::new(fonts, buffer.metrics()));
    if marker
        .lines
        .first()
        .is_none_or(|l| !matches!(l.text(), "…" | "...") || l.attrs_list().defaults() != attrs)
    {
        marker.set_text("…", &attrs, Shaping::Advanced, None);
    }
    marker.set_metrics(buffer.metrics());
    marker.set_direction(direction);
    marker.set_wrap(cosmic_text::Wrap::None);
    marker.shape_until_scroll(fonts, false);
    // Match Cosmic's native fallback when the selected face cannot shape U+2026.
    let missing = marker
        .lines
        .first()?
        .shape_opt()?
        .spans
        .iter()
        .flat_map(|span| &span.words)
        .flat_map(|word| &word.glyphs)
        .all(|glyph| glyph.glyph_id == 0);
    if missing && marker.lines.first()?.text() != "..." {
        marker.set_text("...", &attrs, Shaping::Advanced, None);
        marker.shape_until_scroll(fonts, false);
    }
    let marker_shape = marker.lines.first()?.shape_opt()?;
    Some(visible_shape(shape, prefix, &ranges, marker_shape, seam))
}

/// Copy only retained word glyphs. The small marker supplies the owned ShapeLine shell,
/// avoiding a full clone of a potentially very long hidden paragraph and its cached glyphs.
pub(in crate::elements::text) fn visible_shape(
    source: &ShapeLine,
    prefix: usize,
    ranges: &[Range<usize>],
    marker: &ShapeLine,
    seam: usize,
) -> ShapeLine {
    let mut result = marker.clone();
    result.rtl = source.rtl;
    result.metrics_opt = source.metrics_opt;
    result.spans = source
        .spans
        .iter()
        .filter_map(|span| {
            let words: Vec<_> = span
                .words
                .iter()
                .filter_map(|word| {
                    let glyphs: Vec<_> = word
                        .glyphs
                        .iter()
                        .filter(|g| {
                            g.end <= prefix
                                || ranges.iter().any(|r| r.start <= g.start && g.end <= r.end)
                        })
                        .cloned()
                        .collect();
                    (!glyphs.is_empty()).then_some(ShapeWord {
                        blank: word.blank,
                        glyphs,
                    })
                })
                .collect();
            if words.is_empty() {
                return None;
            }
            let end = words
                .iter()
                .flat_map(|w| &w.glyphs)
                .map(|g| g.end)
                .max()
                .unwrap_or(0);
            Some(ShapeSpan {
                level: span.level,
                words,
                decoration_spans: span
                    .decoration_spans
                    .iter()
                    .filter(|(r, _)| r.start < end)
                    .cloned()
                    .collect(),
            })
        })
        .collect();
    let mut virtual_marker = marker.spans.clone();
    for span in &mut virtual_marker {
        for word in &mut span.words {
            for glyph in &mut word.glyphs {
                glyph.start = seam;
                glyph.end = seam;
            }
        }
    }
    result.spans.extend(virtual_marker);
    result
}
