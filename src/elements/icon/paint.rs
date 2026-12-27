use super::super::icon_model::{
    IconBrushExtend, IconBrushSampling, IconDrawCommand, IconFillRule, IconGradientStop,
    IconLineCap, IconLineJoin, IconPath, IconPathCommand, fits_runtime_f32,
};
use super::*;
use crate::rendering::backend::{
    FillRule, RENDER_TOLERANCE, Radius, SdfLine, SdfLineCap, SdfStar, SdfStarStroke, SdfTriangle,
    kurbo::{Affine, BezPath, Cap, Circle, Join, Point, Shape, Stroke},
};
use crate::utils::brush::to_tileink_brush;
pub(super) fn runtime_brush(value: &IconBrush) -> Brush {
    let color = |[red, green, blue, alpha]: [u8; 4]| {
        Color::rgba(red, green, blue, f32::from(alpha) / 255.0)
    };
    let stops = |values: &[IconGradientStop]| crate::utils::gradient::GradientStops {
        stops: values
            .iter()
            .map(|stop| crate::utils::gradient::ColorStop {
                position: stop.offset as f32,
                color: color(stop.color),
            })
            .collect(),
    };
    match value {
        IconBrush::Solid { color: value } => Brush::Solid(color(*value)),
        IconBrush::Pixels {
            width,
            height,
            pixels,
        } => Brush::Image(
            crate::utils::brush::ImageBrush::from_premultiplied_rgba8(
                *width,
                *height,
                pixels.clone(),
            )
            .expect("validated icon pixels"),
        ),
        IconBrush::Image {
            path,
            extend,
            sampling,
        } => Brush::image_path_with_options(
            path,
            match extend {
                IconBrushExtend::Pad => crate::rendering::backend::Extend::Pad,
                IconBrushExtend::Repeat => crate::rendering::backend::Extend::Repeat,
                IconBrushExtend::Reflect => crate::rendering::backend::Extend::Reflect,
            },
            match sampling {
                IconBrushSampling::Nearest => crate::utils::brush::Sampling::Nearest,
                IconBrushSampling::Bilinear => crate::utils::brush::Sampling::Bilinear,
            },
        ),
        IconBrush::Linear {
            stops: values,
            p0,
            p1,
        } => Brush::Linear {
            stops: stops(values),
            p0: [p0[0] as f32, p0[1] as f32],
            p1: [p1[0] as f32, p1[1] as f32],
        },
        IconBrush::Radial {
            stops: values,
            center,
            start_radius,
            end_radius,
        } => Brush::Radial {
            stops: stops(values),
            center: [center[0] as f32, center[1] as f32],
            start_radius: *start_radius as f32,
            end_radius: *end_radius as f32,
        },
        IconBrush::Sweep {
            stops: values,
            center,
            start_angle,
            end_angle,
        } => Brush::Sweep {
            stops: stops(values),
            center: [center[0] as f32, center[1] as f32],
            start_angle: *start_angle as f32,
            end_angle: *end_angle as f32,
        },
        IconBrush::FourCorner {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } => Brush::FourCorner {
            top_left: color(*top_left),
            top_right: color(*top_right),
            bottom_right: color(*bottom_right),
            bottom_left: color(*bottom_left),
        },
    }
}

pub fn brush_to_icon_brush(value: &Brush) -> IconBrush {
    let color = |value: Color| [value.r, value.g, value.b, value.a];
    let stops = |values: &crate::utils::gradient::GradientStops| {
        values
            .stops
            .iter()
            .map(|stop| IconGradientStop {
                offset: f64::from(stop.position),
                color: color(stop.color),
            })
            .collect()
    };
    match value {
        Brush::Solid(value) => IconBrush::solid(color(*value)),
        Brush::Image(value) if value.path().is_none() => {
            let image = value.memory_pixels().expect("in-memory image");
            IconBrush::Pixels {
                width: image.width,
                height: image.height,
                pixels: image.pixels.clone(),
            }
        }
        Brush::Image(value) => IconBrush::Image {
            path: value
                .path()
                .expect("file image")
                .to_string_lossy()
                .into_owned(),
            extend: match value.extend() {
                crate::rendering::backend::Extend::Pad => IconBrushExtend::Pad,
                crate::rendering::backend::Extend::Repeat => IconBrushExtend::Repeat,
                crate::rendering::backend::Extend::Reflect => IconBrushExtend::Reflect,
            },
            sampling: match value.sampling() {
                crate::utils::brush::Sampling::Nearest => IconBrushSampling::Nearest,
                crate::utils::brush::Sampling::Bilinear => IconBrushSampling::Bilinear,
            },
        },
        Brush::Linear {
            stops: values,
            p0,
            p1,
        } => IconBrush::Linear {
            stops: stops(values),
            p0: p0.map(f64::from),
            p1: p1.map(f64::from),
        },
        Brush::Radial {
            stops: values,
            center,
            start_radius,
            end_radius,
        } => IconBrush::Radial {
            stops: stops(values),
            center: center.map(f64::from),
            start_radius: f64::from(*start_radius),
            end_radius: f64::from(*end_radius),
        },
        Brush::Sweep {
            stops: values,
            center,
            start_angle,
            end_angle,
        } => IconBrush::Sweep {
            stops: stops(values),
            center: center.map(f64::from),
            start_angle: f64::from(*start_angle),
            end_angle: f64::from(*end_angle),
        },
        Brush::FourCorner {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } => IconBrush::FourCorner {
            top_left: color(*top_left),
            top_right: color(*top_right),
            bottom_right: color(*bottom_right),
            bottom_left: color(*bottom_left),
        },
    }
}

