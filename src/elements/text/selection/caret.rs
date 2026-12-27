//! Caret geometry over the renderer's shared UI line view.
use super::super::flow;
use cosmic_text::{Affinity, Align, Buffer, Cursor, LayoutGlyph, LayoutRun};
use unicode_segmentation::UnicodeSegmentation;

pub(in crate::elements::text) fn rect(
    buffer: &Buffer,
    prepared: Option<&flow::Prepared>,
    target: Cursor,
    origin: (f32, f32),
    fallback_height: f32,
    width: f32,
) -> Option<(f32, f32, f32, f32)> {
    if let Some(line) = buffer.lines.get(target.line) {
        if !line.text().is_char_boundary(target.index) {
            return None;
        }
    } else if target.line != 0 || target.index != 0 || !buffer.lines.is_empty() {
        return None;
    }
    let make = |x, y, height| (origin.0 + x - width, origin.1 + y, width, height);
    let mut has_runs = false;
    let mut paragraph_edge = None;
    for run in flow::runs(buffer, prepared) {
        has_runs = true;
        let Some((x, preferred)) = x_in_run(buffer, &run, target) else {
            continue;
        };
        let candidate = make(x, run.line_top, run.line_height);
        if preferred {
            return Some(candidate);
        }
        paragraph_edge.get_or_insert(candidate);
    }
    paragraph_edge.or_else(|| {
        (!has_runs && target.line == 0 && target.index == 0).then_some(make(
            0.0,
            0.0,
            fallback_height,
        ))
    })
}

pub(in crate::elements::text) fn x_in_run(
    buffer: &Buffer,
    run: &LayoutRun<'_>,
    target: Cursor,
) -> Option<(f32, bool)> {
    if run.line_i != target.line {
        return None;
    }
    if run.glyphs.is_empty() && target.index == 0 {
        return Some((empty_x(buffer, run), true));
    }
    let mut edge = None;
    for glyph in run.glyphs {
        let Some(x) = glyph_x(run.text, glyph, target) else {
            continue;
        };
        // A shared soft-wrap byte has two visual positions; prefer the authored affinity.
        if (target.index == glyph.start && target.affinity == Affinity::After)
            || (target.index == glyph.end && target.affinity == Affinity::Before)
            || (target.index > glyph.start && target.index < glyph.end)
        {
            return Some((x, true));
        }
        edge.get_or_insert(x);
    }
    edge.map(|x| (x, false))
}

pub(super) fn empty_x(buffer: &Buffer, run: &LayoutRun<'_>) -> f32 {
    let width = buffer.size().0.unwrap_or(0.0);
    let align = buffer.lines[run.line_i].align().unwrap_or(if run.rtl {
        Align::Right
    } else {
        Align::Left
    });
    match align {
        Align::Center => width * 0.5,
        Align::Right => width,
        Align::End if !run.rtl => width,
        Align::Justified if run.rtl => width,
        _ => 0.0,
    }
}

fn glyph_x(text: &str, glyph: &LayoutGlyph, target: Cursor) -> Option<f32> {
    if target.index < glyph.start || target.index > glyph.end {
        return None;
    }
    let fraction = if glyph.start == glyph.end {
        if target.affinity == Affinity::Before {
            1.0
        } else {
            0.0
        }
    } else if target.index == glyph.start {
        0.0
    } else if target.index == glyph.end {
        1.0
    } else {
        // Use the same logical grapheme advances as the shared shaped hit tester.
        let parts = text[glyph.start..glyph.end].grapheme_indices(true);
        let count = parts.clone().count().max(1);
        let passed = parts
            .take_while(|(index, _)| glyph.start + index < target.index)
            .count();
        passed as f32 / count as f32
    };
    Some(
        glyph.x
            + glyph.w
                * if glyph.level.is_rtl() {
                    1.0 - fraction
                } else {
                    fraction
                },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        build::Widget,
        elements::Text,
        testing::{semantic_snapshot, with_build_context},
    };
    #[test]
    fn interior_ligature_carets_follow_grapheme_advances_and_reject_invalid_positions() {
        with_build_context(|ctx| {
            for value in ["f", "אב"] {
                let mut text = Text::build(ctx).unwrap();
                text.text(value.to_owned());
                semantic_snapshot(text.as_mut(), ctx, (200.0, 50.0)).unwrap();
                let buffer = text.get_buffer();
                let mut glyph = buffer.layout_runs().next().unwrap().glyphs[0].clone();
                glyph.start = 0;
                glyph.end = 3;
                glyph.x = 10.0;
                glyph.w = 30.0;
                for (index, ltr_x) in [(1, 20.0_f32), (2, 30.0)] {
                    let expected = if glyph.level.is_rtl() {
                        50.0 - ltr_x
                    } else {
                        ltr_x
                    };
                    let actual = glyph_x("ffi", &glyph, Cursor::new(0, index)).unwrap();
                    assert!((actual - expected).abs() < 0.001);
                }
                assert_eq!(glyph_x("ffi", &glyph, Cursor::new(0, 4)), None);
                assert!(rect(&buffer, None, Cursor::new(99, 0), (0.0, 0.0), 20.0, 1.0).is_none());
            }
        });
    }
}
