//! Compose inline leading from the root font strut and the styled, already-shaped runs.
use crate::elements::text::metrics::{FontLineMetrics, font_metrics_at};
use cosmic_text::{Attrs, FontSystem, LayoutLine, fontdb};
use rustc_hash::FxHashMap;
use tileink::TextLinePlacement;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LineBox {
    pub above: f32,
    pub below: f32,
}

impl LineBox {
    pub(super) fn with_leading(metrics: FontLineMetrics, height: f32) -> Self {
        let above = metrics.ascent + ((height - metrics.ascent - metrics.descent) * 0.5).floor();
        Self {
            above,
            below: height - above,
        }
    }

    pub(super) fn height(self) -> f32 {
        self.above + self.below
    }

    pub(super) fn placement(self) -> Option<TextLinePlacement> {
        TextLinePlacement::new(self.height(), self.above)
    }

    fn include(&mut self, other: Self) {
        self.above = self.above.max(other.above);
        self.below = self.below.max(other.below);
    }
}

pub(super) type RunStyles = FxHashMap<(fontdb::ID, u16, u32, u32), Option<LineBox>>;

pub(super) fn compose(
    line: &LayoutLine,
    strut: LineBox,
    default_height: f32,
    fonts: &mut FontSystem,
    styles: &mut RunStyles,
) -> LineBox {
    let mut composed = strut;
    let mut previous = None;
    for glyph in &line.glyphs {
        let height = glyph.line_height_opt.unwrap_or(default_height);
        let key = (
            glyph.font_id,
            glyph.font_weight.0,
            glyph.font_size.to_bits(),
            height.to_bits(),
        );
        if previous.replace(key) == Some(key) {
            continue;
        }
        let glyph_box = styles.entry(key).or_insert_with(|| {
            let attrs = Attrs::new().weight(glyph.font_weight);
            font_metrics_at(glyph.font_id, &attrs, glyph.font_size, fonts)
                .map(|metrics| LineBox::with_leading(metrics, height))
        });
        if let Some(glyph_box) = glyph_box {
            composed.include(*glyph_box);
        }
    }
    composed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combine_each_runs_half_leading_before_measuring_the_line() {
        let small = FontLineMetrics {
            ascent: 14.,
            descent: 3.,
            leading: 0.,
        };
        let large = FontLineMetrics {
            ascent: 21.,
            descent: 5.,
            leading: 0.,
        };
        let uniform = LineBox::with_leading(small, 28.);
        assert_eq!((uniform.height(), uniform.above), (28., 19.));

        let mut fixed = uniform;
        fixed.include(LineBox::with_leading(large, 28.));
        assert_eq!((fixed.height(), fixed.above), (31., 22.));

        let mut relative = uniform;
        relative.include(LineBox::with_leading(large, 44.));
        assert_eq!((relative.height(), relative.above), (44., 30.));

        let mut tight = LineBox::with_leading(small, 12.);
        tight.include(LineBox::with_leading(large, 12.));
        assert_eq!((tight.height(), tight.above), (15., 14.));
    }
}
