//! Score soft-wrap breaks and project the original shaped glyphs.
use super::{
    balance::{MAX_BALANCED_LINES, WrapOptions, align_rows},
    unwrapped,
    wrap::TextWrapStyle,
};
use cosmic_text::{
    Align, Attrs, AttrsList, Buffer, Direction, Ellipsize, FontSystem, LayoutLine, ShapeBuffer,
    ShapeLine, ShapeSpan, ShapeWord, Shaping, Wrap,
};
use std::ops::Range;
use unicode_linebreak::{BreakOpportunity, linebreaks};

const TAIL_ROWS: usize = 4;
const PRETTY_ORPHAN_COST: f64 = 40_000.0;
const BALANCE_ORPHAN_COST: f64 = 10_000.0;

pub(crate) struct ScoredRows {
    pub start: usize,
    pub rows: Vec<LayoutLine>,
}

struct PlannedRow {
    source: Range<usize>,
    advance: f32,
}

struct Break {
    next: usize,
    end: usize,
    next_advance: f64,
    end_advance: f64,
}

/// Project the winning rows from the original shaped glyphs. The earlier rows and
/// source offsets stay owned by the original buffer.
pub(crate) fn scored_lines(
    fonts: &mut FontSystem,
    buffer: &Buffer,
    shape: &ShapeLine,
    source: &str,
    align: Option<Align>,
    original: &[LayoutLine],
    style: TextWrapStyle,
) -> Option<ScoredRows> {
    let width = buffer.size().0.filter(|w| w.is_finite() && *w > 0.0)?;
    if !matches!(buffer.wrap(), Wrap::Word | Wrap::WordOrGlyph)
        || original.len() < 2
        || source.contains('\t')
    {
        return None;
    }
    let (start, orphan_start) = match style {
        TextWrapStyle::Balance if original.len() <= MAX_BALANCED_LINES => (0, None),
        TextWrapStyle::Pretty => {
            let last = original.last()?;
            if !last.w.is_finite() || last.w >= width / 3.0 {
                return None;
            }
            (
                original.len().saturating_sub(TAIL_ROWS),
                Some(last.glyphs.iter().map(|glyph| glyph.start).min()?),
            )
        }
        _ => return None,
    };
    let first = if start == 0 {
        0
    } else {
        original[start]
            .glyphs
            .iter()
            .map(|glyph| glyph.start)
            .min()?
    };
    let mut offsets = Vec::new();
    let mut can_reuse_prefix = first == 0;
    for (offset, kind) in linebreaks(source) {
        if offset == first {
            can_reuse_prefix = true;
        }
        if offset <= first {
            continue;
        }
        if offset < source.len()
            && (orphan_start.is_some_and(|last_start| offset > last_start)
                || kind == BreakOpportunity::Mandatory)
        {
            return None;
        }
        offsets.push(offset);
    }
    if !can_reuse_prefix || offsets.len() < 2 || (orphan_start.is_some() && offsets.len() < 4) {
        return None;
    }

    // Cosmic exposes the span vectors but keeps the ellipsis field private. Use an
    // empty shape as the owner and copy only the retained clusters in the chosen tail.
    let mut tail = ShapeLine::new(
        fonts,
        "",
        &AttrsList::new(&Attrs::new()),
        Shaping::Advanced,
        8,
        Direction::Auto,
    );
    tail.rtl = shape.rtl;
    tail.metrics_opt = shape.metrics_opt;
    copy_spans(&mut tail.spans, shape, first..source.len());
    let mut scratch = ShapeBuffer::default();
    let mut projections = Vec::new();
    project(&tail, buffer, None, &mut scratch, &mut projections);
    let [line] = projections.as_mut_slice() else {
        return None;
    };
    line.glyphs
        .sort_unstable_by_key(|glyph| (glyph.start, glyph.end));
    if line.glyphs.windows(2).any(|pair| pair[0].end > pair[1].end) {
        return None;
    }
    let mut advances = vec![0.0];
    for glyph in &line.glyphs {
        let advance = glyph.w as f64;
        if !advance.is_finite() || advance < 0.0 {
            return None;
        }
        advances.push(advances.last()? + advance);
    }
    let advance_at = |offset| {
        let index = line.glyphs.partition_point(|glyph| glyph.end <= offset);
        if line
            .glyphs
            .get(index)
            .is_some_and(|glyph| glyph.start < offset)
        {
            return None;
        }
        advances.get(index).copied()
    };
    let mut breaks = vec![Break {
        next: first,
        end: first,
        next_advance: 0.,
        end_advance: 0.,
    }];
    for offset in offsets {
        let previous = breaks.last()?.next;
        let end = previous + source.get(previous..offset)?.trim_end_matches(' ').len();
        if end > previous
            && let (Some(next_advance), Some(end_advance)) = (advance_at(offset), advance_at(end))
        {
            breaks.push(Break {
                next: offset,
                end,
                next_advance,
                end_advance,
            });
        }
    }
    if breaks.last()?.next != source.len() {
        return None;
    }
    let ranges = score(&breaks, original.len() - start, f64::from(width), style)?;
    let mut section = tail.clone();
    let mut rows = Vec::with_capacity(ranges.len());
    for plan in ranges {
        copy_spans(&mut section.spans, &tail, plan.source);
        project(
            &section,
            buffer,
            Some(width),
            &mut scratch,
            &mut projections,
        );
        let [row] = projections.as_mut_slice() else {
            return None;
        };
        // Width scoring uses effective advances from the shaped tail. A no-wrap
        // bidi projection can omit an initial opposing run from its reported width.
        if row.w != plan.advance {
            unwrapped::repair(buffer, &section, Some(Align::Left), row, plan.advance);
        }
        rows.push(projections.pop()?);
    }
    align_rows(
        &mut rows,
        source,
        shape.rtl,
        align,
        WrapOptions::from_buffer(buffer),
        width,
        width,
    );
    Some(ScoredRows { start, rows })
}

