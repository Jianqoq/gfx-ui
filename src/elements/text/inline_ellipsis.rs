//! A paint projection of the styled inline-end edge, with unchanged layout and source ranges.
use super::{
    flow::Config,
    paint::{MarkerPaint, MarkerPosition},
    visual_clusters,
};
use crate::{
    rendering::backend::{
        TextContext,
        kurbo::{Point, Rect},
    },
    text::TextUnderline,
};
use cosmic_text::{Buffer, FontSystem, LayoutGlyph, LayoutRun, Shaping, Wrap};
use smallvec::SmallVec;
use std::ops::Range;

#[derive(Default)]
pub(super) struct InlineEllipsis {
    lines: SmallVec<[Line; 1]>,
    marker: Option<Buffer>,
    advance: f32,
}

struct Line {
    position: MarkerPosition,
    kept: Vec<Range<usize>>,
}

impl InlineEllipsis {
    pub(super) fn prepare<'a>(
        fonts: &mut FontSystem,
        config: &Config,
        runs: impl Iterator<Item = LayoutRun<'a>>,
        width: f32,
    ) -> Self {
        let mut result = Self::default();
        if width <= 0.0 || !width.is_finite() {
            return result;
        }

        for (index, run) in runs.enumerate() {
            let overflowing = run.glyphs.iter().any(|g| {
                if run.rtl {
                    g.x.min(g.x + g.w) < -0.001
                } else {
                    g.x.max(g.x + g.w) > width + 0.001
                }
            });
            if !overflowing {
                continue;
            }
            let marker = result.marker.get_or_insert_with(|| {
                let mut buffer = Buffer::new(fonts, config.metrics);
                buffer.set_wrap(Wrap::None);
                buffer.set_text("…", &config.attrs, Shaping::Advanced, None);
                buffer.shape_until_scroll(fonts, false);
                buffer
            });
            let Some(marker_run) = marker.layout_runs().next() else {
                continue;
            };
            result.advance = marker_run.line_w;
            if result.advance <= 0.0 {
                continue;
            }

            let mut clusters = visual_clusters::clusters(&run);
            // A grapheme at the inline-start edge survives even when it and the marker
            // cannot both fit. The content clip trims their ink in this case.
            let first = clusters
                .iter()
                .min_by(|a, b| {
                    if run.rtl {
                        b.right.total_cmp(&a.right)
                    } else {
                        a.left.total_cmp(&b.left)
                    }
                })
                .copied();
            clusters.retain(|cluster| {
                if run.rtl {
                    cluster.left >= result.advance
                } else {
                    cluster.right <= width - result.advance
                }
            });
            if clusters.is_empty() {
                clusters.extend(first);
            }
            let x = if run.rtl {
                clusters
                    .iter()
                    .map(|c| c.left)
                    .reduce(f32::min)
                    .unwrap_or(width)
                    - result.advance
            } else {
                clusters
                    .iter()
                    .map(|c| c.right)
                    .reduce(f32::max)
                    .unwrap_or(0.)
            };
            result.lines.push(Line {
                position: MarkerPosition {
                    line: index,
                    origin: Point::new(f64::from(x), f64::from(run.line_y - marker_run.line_y)),
                    baseline: run.line_y,
                },
                kept: visual_clusters::ranges(clusters),
            });
        }

        result
    }

    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub(super) fn includes(&self, line: usize, glyph: &LayoutGlyph) -> bool {
        self.lines
            .binary_search_by_key(&line, |plan| plan.position.line)
            .ok()
            .is_none_or(|index| visual_clusters::includes(&self.lines[index].kept, glyph))
    }

    pub(super) fn paint(
        &mut self,
        fonts: &mut FontSystem,
        context: &mut TextContext,
    ) -> Option<MarkerPaint> {
        if self.is_empty() {
            return None;
        }
        Some(MarkerPaint {
            layout: context.layout_buffer(fonts, self.marker.as_mut()?),
            positions: self.lines.iter().map(|line| line.position).collect(),
        })
    }

    pub(super) fn underlines(
        &self,
        underline: TextUnderline,
    ) -> impl Iterator<Item = (usize, f32, Rect)> + '_ {
        self.lines.iter().map(move |line| {
            let position = line.position;
            let x = position.origin.x;
            let y = f64::from(position.baseline + underline.offset());
            (
                position.line,
                position.baseline,
                Rect::new(
                    x,
                    y,
                    x + f64::from(self.advance),
                    y + f64::from(underline.thickness()),
                ),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        build::Widget,
        elements::Text,
        layout::StyleExt,
        prelude::px,
        testing::{semantic_snapshot, with_build_context},
        text::{Family, TextAlign, TextDirection, TextEllipsize, TextWrap, TextWrapStyle},
    };

    #[test]
    fn inline_ellipsis_keeps_the_visual_start_for_both_directions() {
        with_build_context(|ctx| {
            ctx.font_system
                .db_mut()
                .load_font_data(include_bytes!("../../../tests/fonts/Inter.ttf").to_vec());
            let mut text = Text::build(ctx).unwrap();
            let source = "BTC 63,420.50 USDT";
            text.text(format!("{source}\nAAPL\n{source}"))
                .font_size(14.)
                .line_height(24.)
                .family(Family::Name("Inter"))
                .align(TextAlign::Left)
                .wrap_style(TextWrapStyle::Auto)
                .ellipsize(TextEllipsize::InlineEnd);
            text.wrap(TextWrap::None);

            for (direction, width, expected, markers) in [
                (TextDirection::Rtl, 80., ".50 USDT", vec![0, 2]),
                (TextDirection::Ltr, 80., "BTC 63,4", vec![0, 2]),
                (TextDirection::Rtl, 6., "T", vec![0, 1, 2]),
                (TextDirection::Ltr, 6., "B", vec![0, 1, 2]),
                (TextDirection::Rtl, 200., source, Vec::new()),
            ] {
                text.direction(direction).width(px(width));
                semantic_snapshot(text.as_mut(), ctx, (260., 150.)).unwrap();

                let flow = text.flow.borrow();
                let buffer = text.get_buffer();
                let plan = flow.inline_ellipsis(ctx.font_system, &buffer);
                assert_eq!(
                    plan.lines
                        .iter()
                        .map(|line| line.position.line)
                        .collect::<Vec<_>>(),
                    markers
                );
                let run = flow.runs(&buffer).next().unwrap();
                let mut kept = run
                    .glyphs
                    .iter()
                    .filter(|g| plan.includes(0, g))
                    .map(|g| (g.start, g.end))
                    .collect::<Vec<_>>();
                kept.sort_unstable();
                kept.dedup();
                let copy = kept
                    .into_iter()
                    .map(|(start, end)| &run.text[start..end])
                    .collect::<String>();
                assert_eq!(copy, expected);
                if let Some(line) = plan.lines.first() {
                    let (first, last) = run
                        .glyphs
                        .iter()
                        .filter(|g| plan.includes(0, g))
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), g| {
                            (a.min(g.x), b.max(g.x + g.w))
                        });
                    let marker = line.position.origin.x as f32;
                    if run.rtl {
                        assert!((marker + plan.advance - first).abs() < 0.001);
                    } else {
                        assert!((marker - last).abs() < 0.001);
                    }
                }
            }

            let prefix = "AAPL ";
            text.text(format!("{prefix}e\u{301}")).width(px(6.));
            semantic_snapshot(text.as_mut(), ctx, (260., 150.)).unwrap();
            let flow = text.flow.borrow();
            let buffer = text.get_buffer();
            let plan = flow.inline_ellipsis(ctx.font_system, &buffer);
            let kept = &plan.lines[0].kept;
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0], prefix.len()..prefix.len() + "e\u{301}".len());
        });
    }
}
