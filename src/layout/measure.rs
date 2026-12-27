//! Native leaf measurement owned by layout, retaining each element's content.
use std::{cell::RefCell, num::NonZeroUsize, rc::Rc};

use cosmic_text::{Buffer, FontSystem, Wrap};
use taffy::{AvailableSpace, Size};

use crate::{
    elements::text::flow::{ObjectLayout, Prepared, ellipsis},
    text::TextWrap,
    text_sys::{balance::WrapOptions, bidi, unwrapped},
};

/// Private leaf content, measured through the official Taffy leaf callback.
/// Text retains its shaping buffer; replaced content keeps only its natural dimensions.
#[derive(Clone)]
pub(crate) enum MeasureContext {
    Text(TextMeasureContext),
    Replaced(Size<f32>),
}
impl MeasureContext {
    /// Keep an intrinsic query from installing widths and rows in the presented text.
    pub(super) fn intrinsic_snapshot(&self) -> Self {
        match self {
            Self::Replaced(size) => Self::Replaced(*size),
            Self::Text(text) => {
                let mut copy = text.clone();
                copy.buffer = Rc::new(RefCell::new(text.buffer.borrow().clone()));
                copy.flow = Rc::new(RefCell::new(text.flow.borrow().measurement_snapshot()));
                Self::Text(copy)
            }
        }
    }

    pub(crate) fn measure(
        &mut self,
        font_system: &mut FontSystem,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
        match self {
            Self::Text(text) => text.measure(font_system, available_space),
            Self::Replaced(size) => *size,
        }
    }
}

pub(crate) fn project_natural_aspect(style: &mut taffy::Style, size: Size<f32>) {
    if style.aspect_ratio.is_none()
        && (style.size.width == taffy::Dimension::auto()
            || style.size.height == taffy::Dimension::auto())
    {
        // A valid pair of dimensions may still have an unrepresentable f32 quotient.
        let ratio = size.width / size.height;
        style.aspect_ratio = (ratio.is_finite() && ratio > 0.).then_some(ratio);
    }
}

#[derive(Clone)]
pub(crate) struct TextMeasureContext {
    buffer: Rc<RefCell<Buffer>>,
    line_limit: Option<NonZeroUsize>,
    flow: Rc<RefCell<Prepared>>,
    wrap: TextWrap,
    min_content: Option<Size<f32>>,
    obscured: bool,
    fit_wrapped_width: bool,
}

impl TextMeasureContext {
    pub(crate) fn new(
        buffer: Rc<RefCell<Buffer>>,
        line_limit: Option<NonZeroUsize>,
        flow: Rc<RefCell<Prepared>>,
        wrap: TextWrap,
    ) -> Self {
        Self {
            buffer,
            line_limit,
            flow,
            wrap,
            min_content: None,
            obscured: false,
            fit_wrapped_width: false,
        }
    }

    pub(crate) fn with_obscured_text(mut self, obscured: bool) -> Self {
        self.obscured = obscured;
        self
    }

    pub(crate) fn with_fit_wrapped_width(mut self, enabled: bool) -> Self {
        self.fit_wrapped_width = enabled;
        self
    }

    pub(super) fn accessible_text(&self) -> Option<String> {
        if self.obscured {
            return None;
        }
        let text = crate::elements::text::buffer_text(&self.buffer.borrow());
        (!text.trim().is_empty()).then_some(text)
    }

