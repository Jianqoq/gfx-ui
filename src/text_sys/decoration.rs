mod scope;

use crate::text::TextSpanPaints;
use crate::{Color, rendering::backend::kurbo::Rect};
use cosmic_text::LayoutGlyph;
pub(crate) use scope::{UnderlineRegistry, UnderlineRevision, UnderlineSource};

/// An underline painted relative to each shaped line's baseline, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextUnderline {
    offset: f32,
    thickness: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("underline offset must be finite and thickness must be finite and nonnegative")]
pub struct InvalidTextUnderline;
impl TextUnderline {
    pub fn new(offset: f32, thickness: f32) -> Result<Self, InvalidTextUnderline> {
        if offset.is_finite() && thickness.is_finite() && thickness >= 0.0 {
            Ok(Self { offset, thickness })
        } else {
            Err(InvalidTextUnderline)
        }
    }
    pub fn offset(self) -> f32 {
        self.offset
    }
    pub fn thickness(self) -> f32 {
        self.thickness
    }
}

/// One originating underline and its paint. Descendant text colors do not replace this color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextUnderlinePaint {
    pub underline: TextUnderline,
    pub color: Color,
}

pub(crate) fn underline_rects<'a>(
    runs: impl Iterator<Item = cosmic_text::LayoutRun<'a>>,
    underline: TextUnderline,
    mut include: impl FnMut(usize, &LayoutGlyph) -> bool,
) -> anyhow::Result<Vec<(usize, f32, Rect)>> {
    let mut result = Vec::new();
    if underline.thickness == 0. {
        return Ok(result);
    }
    for (line, run) in runs.enumerate() {
        if let Some(rect) = underline_rect(
            run.line_y,
            run.glyphs.iter().filter(|glyph| include(line, glyph)),
            underline,
        )? {
            result.push((line, run.line_y, rect));
        }
    }
    Ok(result)
}
pub(crate) struct UnderlineFragment {
    pub line: usize,
    pub baseline: f32,
    pub rect: Rect,
    pub color: Option<[u8; 4]>,
}
pub(crate) fn span_underline_rects<'a>(
    runs: impl Iterator<Item = cosmic_text::LayoutRun<'a>>,
    paints: &TextSpanPaints,
    mut include: impl FnMut(usize, &LayoutGlyph) -> bool,
) -> anyhow::Result<Vec<UnderlineFragment>> {
    let mut result = Vec::new();
    if paints.entries().is_empty() {
        return Ok(result);
    }
    for (line, run) in runs.enumerate() {
        let mut start = 0;
        while start < run.glyphs.len() {
            let glyph = &run.glyphs[start];
            let mut end = start + 1;
            while end < run.glyphs.len()
                && run.glyphs[end].metadata == glyph.metadata
                && run.glyphs[end].color_opt == glyph.color_opt
            {
                end += 1;
            }
            if let Some(underline) = paints.get(glyph.metadata).and_then(|paint| paint.underline)
                && let Some(rect) = underline_rect(
                    run.line_y,
                    run.glyphs[start..end]
                        .iter()
                        .filter(|glyph| include(line, glyph)),
                    underline,
                )?
            {
                let authored = glyph.color_opt.map(|c| {
                    let (r, g, b, a) = c.as_rgba_tuple();
                    [r, g, b, a]
                });
                result.push(UnderlineFragment {
                    line,
                    baseline: run.line_y,
                    rect,
                    color: paints.rgba(glyph.metadata, authored),
                });
            }
            start = end;
        }
    }
    Ok(result)
}
fn underline_rect<'a>(
    line_y: f32,
    glyphs: impl Iterator<Item = &'a LayoutGlyph>,
    underline: TextUnderline,
) -> anyhow::Result<Option<Rect>> {
    if underline.thickness == 0. {
        return Ok(None);
    }
    let mut span: Option<(f64, f64)> = None;
    for glyph in glyphs {
        let left = f64::from(glyph.x);
        let right = left + f64::from(glyph.w);
        anyhow::ensure!(
            left.is_finite() && right.is_finite(),
            "nonfinite underline glyph geometry"
        );
        span = Some(span.map_or((left, right), |(a, b)| (a.min(left), b.max(right))));
    }
    let Some((left, right)) = span.filter(|(a, b)| b > a) else {
        return Ok(None);
    };
    let y = f64::from(line_y) + f64::from(underline.offset);
    anyhow::ensure!(y.is_finite(), "nonfinite underline baseline");
    Ok(Some(Rect::new(
        left,
        y,
        right,
        y + f64::from(underline.thickness),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn underline_geometry_rejects_invalid_values_but_allows_negative_offsets_and_zero_thickness() {
        for (offset, thickness) in [
            (f32::NAN, 1.0),
            (f32::INFINITY, 1.0),
            (0.0, -1.0),
            (0.0, f32::NAN),
            (0.0, f32::INFINITY),
        ] {
            assert!(TextUnderline::new(offset, thickness).is_err());
        }
        assert_eq!(TextUnderline::new(-2.0, 0.0).unwrap().thickness(), 0.0);
    }
}

#[cfg(test)]
mod span_tests {
    use super::*;
    use crate::{
        Color,
        build::Widget,
        elements::{Text, TextSelection},
        layout::StyleExt,
        prelude::*,
        testing::{semantic_snapshot, with_build_context},
        text::{RichText, TextSpan, TextSpanPaint, TextSpanStyle},
    };
    use cosmic_text::Cursor;

    #[test]
    fn span_decorations_follow_wrapped_ltr_and_rtl_ranges_and_the_clamp_filter() {
        for source in [
            "several words that wrap across lines\nlast line",
            "כמה מילים ארוכות שגולשות לשורה חדשה\nשורה אחרונה",
        ] {
            with_build_context(|ctx| {
                let mut span = TextSpan::new(source);
                span.metadata = 7;
                span.style = TextSpanStyle {
                    color: Some(Color::BLUE),
                    ..Default::default()
                };
                let mut text = Text::build(ctx).unwrap();
                text.rich_text(RichText::new([span]).unwrap())
                    .font_size(14.)
                    .line_height(21.)
                    .width(px(110.));
                semantic_snapshot(text.as_mut(), ctx, (200., 200.)).unwrap();
                let last = source.rsplit('\n').next().unwrap().len();
                let ranges = text
                    .range_rects(TextSelection::new(
                        Some(Cursor::new(0, 0)),
                        Some(Cursor::new(1, last)),
                    ))
                    .unwrap();
                assert!(ranges.len() > 2);
                let palette = |thickness| {
                    TextSpanPaints::new([TextSpanPaint {
                        metadata: 7,
                        color: None,
                        underline: Some(TextUnderline::new(3., thickness).unwrap()),
                    }])
                    .unwrap()
                };
                let buffer = text.get_buffer();
                let rects = span_underline_rects(
                    tileink::text_layout_runs(&buffer),
                    &palette(1.),
                    |_, _| true,
                )
                .unwrap();
                assert_eq!(rects.len(), ranges.len());
                for (bar, &(x, _, width, _)) in rects.iter().zip(&ranges) {
                    assert!((bar.rect.x0 - f64::from(x)).abs() < 0.001);
                    assert!((bar.rect.width() - f64::from(width)).abs() < 0.001);
                    assert_eq!(bar.color, Some([0, 0, 255, 255]));
                }
                assert!(
                    span_underline_rects(
                        tileink::text_layout_runs(&buffer),
                        &palette(0.),
                        |_, _| true
                    )
                    .unwrap()
                    .is_empty()
                );
                let first = span_underline_rects(
                    tileink::text_layout_runs(&buffer),
                    &palette(1.),
                    |line, _| line == 0,
                )
                .unwrap();
                assert_eq!(first.len(), 1);
                assert_eq!(first[0].rect, rects[0].rect);
                assert!(
                    span_underline_rects(
                        tileink::text_layout_runs(&buffer),
                        &TextSpanPaints::default(),
                        |_, _| true
                    )
                    .unwrap()
                    .is_empty()
                );
            });
        }
    }
}