fn score(
    breaks: &[Break],
    row_count: usize,
    width: f64,
    style: TextWrapStyle,
) -> Option<Vec<PlannedRow>> {
    let mut predecessors = vec![vec![usize::MAX; breaks.len()]; row_count];
    let mut previous = vec![f64::INFINITY; breaks.len()];
    let mut current = previous.clone();
    previous[0] = 0.;
    let last = breaks.len().checked_sub(1)?;
    for parents in &mut predecessors {
        current.fill(f64::INFINITY);
        for end in 1..=last {
            for start in (0..end).rev() {
                let remaining = width - (breaks[end].end_advance - breaks[start].next_advance);
                if remaining < 0.0 {
                    break;
                }
                let cost = if end == last {
                    let orphan = start + 1 == last;
                    if style == TextWrapStyle::Balance {
                        remaining * remaining + if orphan { BALANCE_ORPHAN_COST } else { 0.0 }
                    } else if orphan {
                        PRETTY_ORPHAN_COST
                    } else {
                        0.0
                    }
                } else {
                    remaining * remaining
                };
                let total = previous[start] + cost;
                if total < current[end] {
                    current[end] = total;
                    parents[end] = start;
                }
            }
        }
        std::mem::swap(&mut previous, &mut current);
    }
    if !previous[last].is_finite() {
        return None;
    }
    let mut ranges = Vec::with_capacity(row_count);
    let mut end = last;
    for row in predecessors.iter().rev() {
        let start = row[end];
        ranges.push(PlannedRow {
            source: breaks[start].next..breaks[end].end,
            advance: (breaks[end].end_advance - breaks[start].next_advance) as f32,
        });
        end = start;
    }
    ranges.reverse();
    Some(ranges)
}

fn copy_spans(output: &mut Vec<ShapeSpan>, source: &ShapeLine, range: Range<usize>) {
    output.clear();
    for span in &source.spans {
        let words: Vec<_> = span
            .words
            .iter()
            .filter_map(|word| {
                let glyphs: Vec<_> = word
                    .glyphs
                    .iter()
                    .filter(|glyph| range.start <= glyph.start && glyph.end <= range.end)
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
                words,
                decoration_spans: span
                    .decoration_spans
                    .iter()
                    .filter(|(part, _)| part.start < range.end && part.end > range.start)
                    .cloned()
                    .collect(),
            });
        }
    }
}

fn project(
    shape: &ShapeLine,
    buffer: &Buffer,
    width: Option<f32>,
    scratch: &mut ShapeBuffer,
    output: &mut Vec<LayoutLine>,
) {
    shape.layout_to_buffer(
        scratch,
        buffer.metrics().font_size,
        width,
        Wrap::None,
        Ellipsize::None,
        Some(Align::Left),
        output,
        buffer.monospace_width(),
        buffer.hinting(),
    );
}
