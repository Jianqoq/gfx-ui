use gfx_ui::rendering::backend::kurbo::Affine;
/// Translate a statically owned portal from its layout origin to a window-space destination.
pub(crate) fn transform_from_layout_origin(
    layout_origin: (f64, f64),
    window_position: (f32, f32),
) -> anyhow::Result<Affine> {
    for (value, property) in [
        (window_position.0, "portal.window_position.x"),
        (window_position.1, "portal.window_position.y"),
    ] {
        crate::devtools::widgets::geometry::finite(value, property)?;
    }
    anyhow::ensure!(
        layout_origin.0.is_finite() && layout_origin.1.is_finite(),
        "portal layout origin must be finite"
    );
    // Keep the untransformed base in the affine's f64 domain. A finite owner plus local position
    // can exceed the f32 window-coordinate range while still translating into the visible window.
    Ok(Affine::translate((
        f64::from(window_position.0) - layout_origin.0,
        f64::from(window_position.1) - layout_origin.1,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_positions_preserve_translation_beyond_the_f32_delta_range() {
        let maximum = f64::from(f32::MAX);
        let span = maximum * 2.0;
        let transform =
            transform_from_layout_origin((-maximum, maximum), (f32::MAX, -f32::MAX)).unwrap();
        assert_eq!(transform.as_coeffs(), [1.0, 0.0, 0.0, 1.0, span, -span]);
    }

    #[test]
    fn invalid_portal_coordinates_never_produce_a_transform() {
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for point in [(invalid, 0.0), (0.0, invalid)] {
                assert!(
                    transform_from_layout_origin(
                        (f64::from(point.0), f64::from(point.1)),
                        (0.0, 0.0)
                    )
                    .is_err()
                );
                assert!(transform_from_layout_origin((0.0, 0.0), point).is_err());
            }
        }
    }

    #[test]
    fn fractional_layout_origins_round_trip_without_pixel_rounding() {
        let origin = (12.25, -8.5);
        let destination = (42.75, 90.25);
        let transform = transform_from_layout_origin(origin, destination).unwrap();
        let moved = transform * gfx_ui::rendering::backend::kurbo::Point::from(origin);
        assert_eq!((moved.x, moved.y), (42.75, 90.25));
    }
}