#[cfg(test)]
pub(super) fn draw_icon_draw_list(
    scene: &mut Canvas,
    view_box: Rect,
    width: f32,
    height: f32,
    draws: &IconDrawList,
) -> Result<(), AppError> {
    let brushes = draws
        .commands()
        .iter()
        .map(|command| runtime_brush(command.brush()))
        .collect::<Vec<_>>();
    draw_icon_draw_list_with_brushes(scene, view_box, (width, height), draws, &brushes, None)
}

pub(super) fn draw_icon_draw_list_with_brushes(
    scene: &mut Canvas,
    view_box: Rect,
    size: (f32, f32),
    draws: &IconDrawList,
    brushes: &[Brush],
    pixel_grid: Option<tileink::PixelGrid>,
) -> Result<(), AppError> {
    let (width, height) = size;
    crate::elements::geometry::validate_size(size)?;
    if draws.commands().is_empty() || width == 0.0 || height == 0.0 {
        return Ok(());
    }
    // Portable schema errors belong to the frame error path, not an invisible empty icon.
    if !draws.is_renderable() {
        return Err(
            anyhow::anyhow!("Icon draw list contains invalid runtime geometry or brushes").into(),
        );
    }
    let view_width = view_box.width();
    let view_height = view_box.height();
    if ![
        view_box.x0,
        view_box.y0,
        view_box.x1,
        view_box.y1,
        view_width,
        view_height,
    ]
    .into_iter()
    .all(fits_runtime_f32)
        || view_width <= 0.0
        || view_height <= 0.0
        || view_width > f64::from(u32::MAX)
        || view_height > f64::from(u32::MAX)
    {
        return Err(anyhow::anyhow!("Icon view box must have finite representable coordinates and positive bounded extent: {view_box:?}").into());
    }
    let (paint_width, paint_height) = view_box_paint_extent(view_box);
    let mut local = Canvas::new(
        paint_width.ceil() as u32,
        paint_height.ceil() as u32,
        scene.scale_factor(),
    );
    let origin = (view_box.x0, view_box.y0);
    let path_transform = Affine::translate((-origin.0, -origin.1));
    let scale = Affine::scale_non_uniform(
        f64::from(width) / view_width,
        f64::from(height) / view_height,
    );
    let final_transform = scale * path_transform;
    let fit_fill = |path: BezPath| match pixel_grid {
        Some(grid) => grid.fill_path(&path, final_transform),
        None => path,
    };
    let fit_stroke = |path: BezPath, stroke: Stroke| match pixel_grid {
        Some(grid) => grid.stroke_path(&path, &stroke, final_transform),
        None => (path, stroke),
    };
    let fit_width =
        |width: f64| pixel_grid.map_or(width, |grid| grid.stroke_width(width, final_transform));
    for (command, brush) in draws.commands().iter().zip(brushes) {
        let brush = to_tileink_brush(brush, 0.0, 0.0, paint_width, paint_height)?;
        match command {
            IconDrawCommand::FillPath { path, rule, .. } => {
                local.push_path(
                    fit_fill(icon_path(path)),
                    brush,
                    path_transform,
                    fill_rule(*rule),
                    RENDER_TOLERANCE,
                );
            }
            IconDrawCommand::StrokePath {
                path,
                width,
                line_cap,
                line_join,
                ..
            } => {
                let (path, stroke) = fit_stroke(
                    icon_path(path),
                    Stroke::new(*width)
                        .with_start_cap(line_cap_ku(*line_cap))
                        .with_end_cap(line_cap_ku(*line_cap))
                        .with_join(line_join_ku(*line_join)),
                );
                local.push_stroke(
                    path,
                    stroke,
                    brush,
                    path_transform,
                    FillRule::NonZero,
                    RENDER_TOLERANCE,
                );
            }
            IconDrawCommand::FillRect {
                x,
                y,
                width,
                height,
                radius,
                ..
            } => {
                let rect = Rect::new(*x, *y, *x + *width, *y + *height);
                let rect = fit_fill(rect.to_path(0.1)).bounding_box();
                local.push_rect(
                    rect - peniko::kurbo::Vec2::new(origin.0, origin.1),
                    Radius::all(*radius as f32),
                    brush,
                );
            }
            IconDrawCommand::StrokeRect {
                x,
                y,
                width,
                height,
                radius,
                stroke_width,
                ..
            } => {
                let rect = Rect::new(*x, *y, *x + *width, *y + *height);
                let (path, stroke) = fit_stroke(rect.to_path(0.1), Stroke::new(*stroke_width));
                local.push_rect_stroke(
                    path.bounding_box() - peniko::kurbo::Vec2::new(origin.0, origin.1),
                    Radius::all(*radius as f32),
                    stroke,
                    brush,
                );
            }
            IconDrawCommand::FillCircle { cx, cy, radius, .. } => {
                local.push_circle(
                    Circle::new((*cx - origin.0, *cy - origin.1), *radius),
                    brush,
                );
            }
            IconDrawCommand::StrokeCircle {
                cx,
                cy,
                radius,
                stroke_width,
                ..
            } => {
                local.push_circle_stroke(
                    Circle::new((*cx - origin.0, *cy - origin.1), *radius),
                    Stroke::new(fit_width(*stroke_width)),
                    brush,
                );
            }
            IconDrawCommand::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                line_cap,
                ..
            } => {
                let points = [Point::new(*x1, *y1), Point::new(*x2, *y2)];
                let stroke = Stroke::new(*width);
                let ([start, end], stroke) = match pixel_grid {
                    Some(grid) => grid.stroke_line(points, &stroke, final_transform),
                    None => (points, stroke),
                };
                local.push_line(
                    SdfLine::new(
                        Point::new(start.x - origin.0, start.y - origin.1),
                        Point::new(end.x - origin.0, end.y - origin.1),
                        stroke.width as f32,
                        line_cap_sdf(*line_cap),
                    ),
                    brush,
                );
            }
            IconDrawCommand::FillTriangle {
                x1,
                y1,
                x2,
                y2,
                x3,
                y3,
                radius,
                ..
            } => {
                let points = [
                    Point::new(*x1, *y1),
                    Point::new(*x2, *y2),
                    Point::new(*x3, *y3),
                ];
                let [a, b, c] =
                    pixel_grid.map_or(points, |grid| grid.fill_polygon(points, final_transform));
                let offset = peniko::kurbo::Vec2::new(origin.0, origin.1);
                local.push_triangle(
                    SdfTriangle::new(a - offset, b - offset, c - offset, *radius as f32),
                    brush,
                );
            }
            IconDrawCommand::FillStar {
                cx,
                cy,
                outer_radius,
                inner_radius,
                corner_radius,
                rotation_radians,
                ..
            } => {
                local.push_star(
                    SdfStar::new(
                        Point::new(*cx - origin.0, *cy - origin.1),
                        *outer_radius as f32,
                        *inner_radius as f32,
                        *corner_radius as f32,
                        *rotation_radians as f32,
                    ),
                    brush,
                );
            }
            IconDrawCommand::StrokeStar {
                cx,
                cy,
                outer_radius,
                inner_radius,
                corner_radius,
                rotation_radians,
                stroke_width,
                ..
            } => {
                local.push_star_stroke(
                    SdfStarStroke::new(
                        SdfStar::new(
                            Point::new(*cx - origin.0, *cy - origin.1),
                            *outer_radius as f32,
                            *inner_radius as f32,
                            *corner_radius as f32,
                            *rotation_radians as f32,
                        ),
                        fit_width(*stroke_width) as f32,
                    ),
                    brush,
                );
            }
        }
    }
    scene.append_transformed(&local, scale);
    Ok(())
}

