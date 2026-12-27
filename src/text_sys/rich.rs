//! Immutable, validated inline text declarations independent of a particular shaper.
use crate::{
    Color,
    text::{Family, FontFeatures, TextStretch, TextWeight},
};

/// Optional per-span declarations. Missing values inherit the owning Text's resolved defaults.
/// Font size and line height are independent logical-pixel values; tracking is in em, as on Text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextSpanStyle {
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
    pub family: Option<Family>,
    pub weight: Option<TextWeight>,
    pub stretch: Option<TextStretch>,
    pub letter_spacing: Option<f32>,
    pub font_features: Option<FontFeatures>,
    pub color: Option<Color>,
    pub italic: bool,
}
/// One authored span. Metadata is application-owned and survives shaping, wrapping and ellipsis.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub style: TextSpanStyle,
    pub metadata: usize,
}
impl TextSpan {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}
/// A validated immutable sequence. Text, whitespace and paragraph endings remain exactly authored.
/// CSS whitespace collapsing or inline navigation belongs to the native paragraph adapter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText {
    spans: Vec<TextSpan>,
}
impl RichText {
    pub fn new(spans: impl IntoIterator<Item = TextSpan>) -> anyhow::Result<Self> {
        let spans: Vec<_> = spans.into_iter().collect();
        for span in &spans {
            for (name, value) in [
                ("font size", span.style.font_size),
                ("line height", span.style.line_height),
            ] {
                if let Some(value) = value {
                    anyhow::ensure!(
                        value.is_finite() && value > 0.,
                        "text span {name} must be finite and positive"
                    );
                }
            }
            if let Some(value) = span.style.letter_spacing {
                anyhow::ensure!(value.is_finite(), "text span letter spacing must be finite");
            }
        }
        Ok(Self { spans })
    }
    pub fn spans(&self) -> &[TextSpan] {
        &self.spans
    }
}
