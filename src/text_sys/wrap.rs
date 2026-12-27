/// How legal soft-wrap opportunities are selected. This never changes word/glyph policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextWrapStyle {
    #[default]
    Auto,
    /// Balance the breaks of paragraphs with at most six visual rows.
    Balance,
    /// Score the trailing rows to avoid short final lines.
    Pretty,
}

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
    /// Fit long tokens at finite widths while retaining whole words in min-content sizing.
    BreakWord,
}

impl TextWrap {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Wrap {
        match self {
            TextWrap::Word => cosmic_text::Wrap::Word,
            TextWrap::Glyph => cosmic_text::Wrap::Glyph,
            TextWrap::WordOrGlyph | TextWrap::BreakWord => cosmic_text::Wrap::WordOrGlyph,
            TextWrap::None => cosmic_text::Wrap::None,
        }
    }
}
