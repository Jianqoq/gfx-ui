use super::{Brush, Color, GradientStops, ImageBrush, ImageFit, Sampling, finite};
use crate::{
    lib::tileink::PatternSampling,
    rendering::backend::{
        Brush as TileinkBrush, ColorStop, PaintColor, PaintGradient,
        kurbo::{Point, Rect as KurboRect},
    },
};
use peniko::color::DynamicColor;

fn paint_color(color: Color) -> PaintColor {
    PaintColor::from_rgba8(color.r, color.g, color.b, color.a)
}

pub(super) fn image_paint_bounds(
    image: &ImageBrush,
    bounds: KurboRect,
) -> anyhow::Result<KurboRect> {
    if image.fit() == ImageFit::Fill || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Ok(bounds);
    }
    let (width, height) = image.dimensions()?;
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (bounds.width() / width).max(bounds.height() / height);
    let center = bounds.center();
    let half_width = width * scale * 0.5;
    let half_height = height * scale * 0.5;
    Ok(KurboRect::new(
        center.x - half_width,
        center.y - half_height,
        center.x + half_width,
        center.y + half_height,
    ))
}

fn to_peniko_stops(stops: &GradientStops) -> Vec<ColorStop> {
    stops
        .stops
        .iter()
        .map(|stop| ColorStop {
            offset: stop.position,
            color: DynamicColor::from_alpha_color(paint_color(stop.color)),
        })
        .collect()
}

pub(super) fn uv_to_point(uv: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> Point {
    Point::new(
        f64::from(x) + f64::from(uv[0]) * f64::from(w),
        f64::from(y) + f64::from(uv[1]) * f64::from(h),
    )
}

pub fn transparent_tileink_brush() -> TileinkBrush {
    TileinkBrush::Solid(paint_color(Color::TRANSPARENT))
}

/// Resolve one authored paint. Invalid geometry and image bounds are real recording errors;
/// callers skip genuinely empty shapes before conversion instead of substituting transparent paint.
pub fn to_tileink_brush(
    brush: &Brush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> anyhow::Result<TileinkBrush> {
    anyhow::ensure!(
        finite([x, y, w, h]) && w >= 0.0 && h >= 0.0,
        "brush bounds must be finite and nonnegative in size"
    );
    anyhow::ensure!(brush.is_well_formed(), "malformed Brush geometry");
    let bounds = KurboRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x) + f64::from(w),
        f64::from(y) + f64::from(h),
    );
    Ok(match brush {
        Brush::Solid(color) => TileinkBrush::Solid(paint_color(*color)),
        Brush::Image(image) => TileinkBrush::from_image_key_with_options(
            image.key(),
            image_paint_bounds(image, bounds)?,
            image.extend(),
            match image.sampling() {
                Sampling::Nearest => PatternSampling::Nearest,
                Sampling::Bilinear => PatternSampling::Bilinear,
            },
            255,
        )
        .ok_or_else(|| {
            anyhow::anyhow!("image Brush requires a positive finite rectangle: {bounds:?}")
        })?,
        Brush::Linear { stops, p0, p1 } => {
            let gradient = PaintGradient::new_linear(
                uv_to_point(*p0, x, y, w, h),
                uv_to_point(*p1, x, y, w, h),
            )
            .with_stops(to_peniko_stops(stops).as_slice());
            TileinkBrush::from_gradient(&gradient)
        }
        Brush::Radial {
            stops,
            center,
            start_radius,
            end_radius,
        } => {
            let max_side = w.max(h);
            let center = uv_to_point(*center, x, y, w, h);
            let start_radius = *start_radius * max_side;
            let end_radius = *end_radius * max_side;
            anyhow::ensure!(
                finite([start_radius, end_radius]) && (start_radius > 0.0 || end_radius > 0.0),
                "resolved radial Brush radii must be finite with a positive extent"
            );
            let gradient = if start_radius == end_radius {
                PaintGradient::new_radial(center, end_radius)
            } else {
                PaintGradient::new_two_point_radial(center, start_radius, center, end_radius)
            }
            .with_stops(to_peniko_stops(stops).as_slice());
            TileinkBrush::from_gradient(&gradient)
        }
        Brush::Sweep {
            stops,
            center,
            start_angle,
            end_angle,
        } => {
            let gradient = PaintGradient::new_sweep(
                uv_to_point(*center, x, y, w, h),
                *start_angle,
                *end_angle,
            )
            .with_stops(to_peniko_stops(stops).as_slice());
            TileinkBrush::from_gradient(&gradient)
        }
        Brush::FourCorner {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
        } => TileinkBrush::four_corner(
            bounds,
            [
                paint_color(*top_left),
                paint_color(*top_right),
                paint_color(*bottom_right),
                paint_color(*bottom_left),
            ],
        ),
    })
}
