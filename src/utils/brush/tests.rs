use crate::rendering::image_registry::ImageRegistry;
#[derive(Default)]
struct Registry {
    images: std::collections::HashMap<tileink::ImageKey, std::rc::Rc<tileink::Image>>,
    insertions: usize,
}
impl ImageRegistry for Registry {
    fn contains_image(&self, key: tileink::ImageKey) -> bool {
        self.images.contains_key(&key)
    }
    fn insert_image(&mut self, key: tileink::ImageKey, image: std::rc::Rc<tileink::Image>) -> bool {
        self.insertions += 1;
        self.images.insert(key, image).is_none()
    }
}
#[test]
fn image_registration_is_independent_per_destination_and_reuses_decoded_pixels() {
    let image = super::ImageBrush::new("decoded-in-memory.png");
    let pixels = std::rc::Rc::new(tileink::Image::from_rgba8(1, 1, vec![1, 2, 3, 255]));
    image.image.set(Ok(pixels.clone())).unwrap();
    let key = image.key();
    let brush = super::Brush::Image(image);
    let mut window = Registry::default();
    let mut capture = Registry::default();
    super::sync_image_brush(&mut window, &brush).unwrap();
    super::sync_image_brush(&mut window, &brush).unwrap();
    super::sync_image_brush(&mut capture, &brush).unwrap();
    assert_eq!(window.insertions, 1);
    assert_eq!(capture.insertions, 1);
    assert!(std::rc::Rc::ptr_eq(&window.images[&key], &pixels));
    assert!(std::rc::Rc::ptr_eq(&capture.images[&key], &pixels));
}

use super::*;
use crate::utils::gradient::ColorStop as GradientColorStop;
use crate::{
    ids::ElementId,
    utils::{flags::flag::Flag, state::handle_arg},
    var::{Derived, StateCell, Variable},
};
use std::{cell::Cell, rc::Rc};

#[test]
fn derive_solid_cell_follows_state_cell() {
    let cell = StateCell::new(Color::rgb(10, 20, 30));
    let brush = derive_solid_cell(&cell);
    assert_eq!(
        brush_solid_color(&brush.get()),
        Some(Color::rgb(10, 20, 30))
    );
    cell.set(Color::rgb(255, 0, 0));
    assert_eq!(brush_solid_color(&brush.get()), Some(Color::rgb(255, 0, 0)));
}

#[test]
fn bind_cell_on_existing_derived_follows_state_cell() {
    let cell = StateCell::new(Color::rgb(1, 2, 3));
    let brush = Derived::new(Brush::Solid(Color::BLACK));
    brush.clear_bindings();
    brush.bind_cell(&cell, Brush::Solid);
    assert_eq!(brush_solid_color(&brush.get()), Some(Color::rgb(1, 2, 3)));
    cell.set(Color::rgb(4, 5, 6));
    assert_eq!(brush_solid_color(&brush.get()), Some(Color::rgb(4, 5, 6)));
}

#[test]
fn brush_interpolation_preserves_compatible_gradient_topology() {
    let gradient = |start, end| Brush::Linear {
        stops: GradientStops {
            stops: vec![
                crate::utils::gradient::ColorStop {
                    position: 0.0,
                    color: start,
                },
                crate::utils::gradient::ColorStop {
                    position: 1.0,
                    color: end,
                },
            ],
        },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    };
    let start = gradient(Color::BLACK, Color::rgb(100, 0, 0));
    let end = gradient(Color::rgb(200, 0, 0), Color::WHITE);

    let Brush::Linear { stops, p0, p1 } = start.interpolate(&end, 0.5).unwrap() else {
        panic!("compatible linear gradients must remain linear");
    };
    assert_eq!(p0, [0.0, 0.0]);
    assert_eq!(p1, [1.0, 0.0]);
    assert_eq!(stops.stops[0].color, Color::rgb(100, 0, 0));
    assert_eq!(
        stops.stops[1].color,
        Color::rgb(100, 0, 0)
            .interpolate(Color::WHITE, 0.5)
            .unwrap()
    );
}

