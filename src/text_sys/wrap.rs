#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextWrap {
    /// No wrapping
    None,
    /// Wraps at a glyph level
    Glyph,
    /// Wraps at the word level
    Word,
    /// Wraps at the word level, or fallback to glyph level if a word can't fit on a line by itself
    WordOrGlyph,
}

impl TextWrap {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Wrap {
        match self {
            TextWrap::Word => cosmic_text::Wrap::Word,
            TextWrap::Glyph => cosmic_text::Wrap::Glyph,
            TextWrap::WordOrGlyph => cosmic_text::Wrap::WordOrGlyph,
            TextWrap::None => cosmic_text::Wrap::None,
        }
    }
}
