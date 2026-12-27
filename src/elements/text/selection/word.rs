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

#[derive(Default)]
pub(super) struct TextWordSelectionPolicy {
    pub(super) override_rule: Option<Rc<dyn TextWordSelectionRule>>,
    pub(super) additional_separators: Vec<char>,
}

impl TextSelectionHandle {
    pub(super) fn selection_for_word_segment(
        &self,
        cursor: Cursor,
    ) -> crate::errors::Result<Option<TextSelection>> {
        // A hidden password is one word. Its spaces or script boundaries must not leak
        // through double-click selection while the visual mask is uniform.
        if self.is_obscured() {
            return Ok(Some(super::selection_for_line(
                &self.buffer.borrow(),
                cursor,
            )));
        }
        let rule = self.word_selection.borrow().override_rule.clone();
        let range = if let Some(rule) = rule {
            // A custom callback runs outside both borrows. Only this path needs an owned
            // snapshot; ordinary word dragging can read the prepared source in place.
            let text = {
                let buffer = self.buffer.borrow();
                let Some(line) = buffer.lines.get(cursor.line) else {
                    return Ok(Some(TextSelection::default()));
                };
                line.text().to_owned()
            };
            let Some(hit_index) = hit_character_index(&text, cursor) else {
                return Ok(Some(TextSelection::collapsed(cursor)));
            };
            let range = rule.word_range(&text, hit_index);
            let current_rule = self.word_selection.borrow().override_rule.clone();
            let same_rule = current_rule
                .as_ref()
                .is_some_and(|current| Rc::ptr_eq(current, &rule));
            let same_text = self
                .buffer
                .borrow()
                .lines
                .get(cursor.line)
                .is_some_and(|line| line.text() == text);
            // Replacing the rule or its source invalidates this query even when a group owns
            // the click sequence. Publishing the old answer would override the newer policy.
            if !same_rule || !same_text {
                return Ok(None);
            }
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
            let buffer = self.buffer.borrow();
            let Some(line) = buffer.lines.get(cursor.line) else {
                return Ok(Some(TextSelection::default()));
            };
            let text = line.text();
            let Some(hit_index) = hit_character_index(text, cursor) else {
                return Ok(Some(TextSelection::collapsed(cursor)));
            };
            let policy = self.word_selection.borrow();
            text.split_word_bound_indices()
                .find(|(start, segment)| *start <= hit_index && hit_index < *start + segment.len())
                .map(|(start, segment)| {
                    subdivide_at_separators(
                        text,
                        hit_index,
                        start..start + segment.len(),
                        &policy.additional_separators,
                    )
                })
        };
        Ok(Some(range.map_or_else(
            || TextSelection::collapsed(cursor),
            |range| {
                TextSelection::new(
                    Some(Cursor::new(cursor.line, range.start)),
                    Some(Cursor::new(cursor.line, range.end)),
                )
            },
        )))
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
