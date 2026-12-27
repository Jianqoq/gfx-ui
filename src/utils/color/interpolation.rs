use super::Color;

/// Nonfinite interpolation progress is invalid input, rather than a request for an endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("color interpolation progress must be finite")]
pub struct ColorInterpolationError;

/// Internal checked weight shared by Colour and Brush sampling. Callers validate only once.
#[derive(Clone, Copy)]
pub(crate) struct BlendFactor(f64);

impl BlendFactor {
    pub(crate) fn new(progress: f32) -> Result<Self, ColorInterpolationError> {
        if !progress.is_finite() {
            return Err(ColorInterpolationError);
        }
        Ok(Self(f64::from(progress.clamp(0.0, 1.0))))
    }
    pub(crate) fn get(self) -> f32 {
        self.0 as f32
    }
}

impl Color {
    /// Interpolate premultiplied RGB and alpha, returning straight-alpha byte RGBA.
    ///
    /// Finite progress clips to the interval and exact endpoints preserve their hidden RGB.
    /// Tiny positive alpha uses f64 arithmetic instead of an epsilon colour replacement.
    ///
    /// # Errors
    /// Nonfinite progress returns ColorInterpolationError before any sample is produced.
    pub fn interpolate(self, end: Self, progress: f32) -> Result<Self, ColorInterpolationError> {
        Ok(self.interpolate_with(end, BlendFactor::new(progress)?))
    }

    pub(crate) fn interpolate_with(self, end: Self, progress: BlendFactor) -> Self {
        let progress = progress.0;
        if progress == 0.0 {
            return self;
        }
        if progress == 1.0 {
            return end;
        }
        let start_weight = f64::from(self.a) * (1.0 - progress);
        let end_weight = f64::from(end.a) * progress;
        let alpha = start_weight + end_weight;
        if alpha == 0.0 {
            return Self::TRANSPARENT;
        }
        let channel = |start: u8, end: u8| {
            ((f64::from(start) * start_weight + f64::from(end) * end_weight) / alpha).round() as u8
        };
        Self {
            r: channel(self.r, end.r),
            g: channel(self.g, end.g),
            b: channel(self.b, end.b),
            a: alpha.round() as u8,
        }
    }
}
