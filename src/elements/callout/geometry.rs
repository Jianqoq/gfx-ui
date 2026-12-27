//! The same validated silhouette drives painting, clipping and hit testing.
use super::{CalloutSide, CalloutTail};
use crate::{
    elements::geometry::rounded_triangle_contains,
    rendering::backend::{
        SdfCallout, SdfCalloutSide, SdfCalloutStroke, SdfCalloutTail, SdfTriangle,
        kurbo::{Point, Rect as KurboRect},
    },
};

const TAIL_CORNER_GAP: f32 = 2.0;

pub(super) fn callout_sdf(
    width: f32,
    height: f32,
    body_radius: f32,
    inset: f32,
    authored_tail: CalloutTail,
) -> anyhow::Result<Option<SdfCallout>> {
    crate::elements::geometry::validate_size((width, height))?;
    crate::elements::geometry::non_negative(body_radius, "Callout.body_radius")?;
    let inset = crate::elements::geometry::non_negative(inset, "Callout.inset")?;
    authored_tail.validate()?;
    if width == 0.0 || height == 0.0 {
        return Ok(None);
    }
    let inset = inset.min(width.min(height) * 0.5);
    let full = KurboRect::new(
        f64::from(inset),
        f64::from(inset),
        f64::from((width - inset).max(inset)),
        f64::from((height - inset).max(inset)),
    );
    if !authored_tail.visible {
        return Ok(body_only_callout(full, body_radius));
    }

    let available_length = if authored_tail.side.is_vertical() {
        full.height() as f32
    } else {
        full.width() as f32
    };
    let length = authored_tail.length.min(available_length);
    if length <= 0.0 || length >= available_length {
        return Ok(body_only_callout(full, body_radius));
    }
    let body = match authored_tail.side {
        CalloutSide::Top => KurboRect::new(full.x0, full.y0 + f64::from(length), full.x1, full.y1),
        CalloutSide::Right => {
            KurboRect::new(full.x0, full.y0, full.x1 - f64::from(length), full.y1)
        }
        CalloutSide::Bottom => {
            KurboRect::new(full.x0, full.y0, full.x1, full.y1 - f64::from(length))
        }
        CalloutSide::Left => KurboRect::new(full.x0 + f64::from(length), full.y0, full.x1, full.y1),
    };
    let radius = resolved_radius(body_radius, body);
    let span = if authored_tail.side.is_vertical() {
        body.width() as f32
    } else {
        body.height() as f32
    };
    let max_width = (span - 2.0 * (radius + TAIL_CORNER_GAP)).max(0.0);
    let tail_width = authored_tail.width.min(max_width);
    if tail_width <= 0.0 {
        return Ok(body_only_callout(full, body_radius));
    }
    let half_width = tail_width * 0.5;
    let edge_clearance = radius + TAIL_CORNER_GAP + half_width;
    let center = authored_tail
        .offset
        .clamp(edge_clearance, (span - edge_clearance).max(edge_clearance));
    let tail_radius = authored_tail
        .radius
        .min(half_width * 0.499)
        .min(length * 0.499);
    Ok(Some(SdfCallout::new(
        body,
        radius,
        SdfCalloutTail::new(
            authored_tail.side.sdf(),
            center,
            tail_width,
            length,
            tail_radius,
        ),
    )))
}

pub(super) fn callout_stroke(callout: SdfCallout, width: f32) -> SdfCalloutStroke {
    // Tileink's constructor accepts the authored full width and stores its half-width internally.
    SdfCalloutStroke::new(callout, width)
}

fn body_only_callout(body: KurboRect, radius: f32) -> Option<SdfCallout> {
    (body.width() > 0.0 && body.height() > 0.0).then(|| {
        SdfCallout::new(
            body,
            resolved_radius(radius, body),
            SdfCalloutTail::hidden(),
        )
    })
}

fn resolved_radius(radius: f32, body: KurboRect) -> f32 {
    radius.min(body.width().min(body.height()) as f32 * 0.5)
}

pub(super) fn callout_contains(callout: SdfCallout, point: Point) -> bool {
    // NaN is not a coordinate; SDF min/max operations must not turn it into a body hit.
    if !point.x.is_finite() || !point.y.is_finite() {
        return false;
    }
    if rounded_rect_contains(callout, point) {
        return true;
    }
    let tail = callout.tail;
    if !tail.visible {
        return false;
    }
    rounded_triangle_contains(callout_tail_triangle(callout), point)
}

fn rounded_rect_contains(callout: SdfCallout, point: Point) -> bool {
    let center = Point::new(
        (callout.start.x + callout.end.x) * 0.5,
        (callout.start.y + callout.end.y) * 0.5,
    );
    let half_width = (callout.end.x - callout.start.x).abs() * 0.5;
    let half_height = (callout.end.y - callout.start.y).abs() * 0.5;
    let radius = f64::from(callout.body_radius);
    let qx = (point.x - center.x).abs() - (half_width - radius);
    let qy = (point.y - center.y).abs() - (half_height - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) <= radius
}

fn callout_tail_triangle(callout: SdfCallout) -> SdfTriangle {
    let tail = callout.tail;
    let (x0, y0, x1, y1) = (
        callout.start.x.min(callout.end.x),
        callout.start.y.min(callout.end.y),
        callout.start.x.max(callout.end.x),
        callout.start.y.max(callout.end.y),
    );
    let source_half_width = f64::from(tail.width) * 0.5 - f64::from(tail.radius);
    let source_length = f64::from(tail.length) - f64::from(tail.radius);
    let center = f64::from(tail.offset);
    let (a, b, c) = match tail.side {
        SdfCalloutSide::Top => (
            Point::new(x0 + center - source_half_width, y0),
            Point::new(x0 + center + source_half_width, y0),
            Point::new(x0 + center, y0 - source_length),
        ),
        SdfCalloutSide::Right => (
            Point::new(x1, y0 + center - source_half_width),
            Point::new(x1, y0 + center + source_half_width),
            Point::new(x1 + source_length, y0 + center),
        ),
        SdfCalloutSide::Bottom => (
            Point::new(x0 + center - source_half_width, y1),
            Point::new(x0 + center + source_half_width, y1),
            Point::new(x0 + center, y1 + source_length),
        ),
        SdfCalloutSide::Left => (
            Point::new(x0, y0 + center - source_half_width),
            Point::new(x0, y0 + center + source_half_width),
            Point::new(x0 - source_length, y0 + center),
        ),
    };
    // Projection can collapse a positive tail at the body's coordinate precision. The shared
    // predicate handles its segment boundary without expanding it to a fabricated minimum size.
    SdfTriangle {
        a,
        b,
        c,
        corner_radius: tail.radius,
    }
}
