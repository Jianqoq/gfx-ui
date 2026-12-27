//! Correct the ordering of compatible font runs within Cosmic's odd-level shaped words.
use cosmic_text::{AttrsList, ShapeLine, ShapeWord};

fn out_of_order(before: usize, after: usize, paragraph_rtl: bool) -> bool {
    if paragraph_rtl {
        before > after
    } else {
        before < after
    }
}

fn needs_reordering(word: &ShapeWord, attrs: &AttrsList, paragraph_rtl: bool) -> bool {
    let mut crossed_font_boundary = false;
    for pair in word.glyphs.windows(2) {
        let (before, after) = (pair[0].start, pair[1].start);
        if out_of_order(before, after, paragraph_rtl) {
            // The advanced shaper orders clusters within each compatible attribute run.
            // An inversion inside a run is outside this projection's contract.
            if attrs.get_span(before).compatible(&attrs.get_span(after)) {
                return false;
            }
            crossed_font_boundary = true;
        }
    }
    crossed_font_boundary
}

pub(crate) fn corrected_shape(shape: &ShapeLine, attrs: &AttrsList) -> Option<ShapeLine> {
    let rtl = shape.rtl;
    let affected = shape
        .spans
        .iter()
        .enumerate()
        .filter(|(_, span)| span.level.is_rtl())
        .flat_map(|(span_index, span)| {
            span.words
                .iter()
                .enumerate()
                .filter_map(move |(word_index, word)| {
                    needs_reordering(word, attrs, rtl).then_some((span_index, word_index))
                })
        });
    let mut affected = affected.peekable();
    affected.peek()?;
    let mut corrected = shape.clone();
    for (span, word) in affected {
        fix_word(&mut corrected.spans[span].words[word], rtl);
    }
    Some(corrected)
}

pub(crate) fn correct_owned_shape(shape: &mut ShapeLine, attrs: &AttrsList) {
    let rtl = shape.rtl;
    for span in shape.spans.iter_mut().filter(|span| span.level.is_rtl()) {
        for word in &mut span.words {
            if needs_reordering(word, attrs, rtl) {
                fix_word(word, rtl);
            }
        }
    }
}

fn fix_word(word: &mut ShapeWord, paragraph_rtl: bool) {
    // Cosmic appends compatible attribute runs in source order, even when the span is RTL.
    // Restore the required cluster order while keeping multiple glyphs in a cluster intact.
    // The cached word of an RTL paragraph has already been reversed for layout traversal.
    word.glyphs.sort_by(|left, right| {
        if paragraph_rtl {
            left.start.cmp(&right.start)
        } else {
            right.start.cmp(&left.start)
        }
    });
}
