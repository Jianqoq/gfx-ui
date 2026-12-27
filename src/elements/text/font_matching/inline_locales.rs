//! Sparse source ranges for preferred fallback language. Cosmic attributes and metadata stay owned by the caller.
use crate::text::TextSpan;
use cosmic_text::{Buffer, ChangeItem};
use std::{ops::Range, sync::Arc};

type Point = (usize, usize);

#[derive(Clone)]
struct Run {
    range: Range<Point>,
    locale: Arc<str>,
}

#[derive(Default)]
pub(in crate::elements::text) struct InlineFallbacks {
    runs: Vec<Run>,
}

impl InlineFallbacks {
    pub fn from_spans(buffer: &Buffer, spans: &[TextSpan]) -> Self {
        let mut source = Self::default();
        if buffer.lines.is_empty() {
            return source;
        }
        let mut line = 0;
        let mut line_start = 0;
        let mut position = |offset: usize| loop {
            let data = &buffer.lines[line];
            let width = data.text().len();
            let next = line_start + width + data.ending().as_str().len();
            if offset < next || line + 1 == buffer.lines.len() {
                break (line, (offset - line_start).min(width));
            }
            line += 1;
            line_start = next;
        };
        let mut offset = 0;
        for span in spans {
            let end = offset + span.text.len();
            if end > offset
                && let Some(locale) = &span.style.fallback_locale
            {
                let range = position(offset)..position(end);
                if range.start < range.end {
                    source.runs.push(Run {
                        range,
                        locale: locale.clone(),
                    });
                }
            }
            offset = end;
        }
        source.coalesce();
        source
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub fn clear(&mut self) {
        self.runs.clear();
    }

    pub(super) fn scan(&self) -> Scan<'_> {
        Scan(&self.runs)
    }

    pub fn apply_edits(&mut self, edits: &[ChangeItem]) {
        if self.runs.is_empty() {
            return;
        }
        for edit in edits {
            let start = (edit.start.line, edit.start.index);
            let end = (edit.end.line, edit.end.index);
            if edit.insert {
                self.insert(start, end);
            } else {
                for run in &mut self.runs {
                    run.range.start = remove_point(run.range.start, start, end);
                    run.range.end = remove_point(run.range.end, start, end);
                }
                self.runs.retain(|run| run.range.start < run.range.end);
                self.coalesce();
            }
        }
    }

    fn insert(&mut self, start: Point, end: Point) {
        let mut split = None;
        for (index, run) in self.runs.iter_mut().enumerate() {
            if run.range.start >= start {
                run.range.start = move_suffix(run.range.start, start, end);
                run.range.end = move_suffix(run.range.end, start, end);
            } else if run.range.end >= start {
                // Cosmic starts an insertion with the byte before the caret on that line.
                // At the line start it uses paragraph defaults, including when a run crosses it.
                if start.1 > 0 {
                    run.range.end = move_suffix(run.range.end, start, end);
                } else if run.range.end > start {
                    split = Some((
                        index + 1,
                        Run {
                            range: end..move_suffix(run.range.end, start, end),
                            locale: run.locale.clone(),
                        },
                    ));
                    run.range.end = start;
                }
            }
        }
        if let Some((index, run)) = split {
            self.runs.insert(index, run);
        }
    }

    fn coalesce(&mut self) {
        self.runs.dedup_by(|later, earlier| {
            if earlier.range.end == later.range.start && earlier.locale == later.locale {
                earlier.range.end = later.range.end;
                true
            } else {
                false
            }
        });
    }
}

pub(super) struct Scan<'a>(&'a [Run]);

pub(super) enum Locale<'a> {
    Inherited,
    Explicit(&'a str),
    Boundary,
}

impl<'a> Scan<'a> {
    pub fn at(&mut self, line: usize, start: usize, end: usize) -> Locale<'a> {
        let start = (line, start);
        let end = (line, end);
        while let Some((run, rest)) = self.0.split_first() {
            if run.range.end <= start {
                self.0 = rest;
            } else if run.range.start >= end {
                break;
            } else if run.range.start <= start && run.range.end >= end {
                return Locale::Explicit(&run.locale);
            } else {
                return Locale::Boundary;
            }
        }
        Locale::Inherited
    }
}

// Rebase a surviving suffix relative to the old and new cursor at the change boundary.
fn move_suffix(point: Point, old: Point, new: Point) -> Point {
    if point.0 == old.0 {
        (new.0, new.1 + (point.1 - old.1))
    } else {
        (new.0 + (point.0 - old.0), point.1)
    }
}

fn remove_point(point: Point, start: Point, end: Point) -> Point {
    if point <= start {
        point
    } else if point <= end {
        start
    } else {
        move_suffix(point, end, start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::Cursor;

    #[test]
    fn insertion_at_line_start_inherits_the_paragraph_and_deletion_rejoins_the_run() {
        let mut locales = InlineFallbacks {
            runs: vec![Run {
                range: (0, 2)..(2, 6),
                locale: "ar".into(),
            }],
        };
        let mut change = ChangeItem {
            start: Cursor::new(1, 0),
            end: Cursor::new(1, 2),
            text: "ab".into(),
            insert: true,
        };
        locales.apply_edits(std::slice::from_ref(&change));
        let mut scan = locales.scan();
        assert!(matches!(scan.at(0, 2, 4), Locale::Explicit("ar")));
        assert!(matches!(scan.at(1, 0, 2), Locale::Inherited));
        assert!(matches!(scan.at(1, 2, 4), Locale::Explicit("ar")));
        change.reverse();
        locales.apply_edits(&[change]);
        assert_eq!(locales.runs.len(), 1);
        assert_eq!(locales.runs[0].range, (0, 2)..(2, 6));
    }
}
