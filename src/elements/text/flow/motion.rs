//! Visual-row navigation over cached glyphs, independent of viewport clipping.
use super::{Prepared, ellipsis, row_count, unwrapped};
use crate::{elements::text::selection::caret, text::TextWrapStyle};
use cosmic_text::{Affinity, Buffer, Cursor, FontSystem, LayoutRun, Motion};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::elements::text) enum CaretColumn {
    #[default]
    None,
    Source(i32),
    Visual(f32),
}
#[derive(Clone, Copy)]
struct Position {
    paragraph: usize,
    row: usize,
}
fn source_motion(
    fonts: &mut FontSystem,
    buffer: &mut Buffer,
    active: Cursor,
    column: CaretColumn,
    motion: Motion,
) -> Option<(Cursor, CaretColumn)> {
    let column = if let CaretColumn::Source(value) = column {
        Some(value)
    } else {
        None
    };
    buffer
        .cursor_motion(fonts, active, column, motion)
        .map(|(cursor, column)| {
            (
                cursor,
                column.map_or(CaretColumn::None, CaretColumn::Source),
            )
        })
}
impl Prepared {
    // This is a row-local hit coordinate system, not a second baseline or paint calculation.
    fn hit_run<'a>(&'a self, buffer: &'a Buffer, position: Position) -> Option<LayoutRun<'a>> {
        let source = buffer.lines.get(position.paragraph)?;
        let row = self.row(buffer, position.paragraph, position.row)?;
        Some(LayoutRun {
            line_i: position.paragraph,
            text: source.text(),
            rtl: source.shape_opt()?.rtl,
            glyphs: &row.glyphs,
            decorations: &row.decorations,
            line_y: 0.0,
            line_top: 0.0,
            line_height: self
                .inline_line_boxes
                .get(&(position.paragraph, position.row))
                .map_or_else(
                    || row.line_height_opt.unwrap_or(buffer.metrics().line_height),
                    |line| line.height(),
                ),
            line_w: row.w,
        })
    }
    fn cursor_position(&self, buffer: &Buffer, active: Cursor) -> Option<(Position, f32)> {
        let count = row_count(buffer, &self.paragraphs, active.line);
        let mut edge = None;
        for row in 0..count {
            let position = Position {
                paragraph: active.line,
                row,
            };
            let run = self.hit_run(buffer, position)?;
            let Some((x, preferred)) = caret::x_in_run(buffer, &run, active) else {
                continue;
            };
            if preferred {
                return Some((position, x));
            }
            edge.get_or_insert((position, x));
        }
        edge
    }
    fn adjacent(
        &mut self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        position: Position,
        forward: bool,
    ) -> Option<Position> {
        if forward {
            if self
                .row(buffer, position.paragraph, position.row + 1)
                .is_some()
            {
                return Some(Position {
                    row: position.row + 1,
                    ..position
                });
            }
            for paragraph in position.paragraph + 1..buffer.lines.len() {
                self.prepare_paragraph(fonts, buffer, paragraph);
                if self.row(buffer, paragraph, 0).is_some() {
                    return Some(Position { paragraph, row: 0 });
                }
            }
        } else {
            if position.row > 0 {
                return Some(Position {
                    row: position.row - 1,
                    ..position
                });
            }
            for paragraph in (0..position.paragraph).rev() {
                self.prepare_paragraph(fonts, buffer, paragraph);
                if let Some(row) = row_count(buffer, &self.paragraphs, paragraph).checked_sub(1) {
                    return Some(Position { paragraph, row });
                }
            }
        }
        None
    }
    fn offset_rows(
        &mut self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        mut position: Position,
        delta: f32,
    ) -> Option<Position> {
        let mut y = self.hit_run(buffer, position)?.line_height * 0.5 + delta;
        if delta < 0.0 {
            while y < 0.0 {
                let Some(previous) = self.adjacent(fonts, buffer, position, false) else {
                    break;
                };
                position = previous;
                y += self.hit_run(buffer, position)?.line_height;
            }
        } else {
            loop {
                let height = self.hit_run(buffer, position)?.line_height;
                if y < height {
                    break;
                }
                let Some(next) = self.adjacent(fonts, buffer, position, true) else {
                    break;
                };
                position = next;
                y -= height;
            }
        }
        Some(position)
    }
    pub(in crate::elements::text) fn motion(
        &mut self,
        fonts: &mut FontSystem,
        buffer: &mut Buffer,
        active: Cursor,
        column: CaretColumn,
        motion: Motion,
    ) -> Option<(Cursor, CaretColumn)> {
        let unwrapped_vertical = unwrapped::enabled(buffer)
            && !self.config.ellipsize.has_line_budget()
            && matches!(
                motion,
                Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown | Motion::Vertical(_)
            );
        if !self.is_ready()
            || (!unwrapped_vertical
                && self.config.wrap_style == TextWrapStyle::Auto
                && self.active_exclusion(buffer).is_none()
                && self.inline_line_boxes.is_empty()
                && !self.has_bidi_projection()
                && !(ellipsis::uses_initial_end_row(buffer) && self.has_projection()))
            || (!unwrapped_vertical
                && buffer
                    .lines
                    .get(active.line)
                    .is_none_or(|line| line.layout_opt().is_none()))
        {
            return source_motion(fonts, buffer, active, column, motion);
        }
        if let Motion::LayoutCursor(position) = motion {
            self.prepare_paragraph(fonts, buffer, position.line);
            let last = row_count(buffer, &self.paragraphs, position.line).saturating_sub(1);
            let line = self
                .row(buffer, position.line, position.layout)
                .or_else(|| self.row(buffer, position.line, last))?;
            let (index, affinity) = line.glyphs.get(position.glyph).map_or_else(
                || {
                    line.glyphs
                        .last()
                        .map_or((0, Affinity::After), |g| (g.end, Affinity::Before))
                },
                |g| (g.start, Affinity::After),
            );
            return Some((
                Cursor::new_with_affinity(position.line, index, affinity),
                CaretColumn::None,
            ));
        }
        if !matches!(
            motion,
            Motion::Up
                | Motion::Down
                | Motion::PageUp
                | Motion::PageDown
                | Motion::Vertical(_)
                | Motion::Home
                | Motion::SoftHome
                | Motion::End
        ) {
            return source_motion(fonts, buffer, active, column, motion);
        }
        self.prepare_paragraph(fonts, buffer, active.line);
        let Some((current, current_x)) = self.cursor_position(buffer, active) else {
            return source_motion(fonts, buffer, active, column, motion);
        };
        if matches!(motion, Motion::Home | Motion::SoftHome | Motion::End) {
            let run = self.hit_run(buffer, current)?;
            let first = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let last = run.glyphs.iter().map(|g| g.end).max().unwrap_or(first);
            let index = match motion {
                Motion::End => last,
                Motion::SoftHome => run.text[first..last]
                    .char_indices()
                    .find(|(_, c)| !c.is_whitespace())
                    .map_or(last, |(i, _)| first + i),
                _ => first,
            };
            return Some((
                Cursor::new_with_affinity(
                    current.paragraph,
                    index,
                    if motion == Motion::End {
                        Affinity::Before
                    } else {
                        Affinity::After
                    },
                ),
                CaretColumn::None,
            ));
        }
        let x = if let CaretColumn::Visual(x) = column {
            x
        } else {
            current_x
        };
        let target = match motion {
            Motion::Up => self
                .adjacent(fonts, buffer, current, false)
                .unwrap_or(current),
            Motion::Down => self
                .adjacent(fonts, buffer, current, true)
                .unwrap_or(current),
            _ => {
                let height = buffer.size().1.unwrap_or(buffer.metrics().line_height);
                let dy = match motion {
                    Motion::PageUp => -height,
                    Motion::PageDown => height,
                    Motion::Vertical(value) => value as f32,
                    _ => 0.0,
                };
                self.offset_rows(fonts, buffer, current, dy)?
            }
        };
        let run = self.hit_run(buffer, target)?;
        let y = run.line_height * 0.5;
        let cursor = tileink::text_hit_runs(std::iter::once(run), x, y)?;
        Some((cursor, CaretColumn::Visual(x)))
    }
}
