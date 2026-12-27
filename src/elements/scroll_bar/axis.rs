use crate::{
    elements::TriangleDirection,
    interaction::component_event::{DragStarted, Dragging},
};

#[derive(Clone, Copy)]
pub struct ScrollVertical;

#[derive(Clone, Copy)]
pub struct ScrollHorizontal;

pub trait ScrollAxis: Clone + Copy + 'static {
    fn viewport(size: (f32, f32)) -> f32;
    fn content(size: (f32, f32)) -> f32;
    fn cursor_abs(dragging: &Dragging) -> f32;
    // Recognition may occur well after pointer-down. The gesture retains that press origin;
    // using recognition coordinates here drops the initial movement and changes drag speed.
    fn cursor_abs_started(started: &DragStarted) -> f32;
    fn cursor_pos(x: f32, y: f32) -> f32;
    fn rect(
        viewport_pos: (f32, f32),
        viewport_size: (f32, f32),
        axis_start: f32,
        axis_len: f32,
        rail_thickness: f32,
        cross_start: f32,
        cross_len: f32,
    ) -> ((f32, f32), (f32, f32));
    fn decrement_direction() -> TriangleDirection;
    fn increment_direction() -> TriangleDirection;
    fn delta(delta_x: f32, delta_y: f32) -> f32;
    fn delta_vector(delta: f32) -> (f32, f32);
}

impl ScrollAxis for ScrollVertical {
    fn viewport(size: (f32, f32)) -> f32 {
        size.1
    }

    fn content(size: (f32, f32)) -> f32 {
        size.1
    }

    fn cursor_abs(dragging: &Dragging) -> f32 {
        dragging.y
    }

    fn cursor_abs_started(started: &DragStarted) -> f32 {
        started.start_y
    }

    fn cursor_pos(_x: f32, y: f32) -> f32 {
        y
    }

    fn rect(
        viewport_pos: (f32, f32),
        viewport_size: (f32, f32),
        axis_start: f32,
        axis_len: f32,
        rail_thickness: f32,
        cross_start: f32,
        cross_len: f32,
    ) -> ((f32, f32), (f32, f32)) {
        (
            (
                viewport_pos.0 + viewport_size.0 - rail_thickness + cross_start,
                viewport_pos.1 + axis_start,
            ),
            (cross_len, axis_len),
        )
    }

    fn decrement_direction() -> TriangleDirection {
        TriangleDirection::Up
    }

    fn increment_direction() -> TriangleDirection {
        TriangleDirection::Down
    }

    fn delta(_delta_x: f32, delta_y: f32) -> f32 {
        delta_y
    }

    fn delta_vector(delta: f32) -> (f32, f32) {
        (0.0, delta)
    }
}

impl ScrollAxis for ScrollHorizontal {
    fn viewport(size: (f32, f32)) -> f32 {
        size.0
    }

    fn content(size: (f32, f32)) -> f32 {
        size.0
    }

    fn cursor_abs(dragging: &Dragging) -> f32 {
        dragging.x
    }

    fn cursor_abs_started(started: &DragStarted) -> f32 {
        started.start_x
    }

    fn cursor_pos(x: f32, _y: f32) -> f32 {
        x
    }

    fn rect(
        viewport_pos: (f32, f32),
        viewport_size: (f32, f32),
        axis_start: f32,
        axis_len: f32,
        rail_thickness: f32,
        cross_start: f32,
        cross_len: f32,
    ) -> ((f32, f32), (f32, f32)) {
        (
            (
                viewport_pos.0 + axis_start,
                viewport_pos.1 + viewport_size.1 - rail_thickness + cross_start,
            ),
            (axis_len, cross_len),
        )
    }

    fn decrement_direction() -> TriangleDirection {
        TriangleDirection::Left
    }

    fn increment_direction() -> TriangleDirection {
        TriangleDirection::Right
    }

    fn delta(delta_x: f32, _delta_y: f32) -> f32 {
        delta_x
    }

    fn delta_vector(delta: f32) -> (f32, f32) {
        (delta, 0.0)
    }
}
