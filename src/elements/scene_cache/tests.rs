use super::*;
use crate::rendering::backend::{Brush, PaintColor, Radius, kurbo::Rect};

#[test]
fn canvas_extents_preserve_empty_geometry_and_reject_invalid_authored_sizes() {
    assert_eq!(canvas_size(0.0, 0.0).unwrap(), (0, 0));
    assert_eq!(canvas_size(0.0, 1.25).unwrap(), (0, 2));
    assert_eq!(canvas_size(2.25, 0.0).unwrap(), (3, 0));
    for invalid in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -0.1,
        u32::MAX as f32,
    ] {
        assert!(canvas_size(invalid, 1.0).is_err());
        assert!(canvas_size(1.0, invalid).is_err());
    }
    let largest = f32::from_bits((u32::MAX as f32).to_bits() - 1);
    assert_eq!(canvas_size(largest, 1.0).unwrap(), (4_294_967_040, 1));
}

#[test]
fn invalid_extent_never_calls_the_painter_or_replaces_the_last_valid_leaf() {
    let mut cache = CachedScene::new(1.0);
    cache.rebuild(12.0, 8.0, 1.0, push_test_draw).unwrap();
    let valid = cache.scene.clone().unwrap();
    for invalid in [f32::NAN, -0.1, u32::MAX as f32] {
        assert!(
            cache
                .rebuild(invalid, 8.0, 1.0, |_| panic!(
                    "invalid extent reached painter"
                ))
                .is_err()
        );
        assert!(
            cache
                .rebuild_with_size(12.0, invalid, 1.0, |_| panic!(
                    "invalid extent reached fallible painter"
                ))
                .is_err()
        );
        assert!(Rc::ptr_eq(&valid, cache.scene.as_ref().unwrap()));
        assert_eq!(valid.logical_size(), (12.0, 8.0));
    }
}

#[test]
fn prepared_cache_distinguishes_empty_content_from_missing_or_stale_recording() {
    let mut cache = CachedScene::new(1.0);
    assert!(cache.prepared(1.0).is_err());
    cache.rebuild(0.0, 0.0, 1.0, |_| {}).unwrap();
    assert!(cache.prepared(1.0).unwrap().scene.is_none());
    assert_eq!(cache.scratch.as_ref().unwrap().logical_size(), (0.0, 0.0));
    assert!(cache.prepared(2.0).is_err());
    cache.set_pixel_geometry(tileink::PixelGrid::new(1.0), (2.0, 2.0));
    assert!(cache.prepared(1.0).is_err());
    cache.rebuild(2.0, 2.0, 1.0, push_test_draw).unwrap();
    assert!(cache.prepared(1.0).unwrap().scene.is_some());
}

#[test]
fn changing_pixel_grid_invalidates_geometry_but_equal_grid_keeps_the_cached_canvas() {
    let mut cache = CachedScene::new(2.0);
    cache.rebuild(24.3, 24.7, 2.0, push_test_draw).unwrap();
    let exact = cache.scene.clone();
    cache.set_pixel_geometry(None, (24.3, 24.7));
    assert!(cache.is_ready_for(2.0));
    assert!(Rc::ptr_eq(
        exact.as_ref().unwrap(),
        cache.scene.as_ref().unwrap()
    ));
    cache.set_pixel_geometry(tileink::PixelGrid::new(2.0), (24.5, 24.5));
    assert!(!cache.is_ready_for(2.0));
    cache.rebuild(24.3, 24.7, 2.0, push_test_draw).unwrap();
    cache.set_pixel_geometry(tileink::PixelGrid::new(2.0), (24.5, 24.5));
    assert!(cache.is_ready_for(2.0));
    cache.set_pixel_geometry(tileink::PixelGrid::new(2.5), (24.4, 24.8));
    assert!(!cache.is_ready_for(2.0));
    cache.rebuild(24.3, 24.7, 2.0, push_test_draw).unwrap();
    cache.set_pixel_geometry(None, (24.3, 24.7));
    assert!(!cache.is_ready_for(2.0));
}

fn push_test_draw(scene: &mut Canvas) {
    scene.push_rect(
        Rect::new(0.0, 0.0, 1.0, 1.0),
        Radius::all(0.0),
        Brush::Solid(PaintColor::BLACK),
    );
}