    pub(crate) fn measure(
        &mut self,
        font_system: &mut FontSystem,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
        if self.wrap == TextWrap::BreakWord && available_space.width == AvailableSpace::MinContent {
            return *self.min_content.get_or_insert_with(|| {
                let mut buffer = self.buffer.borrow_mut();
                let flow = self.flow.borrow();
                let objects = flow.measure_object_layout(font_system, buffer.metrics().font_size);
                min_content_words(&mut buffer, font_system, self.line_limit, objects)
            });
        }
        let measure_width = match self.buffer.borrow().wrap() {
            Wrap::None => None,
            Wrap::Glyph | Wrap::Word | Wrap::WordOrGlyph => match available_space.width {
                AvailableSpace::Definite(width) => Some(width),
                // Min-content asks for the smallest soft-wrap opportunity, not the unwrapped
                // maximum. Zero width lets the selected Word/Glyph policy resolve that minimum.
                AvailableSpace::MinContent => Some(0.0),
                AvailableSpace::MaxContent => None,
            },
        };
        let mut buffer = self.buffer.borrow_mut();
        buffer.set_size(measure_width, None);
        buffer.shape_until_scroll(font_system, false);

        let mut flow = self.flow.borrow_mut();
        flow.prepare(font_system, &mut buffer);
        let projected =
            flow.active_exclusion(&buffer).is_some() || !flow.inline_object_metrics().is_empty();
        let measured_rows = if projected {
            usize::MAX
        } else {
            self.line_limit.map_or(usize::MAX, NonZeroUsize::get)
        };
        let measure_prepared_width = projected || ellipsis::uses_initial_end_row(&buffer);
        let intrinsic_width = if measure_prepared_width {
            0.0
        } else if flow.has_bidi_projection() {
            // Block clamping limits height. Intrinsic width still considers every source row.
            flow.runs(&buffer).map(|row| row.line_w).fold(0.0, f32::max)
        } else {
            shaped_text_size(&buffer, self.line_limit).width
        };
        let mut previous_paragraph = None;
        let fit_width = measure_width.filter(|width| self.fit_wrapped_width && width.is_finite());
        flow.runs(&buffer).take(measured_rows).enumerate().fold(
            Size {
                width: intrinsic_width,
                height: 0.0,
            },
            |mut size, (index, run)| {
                if measure_prepared_width {
                    size.width = size.width.max(run.line_w);
                }
                if let Some(width) = fit_width
                    && previous_paragraph.replace(run.line_i) == Some(run.line_i)
                {
                    // A soft wrap consumes the column. Using only the longest glyph row
                    // would make layout shrink the box and prepare the text at a new width.
                    size.width = size.width.max(width);
                }
                if self.line_limit.is_none_or(|limit| index < limit.get()) {
                    size.height = size.height.max(run.line_top + run.line_height);
                }
                size
            },
        )
    }
}

