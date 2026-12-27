//! Invalid inputs must not become successful no-ops or a different painted shape.
use super::*;
use crate::testing::{semantic_snapshot, with_build_context};

#[test]
fn imperative_parameter_changes_wake_the_frame_that_validates_and_places_them() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        let redraw = bar.get_base().get_redraw_signal();
        redraw.set(false);
        bar.min_thumb(60.0);
        assert!(redraw.replace(false));
        bar.sensitivity(2.0);
        assert!(redraw.replace(false));
        bar.automatic_sensitivity();
        assert!(redraw.replace(false));
        bar.line_step(60.0);
        assert!(redraw.replace(false));
    });
}

#[test]
fn invalid_metrics_are_errors_even_when_no_scroll_range_is_visible() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        for inactive in [false, true] {
            let original = [
                100.0,
                100.0,
                if inactive { 100.0 } else { 400.0 },
                0.0,
                20.0,
                10.0,
                4.0,
            ];
            for index in [0, 1, 2, 4, 5, 6] {
                let mut values = original;
                values[index] = invalid;
                assert!(
                    calculate_geometry(
                        values[0], values[1], values[2], values[3], values[4], values[5], values[6]
                    )
                    .is_err()
                );
            }
        }
    }
    for offset in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(calculate_geometry(100.0, 100.0, 400.0, offset, 20.0, 0.0, 0.0).is_err());
    }
    assert!(
        calculate_geometry(0.0, 0.0, 0.0, 0.0, 20.0, 0.0, 0.0)
            .unwrap()
            .is_none()
    );
}

#[test]
fn finite_large_metrics_preserve_the_thumb_ratio_without_multiplication_overflow() {
    let geometry = calculate_geometry(1.0e30, 1.0e30, 2.0e30, 0.0, 0.0, 0.0, 0.0)
        .unwrap()
        .unwrap();
    assert!((geometry.thumb_len / geometry.track_len - 0.5).abs() < 1.0e-6);
    let geometry = calculate_geometry(1.0e30, f32::MAX, f32::MAX, 0.0, 0.0, f32::MAX, f32::MAX)
        .unwrap()
        .unwrap();
    assert!(geometry.track_len > 0.0 && geometry.track_len.is_finite());
}

#[test]
fn rejected_size_updates_preserve_committed_metrics_and_offset() {
    fn check<D: ScrollAxis>(ctx: &mut BuildContext<'_>) {
        let mut bar = ScrollBar::<D>::build(ctx).unwrap();
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        bar.set_content_size((400.0, 400.0)).unwrap();
        bar.set_offset(75.0).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, -1.0] {
            for size in [(invalid, 100.0), (100.0, invalid)] {
                assert!(bar.set_viewport_size(size).is_err());
                assert!(bar.set_content_size(size).is_err());
                assert!(bar.set_rail_size(size).is_err());
                assert_eq!(bar.state.viewport_size.get_val(), (100.0, 100.0));
                assert_eq!(bar.state.content_size.get_val(), (400.0, 400.0));
                assert_eq!(bar.state.rail_size.get_val(), None);
                assert_eq!(bar.get_offset(), 75.0);
            }
        }
    }
    with_build_context(|ctx| {
        check::<ScrollHorizontal>(ctx);
        check::<ScrollVertical>(ctx);
    });
}

#[test]
fn authored_invalid_thickness_reports_a_frame_error_and_can_recover() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, -1.0] {
            bar.paint_thickness(invalid);
            assert!(semantic_snapshot(bar.as_mut(), ctx, (100.0, 100.0)).is_err());
            assert!(bar.contains_point((0.0, 0.0)).is_err());
            bar.paint_thickness(4.0);
            semantic_snapshot(bar.as_mut(), ctx, (100.0, 100.0)).unwrap();
        }
        bar.min_thumb(f32::NAN);
        assert!(semantic_snapshot(bar.as_mut(), ctx, (100.0, 100.0)).is_err());
        bar.min_thumb(20.0);
        semantic_snapshot(bar.as_mut(), ctx, (100.0, 100.0)).unwrap();
    });
}

#[test]
fn controller_rejects_nonfinite_motion_and_finite_extremes_still_clamp() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        bar.set_content_size((100.0, f32::MAX)).unwrap();
        let controller = bar.controller();
        controller.set_offset(100.0).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(controller.set_offset(invalid).is_err());
            assert!(controller.scroll_by(invalid).is_err());
            assert_eq!(controller.offset(), 100.0);
        }
        controller.scroll_by(f32::MAX).unwrap();
        assert_eq!(controller.offset(), controller.max_offset());
        controller.scroll_by(-f32::MAX).unwrap();
        assert_eq!(controller.offset(), 0.0);
        for elasticity in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(bar.enable_spring(elasticity).is_err());
        }
    });
}

#[test]
fn an_explicit_controller_position_retires_existing_spring_displacement() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        bar.set_content_size((100.0, 400.0)).unwrap();
        let mut spring = SpringState::new(0.5);
        spring.set_overscroll(50.0, 100.0);
        bar.state.spring.set(Some(spring));
        let controller = bar.controller();
        assert!(controller.offset() > 0.0);
        assert!(controller.set_offset(0.0).unwrap());
        assert_eq!(controller.offset(), 0.0);
        assert_eq!(bar.state.spring.get_val().unwrap().overscroll, 0.0);
    });
}

#[test]
fn a_collapsed_viewport_retires_spring_displacement_without_invalid_geometry() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((100.0, 100.0), (100.0, 400.0), None)
            .unwrap();
        bar.enable_spring(0.5).unwrap();
        let mut spring = bar.state.spring.get_val().unwrap();
        spring.set_overscroll(50.0, 100.0);
        bar.state.spring.set(Some(spring));
        bar.set_viewport_size((100.0, 0.0)).unwrap();
        assert_eq!(bar.get_offset(), 0.0);
        assert_eq!(bar.state.spring.get_val().unwrap().overscroll, 0.0);
        assert!(bar.state.geometry::<ScrollVertical>().unwrap().is_none());
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        assert!(bar.state.geometry::<ScrollVertical>().unwrap().is_some());
    });
}

#[test]
fn replacing_the_metric_set_clamps_against_the_new_range_only() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((100.0, 100.0), (100.0, 200.0), None)
            .unwrap();
        bar.set_offset(80.0).unwrap();
        bar.set_metrics((100.0, 200.0), (100.0, 1000.0), None)
            .unwrap();
        assert_eq!(bar.get_offset(), 80.0);
        assert!(
            bar.set_metrics((100.0, 300.0), (100.0, f32::NAN), None)
                .is_err()
        );
        assert_eq!(bar.get_offset(), 80.0);
        assert_eq!(bar.state.viewport_size.get_val(), (100.0, 200.0));
        assert_eq!(bar.state.content_size.get_val(), (100.0, 1000.0));
    });
}
