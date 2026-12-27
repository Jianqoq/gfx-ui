use super::UiAutomationError;

pub(super) fn drag_position(
    from: (f32, f32),
    to: (f32, f32),
    step: usize,
    steps: usize,
) -> Result<(f32, f32), UiAutomationError> {
    if steps == 0 || step > steps {
        return Err(UiAutomationError::InvalidDragSteps);
    }
    // Widen before subtraction: finite f32 endpoints can have an infinite f32 difference.
    // The final sample is authored data, not a cancellation-prone interpolation result.
    if step == steps {
        return Ok(to);
    }
    let t = step as f64 / steps as f64;
    let interpolate =
        |from: f32, to: f32| (f64::from(from) + (f64::from(to) - f64::from(from)) * t) as f32;
    Ok((interpolate(from.0, to.0), interpolate(from.1, to.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_steps_are_even_and_finish_at_requested_position() {
        assert_eq!(
            drag_position((2.0, 4.0), (10.0, 20.0), 1, 2),
            Ok((6.0, 12.0))
        );
        assert_eq!(
            drag_position((2.0, 4.0), (10.0, 20.0), 2, 2),
            Ok((10.0, 20.0))
        );
        assert_eq!(
            drag_position((0.0, 0.0), (1.0, 1.0), 1, 0),
            Err(UiAutomationError::InvalidDragSteps)
        );
        // Finite endpoints must not overflow their difference or lose the exact landing point.
        let from = (f32::MAX, -f32::MAX);
        let to = (-f32::MAX, f32::MAX);
        assert_eq!(drag_position(from, to, 1, 2), Ok((0.0, 0.0)));
        assert_eq!(drag_position(from, to, 2, 2), Ok(to));
        assert_eq!(
            drag_position((1.0e20, -1.0e20), (1.0, -1.0), 7, 7),
            Ok((1.0, -1.0))
        );
    }
}
