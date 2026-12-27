//! Interaction paint is independent of immutable rich text and its shaping attributes.
use crate::{Color, text::TextUnderline};
/// Paint override for application-owned glyph metadata. Color replaces authored/inherited color;
/// underline adds a decoration without changing line metrics or source text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSpanPaint {
    pub metadata: usize,
    pub color: Option<Color>,
    pub underline: Option<TextUnderline>,
}
/// Validated immutable paint lookup. Duplicate metadata is rejected before replacing a binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextSpanPaints {
    entries: Vec<TextSpanPaint>,
}
impl TextSpanPaints {
    pub fn new(entries: impl IntoIterator<Item = TextSpanPaint>) -> anyhow::Result<Self> {
        let mut entries: Vec<_> = entries.into_iter().collect();
        entries.sort_unstable_by_key(|paint| paint.metadata);
        anyhow::ensure!(
            entries
                .windows(2)
                .all(|pair| pair[0].metadata != pair[1].metadata),
            "text span paint metadata must be unique"
        );
        Ok(Self { entries })
    }
    pub fn entries(&self) -> &[TextSpanPaint] {
        &self.entries
    }
    pub fn get(&self, metadata: usize) -> Option<&TextSpanPaint> {
        self.entries
            .binary_search_by_key(&metadata, |paint| paint.metadata)
            .ok()
            .map(|i| &self.entries[i])
    }
    pub(crate) fn rgba(&self, metadata: usize, authored: Option<[u8; 4]>) -> Option<[u8; 4]> {
        self.get(metadata)
            .and_then(|paint| paint.color)
            .map(|c| [c.r, c.g, c.b, c.a])
            .or(authored)
    }
}
