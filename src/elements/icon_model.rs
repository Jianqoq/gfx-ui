//! Runtime vector-icon draw commands.

use serde::{Deserialize, Serialize};

pub(super) fn fits_runtime_f32(value: f64) -> bool {
    value.is_finite() && value >= f64::from(f32::MIN) && value <= f64::from(f32::MAX)
}

/// One portable segment in a path owned by an [`IconDrawCommand`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum IconPathCommand {
    MoveTo {
        x: f64,
        y: f64,
    },
    LineTo {
        x: f64,
        y: f64,
    },
    QuadTo {
        cx: f64,
        cy: f64,
        x: f64,
        y: f64,
    },
    CubicTo {
        cx1: f64,
        cy1: f64,
        cx2: f64,
        cy2: f64,
        x: f64,
        y: f64,
    },
    Close,
}

impl IconPathCommand {
    fn coordinates(self) -> [Option<f64>; 6] {
        match self {
            Self::MoveTo { x, y } | Self::LineTo { x, y } => {
                [Some(x), Some(y), None, None, None, None]
            }
            Self::QuadTo { cx, cy, x, y } => [Some(cx), Some(cy), Some(x), Some(y), None, None],
            Self::CubicTo {
                cx1,
                cy1,
                cx2,
                cy2,
                x,
                y,
            } => [Some(cx1), Some(cy1), Some(cx2), Some(cy2), Some(x), Some(y)],
            Self::Close => [None; 6],
        }
    }

    fn coordinates_fit_runtime(self) -> bool {
        self.coordinates()
            .into_iter()
            .flatten()
            .all(fits_runtime_f32)
    }
}

/// Serializable Kurbo-compatible path geometry used by Canvas path operations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IconPath(pub Vec<IconPathCommand>);

impl IconPath {
    pub fn new(commands: Vec<IconPathCommand>) -> Self {
        Self(commands)
    }

    pub fn commands(&self) -> &[IconPathCommand] {
        &self.0
    }

