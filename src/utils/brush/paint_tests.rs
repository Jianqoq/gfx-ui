use super::paint::{image_paint_bounds, uv_to_point};
use super::*;
use crate::rendering::backend::kurbo::Point;
use crate::rendering::image_registry::ImageRegistry;
use crate::utils::gradient::ColorStop as GradientColorStop;

#[derive(Default)]
struct Registry {
    images: HashMap<ImageKey, Rc<Image>>,
}

impl ImageRegistry for Registry {
    fn contains_image(&self, key: ImageKey) -> bool {
        self.images.contains_key(&key)
    }

    fn insert_image(&mut self, key: ImageKey, image: Rc<Image>) -> bool {
        self.images.insert(key, image).is_none()
    }
}

#[test]
fn image_decode_failure_is_cached_and_reported_to_every_destination() {
    let image = ImageBrush::new(env!("CARGO_MANIFEST_DIR"));
    let brush = Brush::Image(image.clone());
    for _ in 0..2 {
        let mut registry = Registry::default();
        let error = sync_image_brush(&mut registry, &brush).unwrap_err();
        assert!(error.to_string().contains(env!("CARGO_MANIFEST_DIR")));
        assert!(image.image.get().unwrap().is_err());
        assert!(registry.images.is_empty());
    }
}

#[test]
fn malformed_image_bounds_are_errors_instead_of_transparent_paint() {
    let brush = Brush::image_path("texture.png");
    let cover = Brush::Image(
        ImageBrush::from_rgba8(1, 1, vec![255; 4])
            .unwrap()
            .with_fit(ImageFit::Cover),
    );
    for bounds in [
        [f32::NAN, 0.0, 10.0, 10.0],
        [0.0, f32::INFINITY, 10.0, 10.0],
        [0.0, 0.0, -1.0, 10.0],
        [0.0, 0.0, 0.0, 10.0],
        [0.0, 0.0, 10.0, 0.0],
        [0.0, 0.0, f32::INFINITY, 10.0],
    ] {
        assert!(to_tileink_brush(&brush, bounds[0], bounds[1], bounds[2], bounds[3]).is_err());
        assert!(to_tileink_brush(&cover, bounds[0], bounds[1], bounds[2], bounds[3]).is_err());
    }
    assert!(to_tileink_brush(&brush, f32::MAX, f32::MAX, f32::MAX, f32::MAX).is_ok());
}

#[test]
fn cover_preserves_the_pixels_and_crops_both_orientations_about_the_destination_center() {
    use crate::rendering::backend::kurbo::Rect as KurboRect;

    let destination = KurboRect::new(15.0, 9.0, 45.0, 39.0);
    for ((width, height), expected) in [
        ((8, 4), KurboRect::new(0.0, 9.0, 60.0, 39.0)),
        ((4, 8), KurboRect::new(15.0, -6.0, 45.0, 54.0)),
        ((4, 4), destination),
    ] {
        let image = ImageBrush::from_rgba8(width, height, vec![255; (width * height * 4) as usize])
            .unwrap();
        let cover = image.clone().with_fit(ImageFit::Cover);
        assert_ne!(image, cover);
        assert_eq!(image.key(), cover.key());
        assert!(Rc::ptr_eq(&image.image().unwrap(), &cover.image().unwrap()));
        assert_eq!(
            image_paint_bounds(&image, destination).unwrap(),
            destination
        );
        assert_eq!(image_paint_bounds(&cover, destination).unwrap(), expected);
        let replacement = cover.replacing_rgba8(1, 1, vec![0, 0, 0, 0]).unwrap();
        assert_eq!(replacement.key(), cover.key());
        assert_eq!(replacement.fit(), ImageFit::Cover);
    }
}

#[test]
fn uv_projection_widens_before_multiply_and_add() {
    let point = uv_to_point([2.0, -2.0], f32::MAX, -f32::MAX, f32::MAX, f32::MAX);
    assert_eq!(
        point,
        Point::new(f64::from(f32::MAX) * 3.0, -f64::from(f32::MAX) * 3.0)
    );
}

#[test]
fn malformed_gradient_geometry_is_reported_before_backend_conversion() {
    let brush = Brush::Linear {
        stops: GradientStops { stops: vec![] },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    };
    assert!(to_tileink_brush(&brush, 0.0, 0.0, 10.0, 10.0).is_err());
}

#[test]
fn radial_conversion_rejects_collapsed_and_overflowing_resolved_extents() {
    let radial = |radius| Brush::Radial {
        stops: GradientStops {
            stops: vec![
                GradientColorStop {
                    position: 0.0,
                    color: Color::BLACK,
                },
                GradientColorStop {
                    position: 1.0,
                    color: Color::WHITE,
                },
            ],
        },
        center: [0.5, 0.5],
        start_radius: 0.0,
        end_radius: radius,
    };
    assert!(to_tileink_brush(&radial(1.0), 0.0, 0.0, 0.0, 0.0).is_err());
    assert!(to_tileink_brush(&radial(f32::MAX), 0.0, 0.0, 2.0, 2.0).is_err());
    assert!(to_tileink_brush(&radial(1.0), 0.0, 0.0, 0.25, 0.5).is_ok());
}
