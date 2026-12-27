//! Keep unitless leading uncomputed until the actual Text leaf resolves its own font size.

/// An inheritable line-height declaration, independent of an owner's font-size declaration.
/// `Multiple` remains relative through descendant overrides; `Pixels` stays an exact length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextLineHeight {
    /// Exact logical pixels, including fractional lengths.
    Pixels(f32),
    /// A unitless multiplier of the consuming Text's effective font size.
    Multiple(f32),
    /// The resolved font's ascent, descent and leading, using native text metrics.
    Normal,
}

impl From<f32> for TextLineHeight {
    fn from(value: f32) -> Self {
        Self::Pixels(value)
    }
}

impl TextLineHeight {
    pub(crate) fn validate(self) -> anyhow::Result<()> {
        let value = match self {
            Self::Pixels(value) | Self::Multiple(value) => value,
            Self::Normal => return Ok(()),
        };
        anyhow::ensure!(
            value.is_finite() && value > 0.0,
            "inherited text line height must be finite and positive"
        );
        Ok(())
    }

    pub(crate) fn pixels_at(self, font_size: f32) -> anyhow::Result<Option<f32>> {
        let value = match self {
            Self::Pixels(value) => value,
            Self::Multiple(factor) => font_size * factor,
            Self::Normal => return Ok(None),
        };
        // Finite declarations may still overflow/underflow when combined at the leaf.
        // Reject that frame instead of passing invalid metrics or retaining an old height.
        anyhow::ensure!(
            value.is_finite() && value > 0.0,
            "resolved text line height must be finite and positive"
        );
        Ok(Some(value))
    }
}