    pub fn is_renderable(&self) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let mut open_subpath = false;
        for command in &self.0 {
            if !command.coordinates_fit_runtime() {
                return false;
            }
            match command {
                IconPathCommand::MoveTo { .. } => open_subpath = true,
                IconPathCommand::LineTo { .. }
                | IconPathCommand::QuadTo { .. }
                | IconPathCommand::CubicTo { .. }
                    if !open_subpath =>
                {
                    return false;
                }
                IconPathCommand::Close if !open_subpath => return false,
                IconPathCommand::Close => {}
                _ => {}
            }
        }
        true
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconFillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconLineCap {
    Butt,
    #[default]
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconLineJoin {
    Bevel,
    Miter,
    #[default]
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IconGradientStop {
    pub offset: f64,
    pub color: [u8; 4],
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconBrushExtend {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconBrushSampling {
    Nearest,
    #[default]
    Bilinear,
}

/// Portable runtime form of a framework [`Brush`](crate::utils::brush::Brush).
///
/// File-backed brushes store a path resolved on first paint. Memory-backed brushes preserve
/// premultiplied pixels; neither form serializes a renderer-specific `ImageKey`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "brush", rename_all = "snake_case", deny_unknown_fields)]
pub enum IconBrush {
    Solid {
        color: [u8; 4],
    },
    Image {
        path: String,
        #[serde(default)]
        extend: IconBrushExtend,
        #[serde(default)]
        sampling: IconBrushSampling,
    },
    /// Premultiplied RGBA pixels preserve in-memory paints without inventing a file path.
    Pixels {
        width: u32,
        height: u32,
        pixels: Vec<u32>,
    },
    Linear {
        stops: Vec<IconGradientStop>,
        p0: [f64; 2],
        p1: [f64; 2],
    },
    Radial {
        stops: Vec<IconGradientStop>,
        center: [f64; 2],
        start_radius: f64,
        end_radius: f64,
    },
    Sweep {
        stops: Vec<IconGradientStop>,
        center: [f64; 2],
        start_angle: f64,
        end_angle: f64,
    },
    FourCorner {
        top_left: [u8; 4],
        top_right: [u8; 4],
        bottom_right: [u8; 4],
        bottom_left: [u8; 4],
    },
}

impl Default for IconBrush {
    fn default() -> Self {
        Self::Solid {
            color: [0, 0, 0, 255],
        }
    }
}

impl IconBrush {
    pub const fn solid(color: [u8; 4]) -> Self {
        Self::Solid { color }
    }

    pub fn solid_hex(value: &str) -> Option<Self> {
        parse_hex_rgba(value).map(Self::solid)
    }

    fn is_renderable(&self) -> bool {
        match self {
            Self::Solid { .. } | Self::FourCorner { .. } => true,
            Self::Pixels {
                width,
                height,
                pixels,
            } => {
                *width > 0
                    && *height > 0
                    && u64::from(*width) * u64::from(*height) == pixels.len() as u64
            }
            Self::Image { path, .. } => !path.trim().is_empty() && !path.contains('\0'),
            Self::Linear { stops, p0, p1 } => {
                valid_gradient_stops(stops)
                    && runtime_numbers([p0[0], p0[1], p1[0], p1[1]])
                    && runtime_point(*p0) != runtime_point(*p1)
            }
            Self::Radial {
                stops,
                center,
                start_radius,
                end_radius,
            } => {
                valid_gradient_stops(stops)
                    && runtime_numbers([center[0], center[1], *start_radius, *end_radius])
                    && *start_radius >= 0.0
                    && *end_radius >= 0.0
                    && (runtime_f32(*start_radius) > 0.0 || runtime_f32(*end_radius) > 0.0)
            }
            Self::Sweep {
                stops,
                center,
                start_angle,
                end_angle,
            } => {
                valid_gradient_stops(stops)
                    && runtime_numbers([center[0], center[1], *start_angle, *end_angle])
                    && runtime_f32(*end_angle) > runtime_f32(*start_angle)
            }
        }
    }
}

fn valid_gradient_stops(stops: &[IconGradientStop]) -> bool {
    stops.len() >= 2
        && stops
            .iter()
            .all(|stop| fits_runtime_f32(stop.offset) && (0.0..=1.0).contains(&stop.offset))
        // Equal offsets are meaningful: Canvas uses them to represent a hard color transition.
        && stops.windows(2).all(|pair| pair[0].offset <= pair[1].offset)
}

pub fn parse_hex_rgba(value: &str) -> Option<[u8; 4]> {
    if !matches!(value.len(), 7 | 9) {
        return None;
    }
    let color = hex_color::HexColor::parse(value).ok()?;
    Some([color.r, color.g, color.b, color.a])
}

/// One resource-independent Canvas operation in a portable vector icon.
///
/// Paths remain values nested inside the Canvas operation that consumes them. This mirrors
/// Tileink's `Canvas::push_path` and `Canvas::push_stroke` APIs instead of pretending path
/// construction segments are themselves Canvas draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "draw", rename_all = "snake_case", deny_unknown_fields)]
pub enum IconDrawCommand {
    FillPath {
        path: IconPath,
        rule: IconFillRule,
        brush: IconBrush,
    },
    StrokePath {
        path: IconPath,
        width: f64,
        line_cap: IconLineCap,
        line_join: IconLineJoin,
        brush: IconBrush,
    },
    FillRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
        brush: IconBrush,
    },
    StrokeRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
        stroke_width: f64,
        brush: IconBrush,
    },
    FillCircle {
        cx: f64,
        cy: f64,
        radius: f64,
        brush: IconBrush,
    },
    StrokeCircle {
        cx: f64,
        cy: f64,
        radius: f64,
        stroke_width: f64,
        brush: IconBrush,
    },
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        width: f64,
        line_cap: IconLineCap,
        brush: IconBrush,
    },
    FillTriangle {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x3: f64,
        y3: f64,
        radius: f64,
        brush: IconBrush,
    },
    FillStar {
        cx: f64,
        cy: f64,
        outer_radius: f64,
        inner_radius: f64,
        corner_radius: f64,
        rotation_radians: f64,
        brush: IconBrush,
    },
    StrokeStar {
        cx: f64,
        cy: f64,
        outer_radius: f64,
        inner_radius: f64,
        corner_radius: f64,
        rotation_radians: f64,
        stroke_width: f64,
        brush: IconBrush,
    },
}

impl IconDrawCommand {
    pub fn brush(&self) -> &IconBrush {
        match self {
            Self::FillPath { brush, .. }
            | Self::StrokePath { brush, .. }
            | Self::FillRect { brush, .. }
            | Self::StrokeRect { brush, .. }
            | Self::FillCircle { brush, .. }
            | Self::StrokeCircle { brush, .. }
            | Self::Line { brush, .. }
            | Self::FillTriangle { brush, .. }
            | Self::FillStar { brush, .. }
            | Self::StrokeStar { brush, .. } => brush,
        }
    }

    pub fn set_brush(&mut self, value: IconBrush) {
        match self {
            Self::FillPath { brush, .. }
            | Self::StrokePath { brush, .. }
            | Self::FillRect { brush, .. }
            | Self::StrokeRect { brush, .. }
            | Self::FillCircle { brush, .. }
            | Self::StrokeCircle { brush, .. }
            | Self::Line { brush, .. }
            | Self::FillTriangle { brush, .. }
            | Self::FillStar { brush, .. }
            | Self::StrokeStar { brush, .. } => *brush = value,
        }
    }

    fn is_renderable(&self) -> bool {
        match self {
            Self::FillPath { path, brush, .. } => path.is_renderable() && brush.is_renderable(),
            Self::StrokePath { path, width, .. } => {
                path.is_renderable()
                    && positive_runtime_number(*width)
                    && self.brush().is_renderable()
            }
            Self::FillRect {
                x,
                y,
                width,
                height,
                radius,
                ..
            } => {
                runtime_numbers([*x, *y, *width, *height, *radius])
                    && positive_runtime_number(*width)
                    && positive_runtime_number(*height)
                    && *radius >= 0.0
                    && self.brush().is_renderable()
            }
            Self::StrokeRect {
                x,
                y,
                width,
                height,
                radius,
                stroke_width,
                ..
            } => {
                runtime_numbers([*x, *y, *width, *height, *radius, *stroke_width])
                    && positive_runtime_number(*width)
                    && positive_runtime_number(*height)
                    && *radius >= 0.0
                    && positive_runtime_number(*stroke_width)
                    && self.brush().is_renderable()
            }
            Self::FillCircle { cx, cy, radius, .. } => {
                runtime_numbers([*cx, *cy, *radius])
                    && positive_runtime_number(*radius)
                    && self.brush().is_renderable()
            }
            Self::StrokeCircle {
                cx,
                cy,
                radius,
                stroke_width,
                ..
            } => {
                runtime_numbers([*cx, *cy, *radius, *stroke_width])
                    && positive_runtime_number(*radius)
                    && positive_runtime_number(*stroke_width)
                    && self.brush().is_renderable()
            }
            Self::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                ..
            } => {
                runtime_numbers([*x1, *y1, *x2, *y2, *width])
                    && positive_runtime_number(*width)
                    && self.brush().is_renderable()
            }
            Self::FillTriangle {
                x1,
                y1,
                x2,
                y2,
                x3,
                y3,
                radius,
                ..
            } => {
                runtime_numbers([*x1, *y1, *x2, *y2, *x3, *y3, *radius])
                    && *radius >= 0.0
                    && runtime_triangle_is_non_degenerate([*x1, *y1], [*x2, *y2], [*x3, *y3])
                    && self.brush().is_renderable()
            }
            Self::FillStar {
                cx,
                cy,
                outer_radius,
                inner_radius,
                corner_radius,
                rotation_radians,
                ..
            } => {
                runtime_star_is_renderable(
                    *cx,
                    *cy,
                    *outer_radius,
                    *inner_radius,
                    *corner_radius,
                    *rotation_radians,
                ) && self.brush().is_renderable()
            }
            Self::StrokeStar {
                cx,
                cy,
                outer_radius,
                inner_radius,
                corner_radius,
                rotation_radians,
                stroke_width,
                ..
            } => {
                runtime_star_is_renderable(
                    *cx,
                    *cy,
                    *outer_radius,
                    *inner_radius,
                    *corner_radius,
                    *rotation_radians,
                ) && positive_runtime_number(*stroke_width)
                    && self.brush().is_renderable()
            }
        }
    }
}

fn runtime_numbers<const N: usize>(values: [f64; N]) -> bool {
    values.into_iter().all(fits_runtime_f32)
}

fn runtime_f32(value: f64) -> f32 {
    value as f32
}

fn runtime_point(point: [f64; 2]) -> [f32; 2] {
    point.map(runtime_f32)
}

fn positive_runtime_number(value: f64) -> bool {
    fits_runtime_f32(value) && runtime_f32(value) > 0.0
}

fn runtime_triangle_is_non_degenerate(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    // The source constructor and the GPU must both see positive area. Quantization can either
    // collapse a valid triangle or turn a source-collinear triple into an invalid tiny sliver.
    // Widen products so neither decision depends on a float exponent limit or a unit epsilon.
    let area = |[ax, ay]: [f64; 2], [bx, by]: [f64; 2], [cx, cy]: [f64; 2]| {
        (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
    };
    area(a, b, c) != 0.0
        && area(
            runtime_point(a).map(f64::from),
            runtime_point(b).map(f64::from),
            runtime_point(c).map(f64::from),
        ) != 0.0
}

fn runtime_star_is_renderable(
    cx: f64,
    cy: f64,
    outer_radius: f64,
    inner_radius: f64,
    corner_radius: f64,
    rotation_radians: f64,
) -> bool {
    runtime_numbers([
        cx,
        cy,
        outer_radius,
        inner_radius,
        corner_radius,
        rotation_radians,
    ]) && positive_runtime_number(outer_radius)
        && positive_runtime_number(inner_radius)
        && runtime_f32(inner_radius) < runtime_f32(outer_radius)
        && corner_radius >= 0.0
}

/// Serializable Canvas command list for an Icon.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IconDrawList(pub Vec<IconDrawCommand>);

impl IconDrawList {
    pub fn new(commands: Vec<IconDrawCommand>) -> Self {
        Self(commands)
    }

    pub fn commands(&self) -> &[IconDrawCommand] {
        &self.0
    }

    /// Rejects commands whose geometry cannot be represented by the renderer.
    pub fn is_renderable(&self) -> bool {
        self.0.iter().all(IconDrawCommand::is_renderable)
    }
}
