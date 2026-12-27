//! Project shaped words without losing the logical byte ranges used for decoration lookup.
use cosmic_text::{ShapeLine, ShapeSpan, ShapeWord};

pub(crate) fn copy_spans(
    output: &mut Vec<ShapeSpan>,
    source: &ShapeLine,
    retain: impl Fn(usize, usize) -> bool,
) {
    output.clear();
    for span in &source.spans {
        // RTL runs can arrive in visual order. Derive the logical bounds while copying
        // glyphs so a hidden prefix or suffix cannot supply decorations during reflow.
        let mut start = usize::MAX;
        let mut end = 0;
        let words: Vec<_> = span
            .words
            .iter()
            .filter_map(|word| {
                let glyphs: Vec<_> = word
                    .glyphs
                    .iter()
                    .filter(|glyph| retain(glyph.start, glyph.end))
                    .inspect(|glyph| {
                        start = start.min(glyph.start);
                        end = end.max(glyph.end);
                    })
                    .cloned()
                    .collect();
                (!glyphs.is_empty()).then_some(ShapeWord {
                    blank: word.blank,
                    glyphs,
                })
            })
            .collect();
        if !words.is_empty() {
            output.push(ShapeSpan {
                level: span.level,
                byte_range: start..end,
                words,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::{Attrs, AttrsList, Direction, FontSystem, Shaping};

    #[test]
    fn projected_spans_keep_logical_bounds_in_both_directions() {
        let mut fonts = FontSystem::new();
        let attrs = AttrsList::new(&Attrs::new());
        let mut out = Vec::new();
        for (text, expected) in [("abcd", 1..3), ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}", 2..6)] {
            let shape = ShapeLine::new(
                &mut fonts,
                text,
                &attrs,
                Shaping::Advanced,
                4,
                Direction::Auto,
            );
            copy_spans(&mut out, &shape, |lo, hi| {
                lo >= expected.start && hi <= expected.end
            });
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].byte_range, expected);
            copy_spans(&mut out, &shape, |_, _| false);
            assert!(out.is_empty());
        }
    }
}
