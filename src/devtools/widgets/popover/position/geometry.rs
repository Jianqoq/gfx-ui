//! Collision arithmetic over validated f32 inputs, widened before computing any edges.
use gfx_ui::rendering::backend::kurbo::Rect;

use super::{PopoverPlacement, PopoverStyleArgs, ResolvedPosition};

pub(super) fn resolve(
    origin: (f32, f32),
    trigger_size: (f32, f32),
    content_size: (f32, f32),
    window_size: (f32, f32),
    style: PopoverStyleArgs,
    opposite_gap: f32,
) -> ResolvedPosition {
    let origin = (f64::from(origin.0), f64::from(origin.1));
    let trigger_size = (f64::from(trigger_size.0), f64::from(trigger_size.1));
    let content_size = (f64::from(content_size.0), f64::from(content_size.1));
    let padding = style.viewport_padding;
    let viewport = Rect::new(
        f64::from(padding.left),
        f64::from(padding.top),
        f64::from(window_size.0) - f64::from(padding.right),
        f64::from(window_size.1) - f64::from(padding.bottom),
    );
    let anchor = Rect::from_origin_size(origin, trigger_size);
    let preferred_gap = f64::from(style.gap);
    let opposite_gap = f64::from(opposite_gap);
    let preferred_space = available_main_axis(style.placement, anchor, viewport, preferred_gap);
    let opposite = style.placement.opposite();
    let opposite_space = available_main_axis(opposite, anchor, viewport, opposite_gap);
    let main_size = if style.placement.is_vertical() {
        content_size.1
    } else {
        content_size.0
    };
    let placement = if main_size > preferred_space && opposite_space > preferred_space {
        opposite
    } else {
        style.placement
    };
    let gap = if placement == style.placement {
        preferred_gap
    } else {
        opposite_gap
    };
    let desired = desired_origin(placement, origin, trigger_size, content_size, gap);
    // Nonnegative f32 padding bounds both results to the finite f32 domain. Oversized content
    // or padding intentionally pins to the leading edge; it never repairs an invalid operand.
    ResolvedPosition {
        origin: (
            desired
                .0
                .clamp(viewport.x0, (viewport.x1 - content_size.0).max(viewport.x0))
                as f32,
            desired
                .1
                .clamp(viewport.y0, (viewport.y1 - content_size.1).max(viewport.y0))
                as f32,
        ),
        placement,
    }
}

fn desired_origin(
    placement: PopoverPlacement,
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    (content_width, content_height): (f64, f64),
    gap: f64,
) -> (f64, f64) {
    use PopoverPlacement::*;
    match placement {
        BottomStart => (x, y + height + gap),
        Bottom => (x + (width - content_width) * 0.5, y + height + gap),
        BottomEnd => (x + width - content_width, y + height + gap),
        TopStart => (x, y - content_height - gap),
        Top => (x + (width - content_width) * 0.5, y - content_height - gap),
        TopEnd => (x + width - content_width, y - content_height - gap),
        RightStart => (x + width + gap, y),
        Right => (x + width + gap, y + (height - content_height) * 0.5),
        RightEnd => (x + width + gap, y + height - content_height),
        LeftStart => (x - content_width - gap, y),
        Left => (x - content_width - gap, y + (height - content_height) * 0.5),
        LeftEnd => (x - content_width - gap, y + height - content_height),
    }
}

fn available_main_axis(placement: PopoverPlacement, anchor: Rect, viewport: Rect, gap: f64) -> f64 {
    use PopoverPlacement::*;
    let available = match placement {
        BottomStart | Bottom | BottomEnd => viewport.y1 - anchor.y1 - gap,
        TopStart | Top | TopEnd => anchor.y0 - viewport.y0 - gap,
        RightStart | Right | RightEnd => viewport.x1 - anchor.x1 - gap,
        LeftStart | Left | LeftEnd => anchor.x0 - viewport.x0 - gap,
    };
    available.max(0.0)
}
