use super::*;

#[test]
fn every_direction_stays_inside_its_layout_box_when_rounded() {
    for direction in [
        TriangleDirection::Up,
        TriangleDirection::Right,
        TriangleDirection::Down,
        TriangleDirection::Left,
    ] {
        let triangle = triangle_sdf(20.0, 16.0, direction, 2.0).unwrap().unwrap();
        let radius = f64::from(triangle.corner_radius);
        let min_x = triangle.a.x.min(triangle.b.x).min(triangle.c.x) - radius;
        let min_y = triangle.a.y.min(triangle.b.y).min(triangle.c.y) - radius;
        let max_x = triangle.a.x.max(triangle.b.x).max(triangle.c.x) + radius;
        let max_y = triangle.a.y.max(triangle.b.y).max(triangle.c.y) + radius;
        assert!(min_x >= 0.0 && min_y >= 0.0);
        assert!(max_x <= 20.0 && max_y <= 16.0);
    }
}

#[test]
fn rounded_hit_test_includes_the_expanded_edge_but_not_distant_pixels() {
    let triangle = triangle_sdf(20.0, 20.0, TriangleDirection::Right, 2.0)
        .unwrap()
        .unwrap();
    assert!(rounded_triangle_contains(triangle, Point::new(2.0, 10.0)));
    assert!(rounded_triangle_contains(triangle, Point::new(18.0, 10.0)));
    assert!(!rounded_triangle_contains(triangle, Point::new(19.9, 0.1)));
}

#[test]
fn empty_layout_has_no_triangle_and_invalid_layout_is_reported() {
    assert!(
        triangle_sdf(0.0, 20.0, TriangleDirection::Right, 1.0)
            .unwrap()
            .is_none()
    );
    assert!(triangle_sdf(f32::NAN, 20.0, TriangleDirection::Right, 1.0).is_err());
}

#[test]
fn every_positive_layout_keeps_its_triangle_at_small_and_large_scales() {
    for size in [1.0e-20_f32, 1.0e-10, 1.0e-6, 1.0, 1.0e20] {
        for direction in [
            TriangleDirection::Up,
            TriangleDirection::Right,
            TriangleDirection::Down,
            TriangleDirection::Left,
        ] {
            for radius in [0.0, size * 0.1] {
                let triangle = triangle_sdf(size, size, direction, radius)
                    .unwrap()
                    .unwrap();
                assert!(rounded_triangle_contains(
                    triangle,
                    Point::new(f64::from(size) * 0.5, f64::from(size) * 0.5)
                ));
                assert!(!rounded_triangle_contains(
                    triangle,
                    Point::new(f64::from(size) * 1.25, -f64::from(size))
                ));
            }
        }
    }
}