#[test]
fn successful_rebuild_replaces_scene_and_scale_atomically() {
    let mut cache = CachedScene::new(1.0);
    cache
        .rebuild_with_size(12.0, 8.0, 1.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("build cached scene");
    assert!(cache.is_ready_for(1.0));
    let first = cache.scene.clone().expect("cached scene exists");

    cache
        .rebuild_with_size(12.0, 8.0, 2.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("rebuild cached scene");
    assert!(cache.is_ready_for(2.0));
    assert!(!Rc::ptr_eq(
        &first,
        cache.scene.as_ref().expect("replacement scene exists")
    ));
}

#[test]
fn failed_rebuild_preserves_the_last_valid_scene_and_scale() {
    let mut cache = CachedScene::new(1.0);
    cache
        .rebuild_with_size(12.0, 8.0, 1.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("initial cached scene");
    let scene = cache.scene.clone().expect("cached scene exists");

    let result = cache.rebuild_with_size(20.0, 10.0, 2.0, |_| {
        Err(anyhow::anyhow!("cached recording rejected").into())
    });
    assert!(result.is_err());
    assert!(cache.is_ready_for(1.0));
    assert!(Rc::ptr_eq(
        &scene,
        cache.scene.as_ref().expect("old scene remains valid")
    ));
}

#[test]
fn empty_rebuild_keeps_the_cache_ready_without_a_retained_leaf() {
    let mut cache = CachedScene::new(1.0);

    cache
        .rebuild_with_size(12.0, 8.0, 1.0, |_| Ok(()))
        .expect("empty scene is valid");

    assert!(cache.is_ready_for(1.0));
    assert!(cache.scene.is_none());
}

#[test]
fn successful_rebuild_reuses_the_recovered_canvas_allocation() {
    let mut cache = CachedScene::new(1.0);
    cache
        .rebuild_with_size(12.0, 8.0, 1.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("initial cached scene");
    cache
        .rebuild_with_size(20.0, 10.0, 1.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("replacement cached scene");
    let recovered_draw = cache
        .scratch
        .as_ref()
        .expect("old allocation is reusable")
        .draw_id_at(0)
        .expect("recovered draw");

    cache
        .rebuild_with_size(24.0, 14.0, 1.0, |scene| {
            push_test_draw(scene);
            Ok(())
        })
        .expect("rebuild from reusable allocation");

    assert!(
        cache
            .scene
            .as_ref()
            .expect("rebuilt scene")
            .draw_brush(recovered_draw)
            .is_none(),
        "resetting the recovered canvas must invalidate its previous draw generation"
    );
}

#[test]
fn failed_rebuild_keeps_its_builder_allocation_for_retry() {
    let mut cache = CachedScene::new(1.0);
    for width in [12.0, 20.0] {
        cache
            .rebuild_with_size(width, 8.0, 1.0, |scene| {
                push_test_draw(scene);
                Ok(())
            })
            .expect("prime cached scene and scratch");
    }
    let valid = cache.scene.clone().expect("valid cached scene");
    let scratch_draw = cache
        .scratch
        .as_ref()
        .expect("reusable allocation")
        .draw_id_at(0)
        .expect("scratch draw");

    let result = cache.rebuild_with_size(24.0, 10.0, 2.0, |scene| {
        push_test_draw(scene);
        Err(anyhow::anyhow!("cached recording rejected").into())
    });

    assert!(result.is_err());
    assert!(cache.is_ready_for(1.0));
    assert!(Rc::ptr_eq(
        &valid,
        cache.scene.as_ref().expect("old scene remains valid")
    ));
    assert!(
        cache
            .scratch
            .as_ref()
            .expect("failed builder is reusable")
            .draw_brush(scratch_draw)
            .is_none(),
        "the failed builder must remain reset for the next retry"
    );
}

#[test]
fn infallible_rebuild_resets_a_unique_scene_in_place() {
    let mut cache = CachedScene::new(1.0);
    cache.rebuild(12.0, 8.0, 1.0, push_test_draw).unwrap();
    let address = Rc::as_ptr(cache.scene.as_ref().expect("initial scene"));
    let old_draw = cache
        .scene
        .as_ref()
        .and_then(|scene| scene.draw_id_at(0))
        .expect("initial draw");

    cache.rebuild(20.0, 10.0, 2.0, push_test_draw).unwrap();

    let scene = cache.scene.as_ref().expect("rebuilt scene");
    assert_eq!(Rc::as_ptr(scene), address);
    assert_eq!(scene.logical_size(), (20.0, 10.0));
    assert_eq!(scene.scale_factor(), 2.0);
    assert!(scene.draw_brush(old_draw).is_none());
}

#[test]
fn infallible_rebuild_replaces_a_scene_shared_with_the_retained_graph() {
    let mut cache = CachedScene::new(1.0);
    cache.rebuild(12.0, 8.0, 1.0, push_test_draw).unwrap();
    let retained = cache.scene.clone().expect("retained graph reference");

    cache.rebuild(20.0, 10.0, 1.0, push_test_draw).unwrap();

    assert!(!Rc::ptr_eq(
        &retained,
        cache.scene.as_ref().expect("replacement scene")
    ));
    assert_eq!(retained.logical_size(), (12.0, 8.0));
    assert_eq!(retained.draw_count(), 1);
}

#[test]
fn empty_infallible_rebuild_recycles_the_unique_scene() {
    let mut cache = CachedScene::new(1.0);
    cache.rebuild(12.0, 8.0, 1.0, push_test_draw).unwrap();

    cache.rebuild(20.0, 10.0, 1.0, |_| {}).unwrap();

    assert!(cache.is_ready_for(1.0));
    assert!(cache.scene.is_none());
    let scratch = cache.scratch.as_ref().expect("empty scene is reusable");
    assert_eq!(scratch.logical_size(), (20.0, 10.0));
    assert_eq!(scratch.draw_count(), 0);
}
