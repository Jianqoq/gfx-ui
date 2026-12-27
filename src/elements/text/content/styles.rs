//! Resolve immutable style runs before changing the retained text buffer.
use super::{TextAttr, TextSource, metrics};
use crate::text::{Family, TextLineHeight, TextSpan};
use cosmic_text::{Attrs, AttrsList, Buffer, FontSystem, Metrics};
use std::ops::Range;

pub(super) struct Styles {
    defaults: Attrs<'static>,
    runs: Option<Vec<(Range<usize>, Attrs<'static>)>>,
}
impl Styles {
    pub fn plain(attr: &TextAttr, fonts: &FontSystem) -> Self {
        let mut defaults = attr.resolved_cosmic_attrs(fonts);
        super::super::font_matching::resolve_weight(&mut defaults, fonts);
        Self {
            defaults,
            runs: None,
        }
    }

    pub fn prepare(
        source: &TextSource,
        attr: &TextAttr,
        leading: TextLineHeight,
        fonts: &mut FontSystem,
    ) -> anyhow::Result<Self> {
        // Keep authored defaults until every span has inherited its own family/weight.
        // Resolving a static default 600 to 700 first would incorrectly make an Inter span 700.
        let mut prepared = Self {
            defaults: attr.resolved_cosmic_attrs(fonts),
            runs: None,
        };
        if let TextSource::Rich(value) = source {
            let value = value.get();
            let base_metrics = metrics(attr);
            let mut offset = 0;
            let mut runs = Vec::with_capacity(value.spans().len());
            for span in value.spans() {
                let range = offset..offset + span.text.len();
                offset = range.end;
                runs.push((
                    range,
                    span_attrs(
                        span,
                        &prepared.defaults,
                        attr.family,
                        base_metrics,
                        leading,
                        fonts,
                    )?,
                ));
            }
            prepared.runs = Some(runs);
        }
        super::super::font_matching::resolve_weight(&mut prepared.defaults, fonts);
        if let Some(runs) = &mut prepared.runs {
            for (_, attrs) in runs {
                super::super::font_matching::resolve_weight(attrs, fonts);
            }
        }
        Ok(prepared)
    }

    pub fn apply(
        self,
        buffer: &mut Buffer,
        attr: &TextAttr,
        source: Option<&TextSource>,
    ) -> (cosmic_text::Family<'static>, cosmic_text::Weight) {
        let font = (self.defaults.family, self.defaults.weight);
        if let Some(source) = source {
            source.apply_text(buffer, &self.defaults, attr);
        }
        match self.runs {
            None if source.is_none() => {
                for line in &mut buffer.lines {
                    line.set_attrs_list(AttrsList::new(&self.defaults));
                    line.set_align(attr.cosmic_align());
                }
            }
            None => {}
            Some(runs) => {
                let mut runs = runs.into_iter().peekable();
                let mut line_start = 0;
                for line in &mut buffer.lines {
                    let line_end = line_start + line.text().len();
                    let mut attrs = AttrsList::new(&self.defaults);
                    while let Some((range, style)) = runs.peek() {
                        if range.end <= line_start {
                            runs.next();
                            continue;
                        }
                        if range.start >= line_end {
                            break;
                        }
                        let start = range.start.max(line_start) - line_start;
                        let end = range.end.min(line_end) - line_start;
                        attrs.add_span(start..end, style);
                        if range.end <= line_end {
                            runs.next();
                        } else {
                            break;
                        }
                    }
                    line_start = line_end + line.ending().as_str().len();
                    line.set_attrs_list(attrs);
                    line.set_align(attr.cosmic_align());
                }
            }
        }
        buffer.set_metrics(metrics(attr));
        buffer.set_wrap(attr.wrap.to_cosmic());
        font
    }
}

fn span_attrs(
    span: &TextSpan,
    defaults: &Attrs<'static>,
    family: Family,
    metrics: Metrics,
    leading: TextLineHeight,
    fonts: &mut FontSystem,
) -> anyhow::Result<Attrs<'static>> {
    let style = &span.style;
    let mut attrs = defaults.clone().metadata(span.metadata);
    if let Some(value) = style.weight {
        attrs = attrs.weight(value.to_cosmic());
    }
    if let Some(value) = style.stretch {
        attrs = attrs.stretch(value.to_cosmic());
    }
    if style.italic {
        attrs = attrs.style(cosmic_text::Style::Italic);
    }
    if let Some(value) = style.letter_spacing {
        attrs = attrs.letter_spacing(value);
    }
    if let Some(value) = &style.font_features {
        attrs = attrs.font_features(value.to_cosmic());
    }
    if let Some(value) = style.color {
        attrs = attrs.color(cosmic_text::Color::rgba(value.r, value.g, value.b, value.a));
    }
    let size = style.font_size.unwrap_or(metrics.font_size);
    attrs.family = style.family.unwrap_or(family).at_size(size, fonts);
    let font_changed = size != metrics.font_size
        || attrs.family != defaults.family
        || attrs.weight != defaults.weight
        || attrs.stretch != defaults.stretch
        || attrs.style != defaults.style;
    let rule = style.line_height.unwrap_or(leading);
    if style.font_size.is_some()
        || style.line_height.is_some()
        || (rule == TextLineHeight::Normal && font_changed)
    {
        // Preserve the inherited rule through inline font overrides. The owner's resolved
        // pixels are only reusable for the same normal font; they are not a unitless rule.
        let height = match rule.pixels_at(size)? {
            Some(value) => value,
            None if leading == TextLineHeight::Normal && !font_changed => metrics.line_height,
            None => super::super::metrics::font_metrics_for_attrs(&attrs, size, fonts)
                .map(|value| value.height())
                .filter(|value| value.is_finite() && *value > 0.)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "normal inline line height requires finite, positive resolved font metrics"
                    )
                })?,
        };
        attrs = attrs.metrics(Metrics::new(size, height));
    }
    Ok(attrs)
}