#[test]
fn incompatible_brush_topologies_are_rejected_before_interpolation() {
    let solid = Brush::Solid(Color::BLACK);
    let corners = Brush::FourCorner {
        top_left: Color::WHITE,
        top_right: Color::WHITE,
        bottom_right: Color::WHITE,
        bottom_left: Color::WHITE,
    };
    assert!(!solid.can_interpolate(&corners));

    let gradient = |middle| Brush::Linear {
        stops: GradientStops {
            stops: vec![
                crate::utils::gradient::ColorStop {
                    position: 0.0,
                    color: Color::BLACK,
                },
                crate::utils::gradient::ColorStop {
                    position: middle,
                    color: Color::WHITE,
                },
            ],
        },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    };
    assert!(!gradient(1.0).can_interpolate(&gradient(0.5)));
}

// Regression: a custom easing function can return NaN; paint interpolation must not publish
// non-finite geometry or color math into the renderer.
#[test]
fn brush_interpolation_rejects_non_finite_progress() {
    for progress in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            Brush::Solid(Color::BLACK).interpolate(&Brush::Solid(Color::WHITE), progress),
            Err(BrushInterpolationError::InvalidProgress)
        );
    }
}

#[test]
fn brush_sampling_preserves_finite_convex_geometry_and_rejects_collapsed_gradients() {
    let linear = |p0, p1| Brush::Linear {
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
        p0: [p0, 0.0],
        p1: [p1, 0.0],
    };
    let Brush::Linear { p0, .. } = linear(-f32::MAX, 0.0)
        .interpolate(&linear(f32::MAX, 0.0), 0.25)
        .unwrap()
    else {
        panic!("linear gradient changed kind");
    };
    assert_eq!(p0[0], -f32::MAX * 0.5);
    assert_eq!(
        linear(0.0, 1.0).interpolate(&linear(1.0, 0.0), 0.5),
        Err(BrushInterpolationError::InvalidSample)
    );
}

#[test]
fn valid_incompatible_brush_transitions_are_discrete_but_invalid_values_are_errors() {
    let start = Brush::Solid(Color::BLACK);
    let end = Brush::FourCorner {
        top_left: Color::WHITE,
        top_right: Color::WHITE,
        bottom_left: Color::WHITE,
        bottom_right: Color::WHITE,
    };
    assert_eq!(
        start.interpolate(&end, 0.5),
        Err(BrushInterpolationError::IncompatibleTopology)
    );
    assert_eq!(start.transition_to(&end, 0.5).unwrap(), start);
    assert_eq!(start.transition_to(&end, 1.0).unwrap(), end);
    let invalid = Brush::image_path("");
    assert_eq!(
        start.transition_to(&invalid, 1.0),
        Err(BrushInterpolationError::InvalidEnd)
    );
}

// Regression: nearby-but-distinct stop offsets used to be treated as one topology. The
// interpolated Brush retained the start offsets and then jumped to the end offsets on the
// final frame.
#[test]
fn brush_interpolation_requires_exact_gradient_stop_positions() {
    let gradient = |middle| Brush::Linear {
        stops: GradientStops {
            stops: vec![
                crate::utils::gradient::ColorStop {
                    position: 0.0,
                    color: Color::BLACK,
                },
                crate::utils::gradient::ColorStop {
                    position: middle,
                    color: Color::RED,
                },
                crate::utils::gradient::ColorStop {
                    position: 1.0,
                    color: Color::WHITE,
                },
            ],
        },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    };
    let adjacent = f32::from_bits(0.5_f32.to_bits() + 1);

    assert!(!gradient(0.5).can_interpolate(&gradient(adjacent)));
}

#[test]
fn image_brush_reuses_one_key_and_preserves_sampling_options() {
    let first = ImageBrush::with_options("assets/texture.png", Extend::Repeat, Sampling::Nearest);
    let clone = first.clone();
    let reconstructed =
        ImageBrush::with_options("assets/texture.png", Extend::Repeat, Sampling::Nearest);

    assert_eq!(first.key(), clone.key());
    assert_eq!(first.key(), reconstructed.key());
    assert_eq!(first.extend(), Extend::Repeat);
    assert_eq!(first.sampling(), Sampling::Nearest);
    assert_eq!(first, reconstructed);
    assert_ne!(
        first,
        ImageBrush::with_options("assets/texture.png", Extend::Reflect, Sampling::Bilinear,)
    );
}

#[test]
fn image_brush_rejects_an_empty_or_nul_path_before_rendering() {
    assert!(!Brush::image_path(" ").is_well_formed());
    assert!(!Brush::image_path("assets/\0texture.png").is_well_formed());
}

