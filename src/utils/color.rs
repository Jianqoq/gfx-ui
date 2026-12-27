mod interpolation;
pub(crate) use interpolation::BlendFactor;
pub use interpolation::ColorInterpolationError;

use bytemuck::{Pod, Zeroable};

/// A normalized alpha must be finite and inside the inclusive `0..=1` interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidAlpha;

impl std::fmt::Display for InvalidAlpha {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("color alpha must be finite and in 0..=1")
    }
}

impl std::error::Error for InvalidAlpha {}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for Color {
    fn default() -> Self {
        Self {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        }
    }
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0.0);
    pub const WHITE: Self = Self::rgba(255, 255, 255, 1.0);
    pub const BLACK: Self = Self::rgba(0, 0, 0, 1.0);
    pub const RED: Self = Self::rgba(255, 0, 0, 1.0);
    pub const GREEN: Self = Self::rgba(0, 255, 0, 1.0);
    pub const BLUE: Self = Self::rgba(0, 0, 255, 1.0);
    pub const GRAY: Self = Self::rgba(128, 128, 128, 1.0);
    pub const YELLOW: Self = Self::rgba(255, 255, 0, 1.0);

    /// Construct an authored palette color with normalized alpha, including in const contexts.
    ///
    /// # Panics
    /// Invalid alpha is a configuration error. Use [`Self::try_rgba`] for fallible input data;
    /// float-to-byte saturation must never silently turn invalid input into another color.
    #[track_caller]
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        match Self::try_rgba(r, g, b, a) {
            Ok(color) => color,
            Err(_) => panic!("color alpha must be finite and in 0..=1"),
        }
    }

    /// Validate normalized alpha before converting it to the stored byte representation.
    pub const fn try_rgba(r: u8, g: u8, b: u8, a: f32) -> Result<Self, InvalidAlpha> {
        if !(a >= 0.0 && a <= 1.0) {
            return Err(InvalidAlpha);
        }
        Ok(Self {
            r,
            g,
            b,
            a: (a * 255.0) as u8,
        })
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn hex(hex: &str) -> anyhow::Result<Self> {
        let color = hex_color::HexColor::parse(hex)
            .map_err(|_| anyhow::anyhow!("invalid hex color `{hex}`"))?;
        let [r, g, b, a] = [color.r, color.g, color.b, color.a];
        Ok(Self { r, g, b, a })
    }

    pub fn to_gpu_color(&self) -> GPUColor {
        GPUColor {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a as f32 / 255.0,
        }
    }

    pub fn to_linear(&self) -> [f32; 4] {
        [
            srgb_to_linear(self.r as f32 / 255.0),
            srgb_to_linear(self.g as f32 / 255.0),
            srgb_to_linear(self.b as f32 / 255.0),
            self.a as f32 / 255.0,
        ]
    }

    pub fn to_array(&self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

impl From<Color> for [f32; 4] {
    fn from(color: Color) -> Self {
        color.to_array()
    }
}

fn srgb_to_linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Default)]
pub struct GPUColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl From<GPUColor> for [f32; 4] {
    fn from(val: GPUColor) -> Self {
        [val.r, val.g, val.b, val.a]
    }
}

impl From<[f32; 4]> for GPUColor {
    fn from(color: [f32; 4]) -> Self {
        Self {
            r: color[0],
            g: color[1],
            b: color[2],
            a: color[3],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_alpha_rejects_nonfinite_and_out_of_range_values() {
        for alpha in [f32::NAN, f32::NEG_INFINITY, f32::INFINITY, -0.01, 1.01] {
            assert_eq!(Color::try_rgba(12, 34, 56, alpha), Err(InvalidAlpha));
            assert!(std::panic::catch_unwind(|| Color::rgba(12, 34, 56, alpha)).is_err());
        }
        const MIDPOINT: Color = Color::rgba(12, 34, 56, 0.5);
        assert_eq!(
            MIDPOINT,
            Color {
                r: 12,
                g: 34,
                b: 56,
                a: 127
            }
        );
        assert_eq!(Color::try_rgba(12, 34, 56, 0.0).unwrap().a, 0);
        assert_eq!(Color::try_rgba(12, 34, 56, 1.0).unwrap().a, 255);
    }

    #[test]
    fn opaque_interpolation_retains_standard_color_lerp_results() {
        assert_eq!(
            Color::rgb(100, 0, 0)
                .interpolate(Color::WHITE, 0.5)
                .unwrap(),
            Color::rgb(178, 128, 128)
        );
    }

    #[test]
    fn transparent_interpolation_preserves_the_visible_endpoint_hue() {
        let end = Color::rgba(220, 237, 255, 0.72);
        let midpoint = Color::TRANSPARENT.interpolate(end, 0.5).unwrap();

        assert_eq!((midpoint.r, midpoint.g, midpoint.b), (end.r, end.g, end.b));
        assert_eq!(midpoint.a, 92);
    }

    #[test]
    fn interpolation_preserves_exact_endpoints_and_rejects_nonfinite_progress() {
        let hidden = Color::rgba(12, 34, 56, 0.0);
        let visible = Color::rgba(210, 220, 230, 0.8);

        assert_eq!(hidden.interpolate(visible, -1.0).unwrap(), hidden);
        assert_eq!(hidden.interpolate(visible, 2.0).unwrap(), visible);
        for progress in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(hidden.interpolate(visible, progress).is_err());
        }
    }

    #[test]
    fn tiny_positive_alpha_preserves_hue_without_an_epsilon_replacement() {
        let visible = Color::rgba(220, 180, 140, 1.0);
        let colour = Color::TRANSPARENT
            .interpolate(visible, f32::from_bits(1))
            .unwrap();
        assert_eq!((colour.r, colour.g, colour.b), (220, 180, 140));
        assert_eq!(colour.a, 0);
    }
}
