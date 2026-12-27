use super::*;
use peniko::kurbo::Point;

#[test]
fn collapsed_presentation_is_distinct_from_an_unrepresentable_inverse() {
    for transform in [
        Affine::scale(0.0),
        Affine::scale_non_uniform(0.0, 1.0),
        Affine::new([1.0, 2.0, 2.0, 4.0, 3.0, 5.0]),
    ] {
        assert!(is_collapsed(transform));
        assert!(try_inverse(transform).is_none());
    }
    for transform in [
        Affine::IDENTITY,
        Affine::scale(1e-200),
        Affine::scale(1e200),
        Affine::scale(2.0_f64.powi(-100)),
        Affine::scale_non_uniform(1e200, 1e-200),
        Affine::new([1.0, 1.0, 1.0, 1.0 + f64::EPSILON, 0.0, 0.0]),
    ] {
        assert!(!is_collapsed(transform), "{transform:?}");
    }
    for index in 0..6 {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut coefficients = Affine::IDENTITY.as_coeffs();
            coefficients[index] = value;
            assert!(!is_collapsed(Affine::new(coefficients)));
        }
    }
}

#[test]
fn supported_inverses_match_the_affine_reference_and_round_trip() {
    for transform in [
        Affine::IDENTITY,
        Affine::scale(2.0_f64.powi(-100)),
        Affine::scale(2.0_f64.powi(100)),
        Affine::rotate(0.37) * Affine::scale(2.0_f64.powi(-32)),
        Affine::translate((3.0, 5.0)) * Affine::rotate(0.2) * Affine::scale(2.0),
        Affine::new([2.0, 1.0, 0.5, 3.0, 10.0, 20.0]),
    ] {
        let inverse = try_inverse(transform).unwrap();
        assert_eq!(inverse, transform.inverse());
        for point in [Point::ORIGIN, Point::new(3.0, 4.0), Point::new(-12.0, 8.0)] {
            let result = inverse * (transform * point);
            assert!((result.x - point.x).abs() < 1e-9);
            assert!((result.y - point.y).abs() < 1e-9);
        }
    }
}

#[test]
fn singular_non_finite_and_unrepresentable_inverses_are_rejected() {
    for transform in [
        Affine::scale(0.0),
        Affine::new([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]),
        Affine::scale(1e200),
        Affine::scale(1e-200),
        Affine::new([0.5, 0.0, 0.0, 0.5, f64::MAX, 0.0]),
    ] {
        assert_eq!(try_inverse(transform), None);
    }
    for index in 0..6 {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut coefficients = Affine::IDENTITY.as_coeffs();
            coefficients[index] = value;
            assert_eq!(try_inverse(Affine::new(coefficients)), None);
        }
    }
}