pub(super) fn view_box_paint_extent(view_box: Rect) -> (f32, f32) {
    (view_box.width() as f32, view_box.height() as f32)
}

fn icon_path(path: &IconPath) -> BezPath {
    let mut output = BezPath::new();
    for command in path.commands() {
        match *command {
            IconPathCommand::MoveTo { x, y } => output.move_to((x, y)),
            IconPathCommand::LineTo { x, y } => output.line_to((x, y)),
            IconPathCommand::QuadTo { cx, cy, x, y } => output.quad_to((cx, cy), (x, y)),
            IconPathCommand::CubicTo {
                cx1,
                cy1,
                cx2,
                cy2,
                x,
                y,
            } => output.curve_to((cx1, cy1), (cx2, cy2), (x, y)),
            IconPathCommand::Close => output.close_path(),
        }
    }
    output
}

const fn fill_rule(rule: IconFillRule) -> FillRule {
    match rule {
        IconFillRule::NonZero => FillRule::NonZero,
        IconFillRule::EvenOdd => FillRule::EvenOdd,
    }
}

const fn line_cap_ku(cap: IconLineCap) -> Cap {
    match cap {
        IconLineCap::Butt => Cap::Butt,
        IconLineCap::Round => Cap::Round,
        IconLineCap::Square => Cap::Square,
    }
}

const fn line_cap_sdf(cap: IconLineCap) -> SdfLineCap {
    match cap {
        IconLineCap::Butt => SdfLineCap::Butt,
        IconLineCap::Round => SdfLineCap::Round,
        IconLineCap::Square => SdfLineCap::Square,
    }
}

const fn line_join_ku(join: IconLineJoin) -> Join {
    match join {
        IconLineJoin::Bevel => Join::Bevel,
        IconLineJoin::Miter => Join::Miter,
        IconLineJoin::Round => Join::Round,
    }
}
