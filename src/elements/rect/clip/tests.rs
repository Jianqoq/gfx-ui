use super::*;
use crate::{build::Widget, elements::rect::BorderRadius, testing::with_build_context};

#[test]
fn positioning_clip_paint_tracks_the_owner_grid_and_preserves_exact_hit_geometry() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.pixel_snap(true).clip_positioned_overflow(true);
        let id = rect.id();
        let base = rect.get_base_mut();
        base.global_x = 25.125;
        base.global_y = 159.5;
        base.set_size(236.75, 46.375);
        rect.prepare_positioning_mask().unwrap();
        let mask = rect
            .get_base()
            .child_positioning_clips
            .as_ref()
            .unwrap()
            .mask
            .clone();
        let exact = mask.paint().revision;

        let fitted = rect.get_base().layout_pixel_plan(id, true).unwrap();
        rect.update_positioning_paint(fitted, fitted.transform)
            .unwrap();
        let revision = {
            let paint = mask.paint();
            let Some(RetainedLayerDescriptor::ClipSdf {
                sdf: Sdf::Rect(sdf),
                transform,
            }) = paint.descriptor.as_ref()
            else {
                panic!("rectangle must retain a fitted overflow mask");
            };
            assert_eq!(*transform, Affine::translate((25., 160.)));
            assert_eq!(sdf.end, Point::new(237., 46.));
            assert_ne!(paint.revision, exact);
            paint.revision
        };
        assert!(!mask.region.region.contains_point(25.0625, 180.));
        assert!(mask.region.region.contains_point(25.25, 180.));
        rect.update_positioning_paint(fitted, fitted.transform)
            .unwrap();
        assert_eq!(mask.paint().revision, revision);

        let gated = rect.get_base().layout_pixel_plan(id, false).unwrap();
        rect.update_positioning_paint(gated, gated.transform)
            .unwrap();
        let paint = mask.paint();
        assert_ne!(paint.revision, revision);
        let Some(RetainedLayerDescriptor::ClipSdf { transform, .. }) = paint.descriptor.as_ref()
        else {
            panic!("an opted-out paint must restore the exact mask");
        };
        assert_eq!(*transform, Affine::translate((25.125, 159.5)));
    });
}

#[test]
fn outline_shares_asymmetric_inset_and_rotated_geometry_for_hit_and_paint() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.border_radius(BorderRadius::all(20.0));
        let outline = rect
            .clip_outline(
                (100.0, 75.0),
                BorderWidths {
                    left: 4.0,
                    top: 6.0,
                    right: 8.0,
                    bottom: 10.0,
                },
                false,
            )
            .unwrap();
        let transform = Affine::translate((140.0, 200.0)) * Affine::rotate(0.2);
        let hit = outline.hit_region(transform, true);
        let RetainedLayerDescriptor::ClipSdf {
            sdf: Sdf::Rect(sdf),
            transform: mask_transform,
        } = outline.layer(transform)
        else {
            panic!("nonprojected circular corners use the SDF mask");
        };
        assert_eq!(mask_transform, hit.region.transform);
        assert_eq!(sdf.start, Point::new(4.0, 6.0));
        assert_eq!(sdf.end, Point::new(92.0, 65.0));

        for (x, y, inside) in [
            (4.5, 6.5, false),
            (24.0, 6.5, true),
            (50.0, 40.0, true),
            (92.5, 40.0, false),
        ] {
            let point = transform * Point::new(x, y);
            assert_eq!(
                hit.region.contains_point(point.x as f32, point.y as f32),
                inside
            );
        }
        assert!(
            !outline
                .hit_region(transform, false)
                .region
                .contains_point(200.0, 245.0)
        );
    });
}
