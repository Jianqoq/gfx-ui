use std::{ops::Range, rc::Rc};

use cosmic_text::{Affinity, Cursor};
use unicode_segmentation::UnicodeSegmentation;

use super::{TextSelection, TextSelectionHandle};

/// Overrides the range selected by a double press.
///
/// `hit_index` is a UTF-8 character boundary inside `text`. Return a nonempty range containing
/// that index, or `None` to leave the selection collapsed. Invalid or unrelated ranges fail the
/// pointer press without changing its selection or click sequence.
pub trait TextWordSelectionRule {
    fn word_range(&self, text: &str, hit_index: usize) -> Option<Range<usize>>;
}

impl<F> TextWordSelectionRule for F
where
    F: Fn(&str, usize) -> Option<Range<usize>>,
{
    fn word_range(&self, text: &str, hit_index: usize) -> Option<Range<usize>> {
        self(text, hit_index)
    }
}

#[derive(Clone, Default)]
pub(super) struct TextWordSelectionPolicy {
    pub(super) override_rule: Option<Rc<dyn TextWordSelectionRule>>,
    pub(super) additional_separators: Vec<char>,
}

impl TextSelectionHandle {
    pub(super) fn selection_for_word_segment(
        &self,
        cursor: Cursor,
    ) -> crate::errors::Result<TextSelection> {
        // User rules run outside both RefCell borrows. A rule can replace itself or edit the
        // buffer; the pointer transaction observes its cancellation before publishing.
        let (text, policy) = {
            let buffer = self.buffer.borrow();
            let Some(line) = buffer.lines.get(cursor.line) else {
                return Ok(TextSelection::default());
            };
            (line.text().to_owned(), self.word_selection.borrow().clone())
        };
        let Some(hit_index) = hit_character_index(&text, cursor) else {
            return Ok(TextSelection::collapsed(cursor));
        };
        let range = if let Some(rule) = &policy.override_rule {
            let range = rule.word_range(&text, hit_index);
            if let Some(range) = &range
                && !valid_word_range(&text, hit_index, range)
            {
                return Err(anyhow::anyhow!(
                    "invalid word-selection range {range:?} for hit {hit_index} in {} UTF-8 bytes",
                    text.len()
                )
                .into());
            }
            range
        } else {
            text.split_word_bound_indices()
                .find(|(start, segment)| *start <= hit_index && hit_index < *start + segment.len())
                .map(|(start, segment)| {
                    subdivide_at_separators(
                        &text,
                        hit_index,
                        start..start + segment.len(),
                        &policy.additional_separators,
                    )
                })
        };
        Ok(range.map_or_else(
            || TextSelection::collapsed(cursor),
            |range| {
                TextSelection::new(
                    Some(Cursor::new(cursor.line, range.start)),
                    Some(Cursor::new(cursor.line, range.end)),
                )
            },
        ))
    }
}

fn valid_word_range(text: &str, hit_index: usize, range: &Range<usize>) -> bool {
    range.start < range.end
        && range.end <= text.len()
        && text.is_char_boundary(range.start)
        && text.is_char_boundary(range.end)
        && range.start <= hit_index
        && hit_index < range.end
}

fn subdivide_at_separators(
    text: &str,
    hit_index: usize,
    range: Range<usize>,
    separators: &[char],
) -> Range<usize> {
    if separators.is_empty() {
        return range;
    }
    let hit_character = text[hit_index..]
        .chars()
        .next()
        .expect("the hit index identifies a character");
    if separators.contains(&hit_character) {
        return hit_index..hit_index + hit_character.len_utf8();
    }

    let start = text[range.start..hit_index]
        .char_indices()
        .rfind(|(_, character)| separators.contains(character))
        .map_or(range.start, |(offset, character)| {
            range.start + offset + character.len_utf8()
        });
    let end = text[hit_index..range.end]
        .char_indices()
        .find(|(_, character)| separators.contains(character))
        .map_or(range.end, |(offset, _)| hit_index + offset);
    start..end
}

fn hit_character_index(text: &str, cursor: Cursor) -> Option<usize> {
    if cursor.index > text.len() || !text.is_char_boundary(cursor.index) || text.is_empty() {
        return None;
    }
    if cursor.affinity == Affinity::After && cursor.index < text.len() {
        return Some(cursor.index);
    }
    text[..cursor.index]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .or(Some(0))
}
