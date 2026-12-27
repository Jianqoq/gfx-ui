//! Balanced wrapping chooses breaks without editing source or changing its host.
use cosmic_text::{Align, Buffer, LayoutLine, ShapeLine, Wrap};

// The pinned Chromium behavior bounds balancing to six greedy rows.
pub(crate) const MAX_BALANCED_LINES: usize = 6;

#[derive(Clone, Copy)]
pub(crate) struct WrapOptions {
    font_size: f32,
    wrap: Wrap,
    monospace_width: Option<f32>,
    hinting: cosmic_text::Hinting,
}
impl WrapOptions {
    pub(crate) fn from_buffer(buffer: &Buffer) -> Self {
        Self {
            font_size: buffer.metrics().font_size,
            wrap: buffer.wrap(),
            monospace_width: buffer.monospace_width(),
            hinting: buffer.hinting(),
        }
    }
    pub(crate) fn with_wrap(mut self, wrap: Wrap) -> Self {
        self.wrap = wrap;
        self
    }

    pub(crate) fn layout_shape(
        self,
        shape: &ShapeLine,
        width: f32,
        result: &mut Vec<LayoutLine>,
        scratch: &mut cosmic_text::ShapeBuffer,
    ) {
        shape.layout_to_buffer(
            scratch,
            self.font_size,
            Some(width),
            self.wrap,
            cosmic_text::Ellipsize::None,
            Some(Align::Left),
            result,
            self.monospace_width,
            self.hinting,
        );
    }
}

fn search_width(
    shape: &ShapeLine,
    options: WrapOptions,
    width: f32,
    reference: &[LayoutLine],
) -> Option<f32> {
    if options.wrap == Wrap::None || !width.is_finite() || width <= 0.0 {
        return None;
    }
    let mut scratch = cosmic_text::ShapeBuffer::default();
    let mut lines = Vec::new();
    let count = reference.len();
    // CSS permits auto for over ten lines. Short paragraphs must retain their line count.
    if !(2..=MAX_BALANCED_LINES).contains(&count) {
        return None;
    }
    let mut best_variance = variance(reference)?;
    if best_variance == 0.0 {
        return None;
    }
    let (mut low, mut high) = (0.0, width);
    let mut best = None;
    // Logical-pixel search, independent of monitor scale. Every trial reuses shaping
    // and scratch allocations; logical source and the host extent remain untouched.
    for _ in 0..32 {
        if high - low <= 1.0 {
            break;
        }
        let candidate = low.midpoint(high);
        if candidate == low || candidate == high {
            break;
        }
        options.layout_shape(shape, candidate, &mut lines, &mut scratch);
        if lines.len() != count {
            low = candidate;
            continue;
        }
        high = candidate;
        if let Some(score) = variance(&lines)
            && score <= best_variance
            && (score < best_variance || best.is_some())
        {
            best_variance = score;
            best = Some(candidate);
        }
    }
    best
}

/// Reflow cached shaped words, then align against the unchanged full content box.
pub(crate) fn balanced_lines(
    shape: &ShapeLine,
    source: &str,
    align: Option<Align>,
    options: WrapOptions,
    width: f32,
    reference: &[LayoutLine],
) -> Option<Vec<LayoutLine>> {
    let selected = search_width(shape, options, width, reference)?;
    let mut lines = Vec::new();
    options.layout_shape(
        shape,
        selected,
        &mut lines,
        &mut cosmic_text::ShapeBuffer::default(),
    );
    align_rows(
        &mut lines, source, shape.rtl, align, options, selected, width,
    );
    Some(lines)
}

/// Rebase selected glyph rows to the real host without changing logical text or metrics.
pub(crate) fn align_rows(
    lines: &mut [LayoutLine],
    source: &str,
    rtl: bool,
    align: Option<Align>,
    options: WrapOptions,
    layout_width: f32,
    host_width: f32,
) {
    let align = align.unwrap_or(if rtl { Align::Right } else { Align::Left });
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter_mut().enumerate() {
        let origin = |align: Align, width: f32| {
            let correction = match (align, rtl) {
                (Align::Left, false) | (Align::Right, true) | (Align::Justified, _) => 0.0,
                (Align::Center, _) => (width - line.w).max(0.0) * 0.5,
                _ => (width - line.w).max(0.0),
            };
            let x = if rtl { width - correction } else { correction };
            if options.hinting == cosmic_text::Hinting::Enabled {
                x.round()
            } else {
                x
            }
        };
        let mut delta = origin(align, host_width) - origin(Align::Left, layout_width);
        let blank = |g: &cosmic_text::LayoutGlyph| {
            g.start < g.end
                && source
                    .get(g.start..g.end)
                    .is_some_and(|part| part.chars().all(char::is_whitespace))
        };
        let spaces = line.glyphs.iter().filter(|g| blank(g)).count();
        let expansion = if align == Align::Justified && index != last && spaces > 0 {
            (host_width - line.w).max(0.0) / spaces as f32
        } else {
            0.0
        };
        let mut added = 0.0;
        for glyph in &mut line.glyphs {
            let extra = if expansion > 0.0 && blank(glyph) {
                let mut advance = glyph.w + expansion;
                if let Some(step) = options.monospace_width {
                    advance = (advance / step).round() * step;
                }
                if options.hinting == cosmic_text::Hinting::Enabled {
                    advance = advance.round();
                }
                advance - glyph.w
            } else {
                0.0
            };
            if rtl {
                delta -= extra;
            }
            glyph.x += delta;
            glyph.w += extra;
            if !rtl {
                delta += extra;
            }
            added += extra;
        }
        line.w += added;
    }
}

fn variance(lines: &[LayoutLine]) -> Option<f64> {
    if lines.is_empty() || lines.iter().any(|line| !line.w.is_finite()) {
        return None;
    }
    let mean = lines.iter().map(|line| f64::from(line.w)).sum::<f64>() / lines.len() as f64;
    Some(
        lines
            .iter()
            .map(|line| (f64::from(line.w) - mean).powi(2))
            .sum::<f64>()
            / lines.len() as f64,
    )
}

#[cfg(test)]
mod tests;
