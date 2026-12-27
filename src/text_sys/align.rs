/// The base direction used to shape and reorder each paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Resolve the direction from each paragraph's first strong character.
    #[default]
    Auto,
    Ltr,
    Rtl,
}

impl TextDirection {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Direction {
        match self {
            Self::Auto => cosmic_text::Direction::Auto,
            Self::Ltr => cosmic_text::Direction::LeftToRight,
            Self::Rtl => cosmic_text::Direction::RightToLeft,
        }
    }
}

/// Inline edges used to resolve logical Start/End alignment at the Text leaf.
/// This controls alignment only; glyph bidi shaping remains the text engine's responsibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAlignDirection {
    Ltr,
    Rtl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Left,
    Right,
    Center,
    Justified,
    /// Logical inline start. Without an explicit edge direction, use paragraph auto alignment.
    Start,
    /// Logical inline end. Without an explicit edge direction, keep paragraph-end alignment.
    End,
}
impl TextAlign {
    pub(crate) fn to_cosmic(
        self,
        direction: Option<TextAlignDirection>,
    ) -> Option<cosmic_text::Align> {
        use TextAlignDirection::{Ltr, Rtl};
        use cosmic_text::Align;
        Some(match (self, direction) {
            (Self::Left, _) | (Self::Start, Some(Ltr)) | (Self::End, Some(Rtl)) => Align::Left,
            (Self::Right, _) | (Self::Start, Some(Rtl)) | (Self::End, Some(Ltr)) => Align::Right,
            (Self::Center, _) => Align::Center,
            (Self::Justified, _) => Align::Justified,
            (Self::End, None) => Align::End,
            (Self::Start, None) => return None,
        })
    }
}
