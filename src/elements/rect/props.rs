use crate::elements::base::ElementBase;
use crate::utils::brush::Brush;
use crate::utils::color::Color;
use crate::var::{State, Variable, VariableCell};

use super::{LiquidGlass, shadow::stack::Shadows};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderRadius {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_left: f32,
    pub bottom_right: f32,
}

impl BorderRadius {
    pub fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_left: radius,
            bottom_right: radius,
        }
    }
    pub fn top_left(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: 0.0,
            bottom_left: 0.0,
            bottom_right: 0.0,
        }
    }
    pub fn bottom_left(radius: f32) -> Self {
        Self {
            top_left: 0.0,
            top_right: 0.0,
            bottom_left: radius,
            bottom_right: 0.0,
        }
    }
    pub fn top_right(radius: f32) -> Self {
        Self {
            top_left: 0.0,
            top_right: radius,
            bottom_left: 0.0,
            bottom_right: 0.0,
        }
    }
    pub fn bottom_right(radius: f32) -> Self {
        Self {
            top_left: 0.0,
            top_right: 0.0,
            bottom_left: 0.0,
            bottom_right: radius,
        }
    }
    pub fn top(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_left: 0.0,
            bottom_right: 0.0,
        }
    }
    pub fn bottom(radius: f32) -> Self {
        Self {
            top_left: 0.0,
            top_right: 0.0,
            bottom_left: radius,
            bottom_right: radius,
        }
    }
    pub fn left(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: 0.0,
            bottom_left: radius,
            bottom_right: 0.0,
        }
    }
    pub fn right(radius: f32) -> Self {
        Self {
            top_left: 0.0,
            top_right: radius,
            bottom_left: 0.0,
            bottom_right: radius,
        }
    }
}

impl Default for BorderRadius {
    fn default() -> Self {
        Self {
            top_left: 0.0,
            top_right: 0.0,
            bottom_left: 0.0,
            bottom_right: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderWidths {
    pub left: f32,
    pub top: f32,
    pub bottom: f32,
    pub right: f32,
}

impl BorderWidths {
    pub fn all(width: f32) -> Self {
        Self {
            left: width,
            top: width,
            bottom: width,
            right: width,
        }
    }
    pub fn top(width: f32) -> Self {
        Self {
            left: 0.0,
            top: width,
            bottom: 0.0,
            right: 0.0,
        }
    }
    pub fn bottom(width: f32) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            bottom: width,
            right: 0.0,
        }
    }
    pub fn left(width: f32) -> Self {
        Self {
            left: width,
            top: 0.0,
            bottom: 0.0,
            right: 0.0,
        }
    }
    pub fn right(width: f32) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            bottom: 0.0,
            right: width,
        }
    }
    pub fn top_left(width: f32) -> Self {
        Self {
            left: width,
            top: width,
            bottom: 0.0,
            right: 0.0,
        }
    }
    pub fn top_right(width: f32) -> Self {
        Self {
            left: 0.0,
            top: width,
            bottom: 0.0,
            right: width,
        }
    }
    pub fn bottom_left(width: f32) -> Self {
        Self {
            left: width,
            top: 0.0,
            bottom: width,
            right: 0.0,
        }
    }
    pub fn bottom_right(width: f32) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            bottom: width,
            right: width,
        }
    }
    pub fn bottom_left_top_right(width: f32) -> Self {
        Self {
            left: width,
            top: 0.0,
            bottom: width,
            right: width,
        }
    }
    pub fn bottom_right_top_left(width: f32) -> Self {
        Self {
            left: 0.0,
            top: width,
            bottom: 0.0,
            right: width,
        }
    }
}

impl Default for BorderWidths {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            bottom: 0.0,
            right: 0.0,
        }
    }
}

#[derive(Clone)]
pub struct RectProps {
    pub(crate) color: Variable<Brush>,
    pub(crate) color_space: crate::motion::StyleColorSpace,
    pub(crate) background_clip: VariableCell<super::BackgroundClip>,
    pub(crate) opacity: VariableCell<f32>,
    pub(crate) border_radius: VariableCell<BorderRadius>,
    pub(crate) border_radius_mode: super::BorderRadiusMode,
    pub(crate) pixel_snap_grid: super::RectPixelSnapGrid,
    pub(crate) border_widths: BorderWidths,
    pub(crate) border_widths_source: Option<VariableCell<BorderWidths>>,
    pub(crate) border_color: Variable<Brush>,
    pub(crate) border_color_space: crate::motion::StyleColorSpace,
    pub(crate) border_style: VariableCell<super::BorderStyle>,
    pub(crate) shadows: Option<Box<Shadows>>,
    pub(crate) ring: Option<super::ring::Ring>,
    pub(crate) outlines: Option<crate::var::Variable<Vec<super::RectOutlineLayer>>>,
    pub(crate) liquid_glass: VariableCell<LiquidGlass>,
    pub(crate) liquid_glass_enabled: bool,
    pub(crate) backdrop_blur: Option<VariableCell<f32>>,
    pub(crate) backdrop_saturation: Option<VariableCell<f32>>,
    pub(crate) motion: Option<Box<crate::motion::Visual>>,
    pub(crate) transition_paint: Option<Box<super::transition::TransitionPaint>>,
    pub(crate) devtools_style: Option<Box<super::DevtoolsRectStyleOverrides>>,
    pub(crate) base: ElementBase,
}

impl RectProps {
    pub fn bind_brush_state(&mut self, brush: &State<Brush>) -> &mut Self {
        self.color = brush.into();
        self.color_space = crate::motion::StyleColorSpace::Srgb;
        self
    }

    pub fn set_global_pos(&mut self, x: f32, y: f32) {
        self.base.global_x = x;
        self.base.global_y = y;
    }
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.base.set_size(width, height);
    }
    pub fn get_size(&self) -> (f32, f32) {
        self.base.get_size()
    }
}

impl Default for RectProps {
    fn default() -> Self {
        Self {
            color: Brush::Solid(Color::rgba(0, 0, 0, 0.0)).into(),
            color_space: crate::motion::StyleColorSpace::Srgb,
            background_clip: super::BackgroundClip::default().into(),
            border_radius: BorderRadius::default().into(),
            border_radius_mode: super::BorderRadiusMode::Fixed,
            pixel_snap_grid: super::RectPixelSnapGrid::default(),
            border_widths: BorderWidths::default(),
            border_style: super::BorderStyle::default().into(),
            border_widths_source: None,
            border_color: Brush::Solid(Color::rgba(0, 0, 0, 0.0)).into(),
            border_color_space: crate::motion::StyleColorSpace::Srgb,
            shadows: None,
            ring: None,
            outlines: None,
            liquid_glass: LiquidGlass::default().into(),
            liquid_glass_enabled: false,
            backdrop_blur: None,
            backdrop_saturation: None,
            motion: None,
            transition_paint: None,
            devtools_style: None,
            opacity: 1.0.into(),
            base: ElementBase::default(),
        }
    }
}
