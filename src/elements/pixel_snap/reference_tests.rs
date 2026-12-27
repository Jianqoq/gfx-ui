use super::*;

#[test]
fn logical_text_baseline_fits_before_device_rasterization() {
    for dpi in [1.0_f32, 1.25, 1.5, 2.0] {
        for top in [-43.5_f64, 54.0, 54.375, 54.5, 91.75, 10_000.125] {
            let dpr = f64::from(dpi);
            let plan = plan(Affine::translate((20., top)), dpi, true);
            let grid = plan.layout_baseline_grid(dpi).unwrap();
            for line in [12.0_f32, 15.0, 37.625] {
                let expected = (((top + f64::from(line) + 0.5).floor() * dpr) + 0.5).floor();
                let actual = (plan.transform.as_coeffs()[5] + grid.line_y(line)) * dpr;
                assert!((actual - expected).abs() < 1.0e-8, "{dpi} {top} {line}");
            }
        }
    }

    let rest = Affine::translate((20., 54.));
    let dpi = 1.25;
    let expected = plan(rest, dpi, true).layout_baseline_grid(dpi);
    let moving = plan_with_reference(
        Affine::translate((0.17, 2.8)) * rest,
        dpi,
        true,
        Affine::translate((0.17, 2.8)),
    );
    assert_eq!(moving.layout_baseline_grid(dpi), expected);
    assert_eq!(
        plan(Affine::translate((20., 58.)), dpi, true).layout_baseline_grid(dpi),
        expected
    );
    assert!(plan(rest, dpi, false).layout_baseline_grid(dpi).is_none());
    assert!(
        plan(rest * Affine::scale(1.25), dpi, true)
            .layout_baseline_grid(dpi)
            .is_none()
    );
}

fn plan_with_reference(
    transform: Affine,
    dpi: f32,
    enabled: bool,
    reference: Affine,
) -> PixelSnapPlan {
    PixelSnapReference::between(Affine::IDENTITY, reference)
        .unwrap()
        .plan(transform, transform, dpi, enabled, |ancestor| ancestor)
}

fn close(actual: Affine, expected: Affine) {
    for (a, b) in actual.as_coeffs().into_iter().zip(expected.as_coeffs()) {
        assert!((a - b).abs() < 1e-8, "{actual:?} != {expected:?}");
    }
}

#[test]
fn resting_geometry_is_fitted_before_fractional_presentation_and_keeps_its_cache_grid() {
    for dpi in [1.0_f32, 1.25, 1.5, 2.0] {
        let rest = Affine::translate((13.23, 17.36)) * Affine::scale(1.25);
        let expected = plan(rest, dpi, true);
        for (x, scale) in [
            (28.0, 0.997),
            (12.125, 0.999),
            (0.001, 0.999999),
            (0.0, 1.0),
            (-12.125, 0.99),
        ] {
            let presentation = Affine::translate((x, 0.37 * x)) * Affine::scale(scale);
            let actual = plan_with_reference(presentation * rest, dpi, true, presentation);
            close(actual.transform, presentation * expected.transform);
            assert_eq!(
                actual.grid, expected.grid,
                "presentation must not rebuild hinted local scenes"
            );
            assert_eq!(actual.size((24.3, 24.7)), expected.size((24.3, 24.7)));
            assert_eq!(actual.extent(1.3), expected.extent(1.3));
        }
    }
}

#[test]
fn exact_primitives_remain_exact_inside_a_fitting_reference() {
    let presentation = Affine::translate((13.23, 17.36)) * Affine::rotate(0.23);
    let exact = presentation * Affine::translate((0.13, 0.71));
    close(
        plan_with_reference(exact, 1.25, false, presentation).transform,
        exact,
    );
}

#[test]
fn reference_preserves_origin_rotation_and_exact_resting_geometry() {
    let origin = Affine::translate((113.25, -17.5));
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        for linear in [
            Affine::scale(0.997),
            Affine::rotate(0.23),
            Affine::skew(0.12, -0.03),
        ] {
            let presentation = origin * linear * origin.inverse();
            let rest = Affine::translate((-12.3, 27.2));
            let actual = plan_with_reference(presentation * rest, dpi, true, presentation);
            close(
                actual.transform,
                presentation * plan(rest, dpi, true).transform,
            );
            assert!(actual.grid.is_some());
            for exact_rest in [
                rest * Affine::rotate(0.4),
                rest * Affine::scale_non_uniform(1., 2.),
            ] {
                let world = presentation * exact_rest;
                let actual = plan_with_reference(world, dpi, true, presentation);
                assert_eq!(
                    actual.transform, world,
                    "unfitted geometry retains its original coefficients"
                );
                assert!(actual.grid.is_none());
            }
        }
    }
}

#[test]
fn collapsed_references_skip_fitting_and_invalid_references_are_rejected() {
    for presentation in [
        Affine::scale(0.),
        Affine::new([1., 2., 2., 4., 17.3, -12.5]),
    ] {
        let reference = PixelSnapReference::between(Affine::IDENTITY, presentation).unwrap();
        let actual = reference.plan(presentation, presentation, 1.25, true, |ancestor| ancestor);
        assert_eq!(actual.transform, presentation);
        assert!(actual.grid.is_none());
    }
    for presentation in [
        Affine::new([1., 0., 0., 1., f64::NAN, 0.]),
        Affine::scale(f64::INFINITY),
        Affine::scale(1e-200),
        Affine::scale(1e200),
    ] {
        assert!(PixelSnapReference::between(Affine::IDENTITY, presentation).is_err());
    }
}

