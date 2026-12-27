use super::*;

#[test]
fn tiny_tail_hit_geometry_stays_within_its_authored_extent() {
    for side in [
        CalloutSide::Top,
        CalloutSide::Right,
        CalloutSide::Bottom,
        CalloutSide::Left,
    ] {
        for width in [2.0e-6, f32::from_bits(1)] {
            let callout = callout_sdf(
                10.0,
                10.0,
                0.0,
                0.0,
                CalloutTail::new(side, 5.0, width, 1.0e-6, 0.0),
            )
            .unwrap()
            .unwrap();
            let beyond = match side {
                CalloutSide::Top => Point::new(5.0, -1.0e-5),
                CalloutSide::Right => Point::new(10.0 + 1.0e-5, 5.0),
                CalloutSide::Bottom => Point::new(5.0, 10.0 + 1.0e-5),
                CalloutSide::Left => Point::new(-1.0e-5, 5.0),
            };
            assert!(
                !callout_contains(callout, beyond),
                "{side:?}, width {width}"
            );
        }
    }
}

#[test]
fn every_tail_side_reserves_space_inside_the_layout_box() {
    for side in [
        CalloutSide::Top,
        CalloutSide::Right,
        CalloutSide::Bottom,
        CalloutSide::Left,
    ] {
        let callout = callout_sdf(
            100.0,
            40.0,
            8.0,
            1.0,
            CalloutTail::new(side, 50.0, 10.0, 6.0, 1.5),
        )
        .unwrap()
        .unwrap();
        assert!(callout.start.x >= 0.0 && callout.start.y >= 0.0);
        assert!(callout.end.x <= 100.0 && callout.end.y <= 40.0);
        let center = f64::from(callout.tail.offset);
        let halfway = f64::from(callout.tail.length * 0.5);
        let point = match callout.tail.side {
            SdfCalloutSide::Top => Point::new(callout.start.x + center, callout.start.y - halfway),
            SdfCalloutSide::Right => Point::new(callout.end.x + halfway, callout.start.y + center),
            SdfCalloutSide::Bottom => Point::new(callout.start.x + center, callout.end.y + halfway),
            SdfCalloutSide::Left => Point::new(callout.start.x - halfway, callout.start.y + center),
        };
        assert!(callout_contains(callout, point));
    }
}

#[test]
fn hidden_tail_restores_the_full_body_and_hit_shape() {
    let callout = callout_sdf(100.0, 40.0, 8.0, 0.0, CalloutTail::hidden())
        .unwrap()
        .unwrap();
    assert_eq!(callout.start, Point::ZERO);
    assert_eq!(callout.end, Point::new(100.0, 40.0));
    assert!(!callout.tail.visible);
    assert!(callout_contains(callout, Point::new(50.0, 39.0)));
}

#[test]
fn tail_offset_is_clamped_clear_of_rounded_corners() {
    let callout = callout_sdf(
        100.0,
        40.0,
        8.0,
        0.0,
        CalloutTail::new(CalloutSide::Bottom, -100.0, 10.0, 6.0, 1.5),
    )
    .unwrap()
    .unwrap();
    assert_eq!(callout.tail.offset, 15.0);
}

#[test]
fn layouts_too_small_for_a_tail_degrade_to_a_rounded_body() {
    let callout = callout_sdf(
        16.0,
        20.0,
        8.0,
        0.0,
        CalloutTail::new(CalloutSide::Bottom, 8.0, 10.0, 6.0, 1.5),
    )
    .unwrap()
    .unwrap();
    assert!(!callout.tail.visible);
    assert_eq!(callout.end, Point::new(16.0, 20.0));
}

// Regression: gfx_ui used to halve the requested width before Tileink halved it again.
#[test]
fn callout_stroke_preserves_the_authored_full_width() {
    let callout = callout_sdf(100.0, 40.0, 8.0, 0.5, CalloutTail::hidden())
        .unwrap()
        .unwrap();
    assert_eq!(callout_stroke(callout, 1.0).half_width, 0.5);
}

// Regression: child hit testing must use the same unified body-and-tail silhouette as paint.
#[test]
fn clip_shape_includes_visible_tail_and_excludes_hidden_tail_space() {
    let visible = CalloutClipShape {
        callout: callout_sdf(
            100.0,
            40.0,
            8.0,
            1.0,
            CalloutTail::new(CalloutSide::Bottom, 50.0, 10.0, 6.0, 1.5),
        )
        .unwrap(),
    };
    let hidden = CalloutClipShape {
        callout: callout_sdf(100.0, 40.0, 8.0, 1.0, CalloutTail::hidden()).unwrap(),
    };
    assert!(visible.contains_point(50.0, 37.0));
    assert!(!hidden.contains_point(50.0, 39.5));
    assert!(!visible.contains_point(1.0, 1.0));
    assert!(!visible.contains_point(f32::NAN, 37.0));
    assert!(!hidden.contains_point(50.0, f32::INFINITY));
}
