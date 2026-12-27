//! Ellipsis is a shaped display policy; the underlying text remains intact.
use std::num::NonZeroUsize;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextEllipsize {
    #[default]
    None,
    /// Ellipsize the visual end after this many wrapped lines in each logical paragraph.
    /// With TextWrap::None, the available width owns a single visual line.
    End(NonZeroUsize),
    /// Paint an ellipsis at the visual inline-end edge of overflowing rendered rows.
    InlineEnd,
    /// A global visual-line budget across paragraphs. Retains the complete untruncated layout
    /// for selection and scrolling, and projects an ellipsis onto the budget's last line.
    /// Content clipping remains the caller's overflow policy; an explicit taller box can
    /// reveal later lines, as with CSS block line clamping.
    LineClamp(NonZeroUsize),
}
impl TextEllipsize {
    pub(crate) fn line_limit(self) -> Option<NonZeroUsize> {
        match self {
            Self::LineClamp(lines) => Some(lines),
            _ => None,
        }
    }
    pub(crate) fn has_line_budget(self) -> bool {
        matches!(self, Self::End(_) | Self::LineClamp(_))
    }
    pub(crate) fn to_cosmic(self) -> cosmic_text::Ellipsize {
        match self {
            Self::None | Self::InlineEnd | Self::LineClamp(_) => cosmic_text::Ellipsize::None,
            Self::End(lines) => {
                cosmic_text::Ellipsize::End(cosmic_text::EllipsizeHeightLimit::Lines(lines.get()))
            }
        }
    }
}
