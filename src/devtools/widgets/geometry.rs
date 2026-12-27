//! Shared checked numerical boundaries and viewport reveal geometry.
pub(crate) fn finite(value: f32, property: &str) -> anyhow::Result<f32> {
    anyhow::ensure!(value.is_finite(), "{property} must be finite, got {value}");
    Ok(value)
}

/// Narrow a computed coordinate only after proving it fits the layout scalar domain.
pub(crate) fn f32_value(value: f64, property: &str) -> anyhow::Result<f32> {
    anyhow::ensure!(
        value.is_finite() && value.abs() <= f64::from(f32::MAX),
        "{property} must fit a finite f32, got {value}"
    );
    Ok(value as f32)
}

pub(crate) fn non_negative(value: f32, property: &str) -> anyhow::Result<f32> {
    anyhow::ensure!(
        value.is_finite() && value >= 0.0,
        "{property} must be finite and nonnegative, got {value}"
    );
    Ok(value)
}

pub(crate) fn size(value: (f32, f32), property: &str) -> anyhow::Result<(f32, f32)> {
    anyhow::ensure!(
        value.0.is_finite() && value.1.is_finite() && value.0 >= 0.0 && value.1 >= 0.0,
        "{property} must be a finite nonnegative size, got {value:?}"
    );
    Ok(value)
}

/// Resolve finite edge reservations before clipping a legitimately exhausted box to zero.
pub(crate) fn remaining_extent(
    total: f32,
    leading: f32,
    trailing: f32,
    property: &str,
) -> anyhow::Result<f32> {
    non_negative(total, property)?;
    non_negative(leading, property)?;
    non_negative(trailing, property)?;
    Ok((f64::from(total) - f64::from(leading) - f64::from(trailing)).max(0.0) as f32)
}

/// Minimum reveal movement in a shared coordinate space; no movement is an explicit absence.
/// Signed finite offsets include spring displacement. f64 edges preserve valid large coordinates.
pub(crate) fn reveal_offset(
    current: f32,
    viewport_start: f32,
    viewport_extent: f32,
    target_start: f32,
    target_extent: f32,
) -> anyhow::Result<Option<f64>> {
    finite(current, "reveal.current")?;
    finite(viewport_start, "reveal.viewport_start")?;
    non_negative(viewport_extent, "reveal.viewport_extent")?;
    finite(target_start, "reveal.target_start")?;
    non_negative(target_extent, "reveal.target_extent")?;
    if viewport_extent == 0.0 {
        return Ok(None);
    }
    let [
        current,
        viewport_start,
        viewport_extent,
        target_start,
        target_extent,
    ] = [
        current,
        viewport_start,
        viewport_extent,
        target_start,
        target_extent,
    ]
    .map(f64::from);
    let viewport_end = viewport_start + viewport_extent;
    let target_end = target_start + target_extent;
    Ok(if target_extent > viewport_extent {
        if target_start > viewport_start {
            Some(current + target_start - viewport_start)
        } else if target_end < viewport_end {
            Some(current + target_end - viewport_end)
        } else {
            None
        }
    } else if target_start < viewport_start {
        Some(current + target_start - viewport_start)
    } else if target_end > viewport_end {
        Some(current + target_end - viewport_end)
    } else {
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrowing_layout_outputs_rejects_overflow_instead_of_clipping_or_defaulting() {
        for invalid in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from(f32::MAX) * 2.0,
            -f64::from(f32::MAX) * 2.0,
        ] {
            assert!(f32_value(invalid, "computed coordinate").is_err());
        }
        assert_eq!(
            f32_value(f64::from(f32::MAX), "coordinate").unwrap(),
            f32::MAX
        );
        assert_eq!(
            f32_value(-f64::from(f32::MAX), "coordinate").unwrap(),
            -f32::MAX
        );
        assert_eq!(f32_value(0.125, "coordinate").unwrap(), 0.125);
    }

    #[test]
    fn finite_over_budget_borders_leave_empty_space_without_hiding_invalid_values() {
        assert_eq!(remaining_extent(10.0, 8.0, 8.0, "padding").unwrap(), 0.0);
        assert_eq!(
            remaining_extent(f32::MAX, f32::MAX, f32::MAX, "padding").unwrap(),
            0.0
        );
        assert_eq!(remaining_extent(100.0, 8.0, 12.0, "padding").unwrap(), 80.0);
        assert!(remaining_extent(10.0, f32::NAN, 8.0, "padding").is_err());
        assert!(remaining_extent(10.0, -1.0, 8.0, "padding").is_err());
    }

    #[test]
    fn invalid_values_are_rejected_and_finite_signed_coordinates_are_preserved() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(finite(value, "coordinate").is_err());
            assert!(non_negative(value, "extent").is_err());
        }
        assert!(non_negative(-1.0, "extent").is_err());
        assert_eq!(finite(-f32::MAX, "coordinate").unwrap(), -f32::MAX);
        assert_eq!(size((0.0, f32::MAX), "size").unwrap(), (0.0, f32::MAX));
        assert!(size((1.0, -1.0), "size").is_err());
    }

    #[test]
    fn visible_and_collapsed_ranges_do_not_request_a_position_change() {
        assert_eq!(reveal_offset(-12.0, 0.0, 100.0, 20.0, 10.0).unwrap(), None);
        assert_eq!(reveal_offset(42.0, 0.0, 0.0, 200.0, 20.0).unwrap(), None);
    }

    #[test]
    fn reveal_uses_finite_global_edges_and_rejects_invalid_geometry() {
        assert_eq!(
            reveal_offset(0.0, 0.0, f32::MAX, f32::MAX, f32::MAX).unwrap(),
            Some(f64::from(f32::MAX))
        );
        assert_eq!(
            reveal_offset(-12.0, 0.0, 100.0, 150.0, 20.0).unwrap(),
            Some(58.0)
        );
        assert!(reveal_offset(42.0, 0.0, -1.0, 20.0, 10.0).is_err());
        assert!(reveal_offset(42.0, 0.0, 0.0, f32::NAN, 10.0).is_err());
        let offset = reveal_offset(42.0, f32::MAX, f32::MAX, 0.0, 20.0)
            .unwrap()
            .unwrap();
        assert!(offset.is_finite() && offset < 0.0);
    }

    #[test]
    fn ensure_visible_uses_the_minimum_offset_change() {
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 10.0, 20.0).unwrap(),
            Some(90.0)
        );
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 90.0, 30.0).unwrap(),
            Some(120.0)
        );
        assert_eq!(reveal_offset(100.0, 20.0, 80.0, 30.0, 20.0).unwrap(), None);
    }

    #[test]
    fn a_target_covering_the_viewport_does_not_jump_between_edges() {
        assert_eq!(reveal_offset(100.0, 20.0, 80.0, 0.0, 140.0).unwrap(), None);
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 90.0, 140.0).unwrap(),
            Some(170.0)
        );
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, -80.0, 120.0).unwrap(),
            Some(40.0)
        );
    }
}
