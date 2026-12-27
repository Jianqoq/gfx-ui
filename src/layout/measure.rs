//! Intrinsic text measurement owned by layout, sharing the element's shaped buffer.
use std::{cell::RefCell, num::NonZeroUsize, rc::Rc};

use cosmic_text::{Buffer, FontSystem, Wrap};
use taffy::{AvailableSpace, Size};

#[derive(Clone)]
pub(crate) struct TextMeasureContext {
    pub(crate) buffer: Rc<RefCell<Buffer>>,
    pub(crate) line_limit: Option<NonZeroUsize>,
}

impl TextMeasureContext {
    pub(crate) fn measure(
        &mut self,
        font_system: &mut FontSystem,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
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

        shaped_text_size(&buffer, self.line_limit)
    }
}

/// Intrinsic metrics are logical layout units. Pixel fitting belongs to paint, not each text
/// leaf: rounding a 19.25px line to 20px changes flex geometry and accumulates down a form.
pub(crate) fn shaped_text_size(buffer: &Buffer, line_limit: Option<NonZeroUsize>) -> Size<f32> {
    buffer
        .layout_runs()
        .enumerate()
        .fold(Size::ZERO, |size, (index, run)| Size {
            width: size.width.max(run.line_w),
            height: if line_limit.is_none_or(|limit| index < limit.get()) {
                size.height.max(run.line_top + run.line_height)
            } else {
                size.height
            },
        })
}