#[test]
fn color_cell_brush_argument_keeps_derived_mapping_alive() {
    let color = StateCell::new(Color::rgb(1, 2, 3));
    let mut property = Variable::from(Brush::Solid(Color::BLACK));
    let dirty = Rc::new(Cell::new(Flag::from(0)));
    let redraw = Rc::new(Cell::new(false));
    let paint_dirty = Flag::new(7);

    handle_arg(
        ElementId::new(42),
        &mut property,
        dirty.clone(),
        redraw.clone(),
        paint_dirty,
        &color,
    );
    dirty.set(Flag::from(0));
    redraw.set(false);
    color.set(Color::rgb(9, 8, 7));

    assert_eq!(
        brush_solid_color(&property.get()),
        Some(Color::rgb(9, 8, 7))
    );
    assert!(dirty.get().contains(paint_dirty));
    assert!(redraw.get());
}

#[test]
fn memory_image_brushes_validate_dimensions_and_share_a_stable_identity() {
    let image = ImageBrush::from_rgba8(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    assert!(image.path().is_none());
    let shared = image.clone();
    assert_eq!(image, shared);
    assert!(std::rc::Rc::ptr_eq(
        &image.image().unwrap(),
        &shared.image().unwrap()
    ));
    assert!(Brush::Image(image).is_well_formed());
    assert!(ImageBrush::from_rgba8(0, 1, vec![]).is_err());
    assert!(ImageBrush::from_rgba8(1, 1, vec![0; 3]).is_err());
    assert!(ImageBrush::from_rgba8(u32::MAX, u32::MAX, vec![]).is_err());
}

#[test]
fn portable_icon_paints_preserve_memory_pixels_and_alpha() {
    let brush = Brush::Image(ImageBrush::from_rgba8(1, 1, vec![200, 100, 50, 128]).unwrap());
    let portable = crate::elements::brush_to_icon_brush(&brush);
    let crate::elements::IconBrush::Pixels {
        width,
        height,
        pixels,
    } = portable
    else {
        panic!("expected pixels");
    };
    assert_eq!((width, height), (1, 1));
    let image = ImageBrush::from_premultiplied_rgba8(width, height, pixels).unwrap();
    let Brush::Image(original) = brush else {
        unreachable!();
    };
    assert_eq!(
        original.memory_pixels().unwrap().pixels,
        image.memory_pixels().unwrap().pixels
    );
}

#[test]
fn replacing_memory_pixels_keeps_one_renderer_slot_without_reusing_the_old_paint() {
    let old = ImageBrush::from_rgba8(1, 1, vec![1, 2, 3, 255]).unwrap();
    let new = old.replacing_rgba8(1, 1, vec![4, 5, 6, 255]).unwrap();
    assert_eq!(old.key(), new.key());
    assert_ne!(old, new);
    let mut renderer = Registry::default();
    sync_image_brush(&mut renderer, &Brush::Image(old.clone())).unwrap();
    sync_image_brush(&mut renderer, &Brush::Image(new.clone())).unwrap();
    assert_eq!(renderer.images.len(), 1);
    assert!(std::rc::Rc::ptr_eq(
        &renderer.images[&new.key()],
        &new.memory_pixels().unwrap()
    ));
    assert_eq!(
        old.memory_pixels().unwrap().rgba8_bytes(),
        vec![1, 2, 3, 255]
    );
    assert_eq!(
        new.memory_pixels().unwrap().rgba8_bytes(),
        vec![4, 5, 6, 255]
    );
    assert!(
        ImageBrush::new("file.png")
            .replacing_rgba8(1, 1, vec![0; 4])
            .is_err()
    );
}

#[test]
fn checked_image_dimensions_share_the_exact_decoded_pixels_used_for_paint() {
    let brush = ImageBrush::from_rgba8(2, 3, vec![255; 24]).unwrap();
    let shared = brush.clone();
    let before = brush.image().unwrap();
    assert_eq!(brush.dimensions().unwrap(), (2, 3));
    assert_eq!(shared.dimensions().unwrap(), (2, 3));
    assert!(Rc::ptr_eq(&before, &shared.image().unwrap()));
    let invalid = ImageBrush::new("invalid-avatar.png");
    let shared_invalid = invalid.clone();
    invalid
        .image
        .set(Err("invalid image data".to_owned()))
        .unwrap();
    let error = invalid.dimensions().unwrap_err().to_string();
    assert!(error.contains("invalid-avatar.png"));
    assert!(error.contains("invalid image data"));
    assert_eq!(shared_invalid.dimensions().unwrap_err().to_string(), error);
}
