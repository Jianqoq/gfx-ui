use super::*;

#[derive(Debug)]
struct AcceptsEveryPoint;

impl Shape for AcceptsEveryPoint {
    fn contains_point(&self, _: f32, _: f32) -> bool {
        true
    }
}

fn region(transform: Affine) -> Region {
    Region {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        transform,
        shape: Rc::new(AcceptsEveryPoint),
    }
}

#[test]
fn small_invertible_transforms_preserve_local_hit_regions() {
    for power in [0, 16, 32, 64, 100] {
        let scale = 2.0_f64.powi(-power);
        for sign in [-1.0, 1.0] {
            for angle in [0.0, 0.37, -1.2] {
                let transform =
                    Affine::rotate(angle) * Affine::scale_non_uniform(scale * sign, scale * 2.0);
                let region = region(transform);
                for (local, expected) in
                    [(Point::new(3.0, 4.0), true), (Point::new(11.0, 4.0), false)]
                {
                    let world = transform * local;
                    assert_eq!(
                        region.contains_point(world.x as f32, world.y as f32),
                        expected,
                        "power={power}, sign={sign}, angle={angle}, local={local:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn local_bounds_are_checked_before_f32_coordinate_underflow() {
    for sign in [-1.0, 1.0] {
        let region = region(Affine::scale_non_uniform(sign * 1e20, 1e20));
        assert!(!region.contains_point((-sign * 1e-30) as f32, 1e20));
        assert!(region.contains_point((sign * 1e-30) as f32, 1e20));
    }
}

#[test]
fn non_finite_pointer_coordinates_never_reach_the_shape_predicate() {
    let region = region(Affine::IDENTITY);
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(!region.contains_point(value, 1.0));
        assert!(!region.contains_point(1.0, value));
    }
}

#[test]
fn singular_and_non_finite_transforms_have_no_hit_region() {
    for transform in [
        Affine::scale(0.0),
        Affine::new([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]),
    ] {
        assert!(!region(transform).contains_point(1.0, 1.0));
    }
    for index in 0..6 {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut coefficients = Affine::IDENTITY.as_coeffs();
            coefficients[index] = value;
            assert!(!region(Affine::new(coefficients)).contains_point(1.0, 1.0));
        }
    }
}

#[test]
fn local_bounds_keep_half_open_edges_and_empty_regions() {
    let mut region = region(Affine::translate((30.0, 40.0)));
    region.x = 2.0;
    region.y = 3.0;
    assert!(region.contains_point(32.0, 43.0));
    assert!(!region.contains_point(42.0, 43.0));
    assert!(!region.contains_point(32.0, 53.0));
    region.width = 0.0;
    assert!(!region.contains_point(32.0, 43.0));
    region.width = 10.0;
    region.height = -1.0;
    assert!(!region.contains_point(32.0, 43.0));
}