// Emergency breaks affect the placed text only. Measure normal breaks using the shared
// paragraph shaping and scratch layout so min-content probes leave prepared rows intact.
fn min_content_words(
    buffer: &mut Buffer,
    fonts: &mut FontSystem,
    line_limit: Option<NonZeroUsize>,
    objects: ObjectLayout<'_>,
) -> Size<f32> {
    let options = WrapOptions::from_buffer(buffer).with_wrap(Wrap::Word);
    let metrics = buffer.metrics();
    let tabs = buffer.tab_width();
    let direction = buffer.direction();
    let mut scratch = cosmic_text::ShapeBuffer::default();
    let mut rows = Vec::new();
    let mut size = Size::ZERO;
    let mut remaining = line_limit.map_or(usize::MAX, NonZeroUsize::get);
    for line in &mut buffer.lines {
        line.shape(fonts, tabs, direction);
        let projected = objects.shape(line, metrics);
        let original = line.shape_opt().expect("shaped line");
        let corrected = if projected.is_none() {
            bidi::corrected_shape(original, line.attrs_list())
        } else {
            None
        };
        let shape = projected
            .as_ref()
            .or(corrected.as_ref())
            .unwrap_or(original);
        options.layout_shape(shape, 0.0, &mut rows, &mut scratch);
        if projected.is_some() {
            objects.fit_rows(line.text(), metrics.line_height, &mut rows);
        }
        for row in &rows {
            size.width = size.width.max(row.w);
            if remaining != 0 {
                size.height += row.line_height_opt.unwrap_or(metrics.line_height);
                remaining -= 1;
            }
        }
    }
    size
}
/// Intrinsic metrics are logical layout units. Pixel fitting belongs to paint, not each text
/// leaf: rounding a 19.25px line to 20px changes flex geometry and accumulates down a form.
pub(crate) fn shaped_text_size(buffer: &Buffer, line_limit: Option<NonZeroUsize>) -> Size<f32> {
    buffer
        .layout_runs()
        .enumerate()
        .fold(Size::ZERO, |size, (index, run)| Size {
            width: size.width.max(
                buffer.lines[run.line_i]
                    .shape_opt()
                    .and_then(|shape| unwrapped::corrected_width(buffer, shape, run.line_w))
                    .unwrap_or(run.line_w),
            ),
            height: if line_limit.is_none_or(|limit| index < limit.get()) {
                size.height.max(run.line_top + run.line_height)
            } else {
                size.height
            },
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{elements::text::flow::Objects, testing::with_build_context};
    use cosmic_text::{Attrs, Metrics, Shaping};

    fn context(wrap: TextWrap) -> TextMeasureContext {
        let mut buffer = Buffer::new_empty(Metrics::new(14.0, 22.75));
        buffer.set_text(
            "Before SupercalifragilisticexpialidociousVeryLongToken after\nOrdinary words",
            &Attrs::new().family(cosmic_text::Family::Name("Inter")),
            Shaping::Advanced,
            None,
        );
        buffer.set_wrap(wrap.to_cosmic());
        TextMeasureContext::new(
            Rc::new(RefCell::new(buffer)),
            None,
            Default::default(),
            wrap,
        )
    }

    #[test]
    fn fit_wrapped_width_uses_the_column_only_for_a_real_soft_wrap() {
        with_build_context(|ctx| {
            let fonts = &mut *ctx.font_system;
            fonts
                .db_mut()
                .load_font_data(include_bytes!("../../tests/fonts/Inter.ttf").to_vec());
            let text = |value| {
                let metrics = Metrics::new(14.0, 20.0);
                let mut buffer = Buffer::new_empty(metrics);
                buffer.set_text(
                    value,
                    &Attrs::new().family(cosmic_text::Family::Name("Inter")),
                    Shaping::Advanced,
                    None,
                );
                buffer.set_wrap(Wrap::Word);
                TextMeasureContext::new(
                    Rc::new(RefCell::new(buffer)),
                    None,
                    Default::default(),
                    TextWrap::Word,
                )
            };
            let width = 168.0;
            let available = Size {
                width: AvailableSpace::Definite(width),
                height: AvailableSpace::MaxContent,
            };
            let source =
                "The alert description has enough text to wrap and needs to avoid a short ending.";
            let wrapped = text(source).measure(fonts, available);
            assert!(wrapped.width < width && wrapped.height > 20.0);
            let fit = text(source)
                .with_fit_wrapped_width(true)
                .measure(fonts, available);
            assert_eq!(
                fit,
                Size {
                    width,
                    height: wrapped.height
                }
            );
            for source in [
                "Short confirmation.",
                "Short\nConfirmation.",
                "UnbreakableTokenUnbreakableTokenUnbreakableToken",
            ] {
                let natural = text(source).measure(fonts, available);
                assert_eq!(
                    text(source)
                        .with_fit_wrapped_width(true)
                        .measure(fonts, available),
                    natural
                );
            }
            for width in [AvailableSpace::MinContent, AvailableSpace::MaxContent] {
                let available = Size {
                    width,
                    height: AvailableSpace::MaxContent,
                };
                assert_eq!(
                    text(source)
                        .with_fit_wrapped_width(true)
                        .measure(fonts, available),
                    text(source).measure(fonts, available),
                );
            }
        });
    }

    #[test]
    fn intrinsic_inline_snapshot_keeps_the_presented_text_rows() {
        with_build_context(|ctx| {
            let fonts = &mut *ctx.font_system;
            fonts
                .db_mut()
                .load_font_data(include_bytes!("../../tests/fonts/Inter.ttf").to_vec());
            let mut text = context(TextWrap::WordOrGlyph);
            let available = |width| Size {
                width,
                height: AvailableSpace::MaxContent,
            };
            let rendered = text.measure(fonts, available(AvailableSpace::Definite(125.0)));
            let buffer = text.buffer.clone();
            let rows = || {
                buffer
                    .borrow()
                    .layout_runs()
                    .map(|run| (run.line_w, run.line_height))
                    .collect::<Vec<_>>()
            };
            let before = rows();
            let mut snapshot = MeasureContext::Text(text).intrinsic_snapshot();
            let minimum = snapshot.measure(fonts, available(AvailableSpace::MinContent));
            let maximum = snapshot.measure(fonts, available(AvailableSpace::MaxContent));
            assert!(minimum.width < rendered.width);
            assert!(maximum.width > rendered.width);
            assert_eq!(buffer.borrow().size(), (Some(125.0), None));
            assert_eq!(rows(), before);
        });
    }

    #[test]
    fn text_break_word_separates_intrinsic_measurement_from_visual_wrap() {
        with_build_context(|ctx| {
            let fonts = &mut *ctx.font_system;
            fonts
                .db_mut()
                .load_font_data(include_bytes!("../../tests/fonts/Inter.ttf").to_vec());
            let mut word = context(TextWrap::Word);
            let mut fallback = context(TextWrap::WordOrGlyph);
            let mut break_word = context(TextWrap::BreakWord);
            let min = Size {
                width: AvailableSpace::MinContent,
                height: AvailableSpace::MaxContent,
            };
            let narrow = Size {
                width: AvailableSpace::Definite(125.0),
                height: AvailableSpace::MaxContent,
            };
            let max = Size {
                width: AvailableSpace::MaxContent,
                height: AvailableSpace::MaxContent,
            };

            let expected_min = word.measure(fonts, min);
            assert!(expected_min.width > 300.0);
            assert!(fallback.measure(fonts, min).width < expected_min.width / 10.0);
            let expected_narrow = fallback.measure(fonts, narrow);
            assert!(expected_narrow.height > word.measure(fonts, narrow).height);
            assert_eq!(break_word.measure(fonts, narrow), expected_narrow);
            let visible = break_word
                .buffer
                .borrow()
                .layout_runs()
                .map(|run| (run.line_w, run.line_height))
                .collect::<Vec<_>>();
            assert_eq!(break_word.measure(fonts, min), expected_min);
            assert_eq!(break_word.measure(fonts, min), expected_min);
            let buffer = break_word.buffer.borrow();
            assert_eq!(buffer.size(), (Some(125.0), None));
            assert_eq!(buffer.wrap(), Wrap::WordOrGlyph);
            assert_eq!(
                buffer
                    .layout_runs()
                    .map(|run| (run.line_w, run.line_height))
                    .collect::<Vec<_>>(),
                visible
            );
            drop(buffer);
            assert_eq!(break_word.measure(fonts, max), fallback.measure(fonts, max));

            // A row cap constrains the block contribution while preserving full inline min-content.
            let mut clipped = context(TextWrap::BreakWord);
            clipped.line_limit = NonZeroUsize::new(1);
            let clipped = clipped.measure(fonts, min);
            assert_eq!(clipped.width, expected_min.width);
            assert_eq!(clipped.height, 22.75);
        });
    }

    #[test]
    fn min_content_reserves_the_full_inline_object_even_with_emergency_breaks() {
        with_build_context(|ctx| {
            let mut buffer = Buffer::new(ctx.font_system, Metrics::new(16., 24.));
            buffer.set_text(
                "A \u{fffc} B",
                &Attrs::new().metadata(7),
                Shaping::Advanced,
                None,
            );
            let object = crate::text::TextInlineObject::new(7, 94.75, 38., 25.5).unwrap();
            let objects = Objects::new([object]).unwrap();
            let measured = min_content_words(
                &mut buffer,
                ctx.font_system,
                None,
                ObjectLayout {
                    objects: &objects,
                    strut: None,
                },
            );
            assert_eq!(measured.width, 94.75);
            assert!(measured.height >= 38.);
        });
    }
}
