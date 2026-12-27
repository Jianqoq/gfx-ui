//! Shared gradient-stop data for `Brush`; painting is owned by Tileink.

use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub position: f32, // 0.0 ~ 1.0
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradientStops {
    pub stops: Vec<ColorStop>,
}