#[test]
fn reference_fits_the_text_content_origin_and_never_changes_authored_geometry() {
    use crate::{build::Widget, elements::Text, testing::with_build_context};
    use peniko::kurbo::Point;
    with_build_context(|build| {
        let mut text = Text::build(build).unwrap();
        text.pixel_snap(true);
        let base = text.get_base_mut();
        base.global_x = -13.3;
        base.global_y = 17.2;
        base.set_size(24.3, 24.7);
        let id = text.id();
        let origin = Point::new(0.3, 0.7);
        let resting = text.get_base().world_transform();
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            let expected = text
                .get_base()
                .paint_plan_from_origin(id, origin, dpi, true, None)
                .unwrap();
            for presentation in [
                Affine::translate((0.13, -0.37)) * Affine::scale(0.997),
                Affine::IDENTITY,
            ] {
                text.get_base_mut()
                    .set_ancestor_presentation(presentation, false);
                let exact = text.get_base().world_transform();
                let bounds = text.get_base().world_bounds();
                let actual = text
                    .get_base()
                    .paint_plan_from_origin(
                        id,
                        origin,
                        dpi,
                        true,
                        Some(&PixelSnapReference::between(Affine::IDENTITY, presentation).unwrap()),
                    )
                    .unwrap();
                close(actual.transform, presentation * expected.transform);
                assert_eq!(text.get_base().world_transform(), exact);
                assert_eq!(text.get_base().world_bounds(), bounds);
                assert_eq!(text.get_base().get_size(), (24.3, 24.7));
                close(exact, presentation * resting);
            }
        }
    });
}

#[test]
fn inherited_presentation_cancellation_preserves_exact_half_pixel_ties() {
    use crate::{build::Widget, elements::Rect, testing::with_build_context};
    with_build_context(|build| {
        let mut rect = Rect::build(build).unwrap();
        rect.pixel_snap(true);
        rect.get_base_mut().global_x = 12.5;
        rect.get_base_mut().global_y = -17.5;
        let id = rect.id();
        let origin = peniko::kurbo::Point::ORIGIN;
        for dpi in [1., 1.25, 1.5, 2.] {
            rect.get_base_mut()
                .set_ancestor_presentation(Affine::IDENTITY, false);
            let expected = rect
                .get_base()
                .paint_plan_from_origin(id, origin, dpi, true, None)
                .unwrap();
            for presentation in [
                Affine::translate((12.13, 3.37)) * Affine::scale(0.997),
                Affine::rotate(0.23),
                Affine::IDENTITY,
            ] {
                rect.get_base_mut()
                    .set_ancestor_presentation(presentation, false);
                let actual = rect
                    .get_base()
                    .paint_plan_from_origin(
                        id,
                        origin,
                        dpi,
                        true,
                        Some(&PixelSnapReference::between(Affine::IDENTITY, presentation).unwrap()),
                    )
                    .unwrap();
                close(actual.transform, presentation * expected.transform);
                assert_eq!(actual.grid, expected.grid);
            }
        }
    });
}

#[test]
fn paired_reference_preserves_half_pixel_ties_in_a_transformed_parent() {
    let resting = Affine::translate((13.25, -17.5)) * Affine::scale(1.25);
    for local in [Affine::IDENTITY, Affine::translate((12.5, -17.5))] {
        for dpi in [1., 1.25, 1.5, 2.] {
            let expected = plan(resting * local, dpi, true);
            for scale in [0.997, 0.99999, 1., 0.99, 1.] {
                let current = resting * (Affine::translate((12.13, 3.37)) * Affine::scale(scale));
                let reference = PixelSnapReference::between(resting, current).unwrap();
                let actual = reference.plan(current * local, current, dpi, true, |ancestor| {
                    ancestor * local
                });
                close(
                    actual.transform,
                    (current * resting.inverse()) * expected.transform,
                );
                assert_eq!(actual.grid, expected.grid);
                assert_eq!(actual.size((24.3, 24.7)), expected.size((24.3, 24.7)));
                assert_eq!(actual.extent(1.3), expected.extent(1.3));
            }
        }
    }
}

#[test]
fn resting_text_keeps_its_horizontal_phase_through_presentation() {
    for dpi in [1.0_f32, 1.25, 1.5, 2.0] {
        let device_scale = f64::from(dpi);
        for device_x in [-20.625_f64, -20.5, 20.5, 20.625] {
            let rest = Affine::translate((device_x / device_scale, 12.25));
            let resting = plan(rest, dpi, true);
            let x = rest.as_coeffs()[4] * device_scale;
            let desired = (x * 4.0 + 0.5).floor() * 0.25;
            let actual =
                (resting.transform.as_coeffs()[4] + resting.glyph_x_phase(dpi)) * device_scale;
            assert!((desired - actual).abs() < 1e-9);

            let presentation = Affine::translate((6.31, 0.39)) * Affine::scale(0.997);
            let moving = plan_with_reference(presentation * rest, dpi, true, presentation);
            assert_eq!(moving.glyph_x_phase(dpi), resting.glyph_x_phase(dpi));
        }
        let origin = Affine::translate((12.5, 17.0));
        assert_eq!(plan(origin, dpi, false).glyph_x_phase(dpi), 0.);
        assert_eq!(
            plan(origin * Affine::scale(1.25), dpi, true).glyph_x_phase(dpi),
            0.
        );
    }
}
