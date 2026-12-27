use peniko::Color;

use super::*;

fn leaf(color: Color) -> Rc<Canvas> {
    let mut canvas = Canvas::new(16, 16, 1.0);
    canvas.push_rect(
        peniko::kurbo::Rect::new(0.0, 0.0, 16.0, 16.0),
        tileink::Radius::ZERO,
        color,
    );
    Rc::new(canvas)
}

fn frame(leaves: Vec<(RetainedNodeId, Rc<Canvas>)>) -> RetainedFrameDescription {
    let order = leaves.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let ids = order.iter().copied().collect();
    RetainedFrameDescription {
        surface: CanvasSurface::from_logical((64, 64), 1.0).unwrap(),
        storage: RetainedFrameStorage {
            scenes: leaves
                .into_iter()
                .map(|(id, canvas)| FrameScene {
                    id,
                    canvas,
                    transform: Affine::IDENTITY,
                    translation_damage: None,
                })
                .collect(),
            ids,
            root_order: order,
            ..Default::default()
        },
    }
}

#[test]
fn unchanged_frame_does_not_advance_scene_version() {
    let id = RetainedNodeId::new(1, 1);
    let canvas = leaf(Color::WHITE);
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    scene.apply(frame(vec![(id, canvas.clone())])).unwrap();
    let version = scene.scene().version();
    scene.apply(frame(vec![(id, canvas)])).unwrap();
    assert_eq!(scene.scene().version(), version);
}

#[test]
fn retained_scene_reconciles_after_skipped_resize_frames() {
    let first = RetainedNodeId::new(2, 1);
    let replacement = RetainedNodeId::new(3, 1);
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    let mut initial = scene.begin_frame(CanvasSurface::from_logical((64, 64), 1.0).unwrap());
    let mut initial_direct = Canvas::new(64, 64, 1.0);
    initial
        .append_cached(
            &mut initial_direct,
            first,
            &leaf(Color::WHITE),
            Affine::IDENTITY,
        )
        .unwrap();
    scene
        .apply(initial.finish(initial_direct).unwrap())
        .unwrap();

    // Resize transition frames are rendered immediately and intentionally do not touch this
    // graph. The next stable traversal must still reconcile the final size and full hierarchy.
    let replacement_canvas = leaf(Color::BLACK);
    let replacement_transform = Affine::translate((24.0, 12.0));
    let mut stable = scene.begin_frame(CanvasSurface::from_logical((96, 48), 1.0).unwrap());
    let mut stable_direct = Canvas::new(96, 48, 1.0);
    stable
        .append_cached(
            &mut stable_direct,
            replacement,
            &replacement_canvas,
            replacement_transform,
        )
        .unwrap();
    scene.apply(stable.finish(stable_direct).unwrap()).unwrap();

    assert_eq!(scene.surface.logical_size(), (96.0, 48.0));
    assert_eq!(scene.root_order, vec![replacement]);
    assert!(!scene.scenes.contains_key(&first));
    let committed = &scene.scenes[&replacement];
    assert!(Rc::ptr_eq(&committed.canvas, &replacement_canvas));
    assert_eq!(committed.transform, replacement_transform);
}

#[test]
fn bounded_scene_scale_falls_back_then_reenters_translation_path() {
    let id = RetainedNodeId::new(88, 1);
    let canvas = leaf(Color::WHITE);
    let damage = Rect::new(0.0, 0.0, 64.0, 64.0);
    let description = |transform| RetainedFrameDescription {
        surface: CanvasSurface::from_logical((64, 64), 1.0).unwrap(),
        storage: RetainedFrameStorage {
            scenes: vec![FrameScene {
                id,
                canvas: canvas.clone(),
                transform,
                translation_damage: Some(damage),
            }],
            ids: [id].into_iter().collect(),
            root_order: vec![id],
            ..Default::default()
        },
    };
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    scene.apply(description(Affine::IDENTITY)).unwrap();

    // A linear change must use Tileink's ordinary transform path for this frame.
    scene.apply(description(Affine::scale(2.0))).unwrap();
    // Once the linear coefficients are stable, pure translation may re-enter the bounded path.
    scene
        .apply(description(
            Affine::translate((8.0, 4.0)) * Affine::scale(2.0),
        ))
        .unwrap();
}

#[test]
fn committed_frame_storage_is_reused_by_the_next_frame() {
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    let mut recorder = scene.begin_frame(CanvasSurface::from_logical((64, 64), 1.0).unwrap());
    let mut direct = Canvas::new(64, 64, 1.0);
    let canvas = leaf(Color::WHITE);
    for owner in 1..=64 {
        recorder
            .append_cached(
                &mut direct,
                RetainedNodeId::new(owner, 1),
                &canvas,
                Affine::IDENTITY,
            )
            .unwrap();
    }
    let scene_capacity = recorder.storage.scenes.capacity();
    let order_capacity = recorder.storage.root_order.capacity();
    let id_capacity = recorder.storage.ids.capacity();
    scene.apply(recorder.finish(direct).unwrap()).unwrap();

    let mut recorder = scene.begin_frame(CanvasSurface::from_logical((64, 64), 1.0).unwrap());
    assert!(recorder.storage.scenes.capacity() >= scene_capacity);
    assert!(recorder.storage.ids.capacity() >= id_capacity);

    let mut direct = Canvas::new(64, 64, 1.0);
    for owner in 1..=64 {
        recorder
            .append_cached(
                &mut direct,
                RetainedNodeId::new(owner, 1),
                &canvas,
                Affine::IDENTITY,
            )
            .unwrap();
    }
    scene.apply(recorder.finish(direct).unwrap()).unwrap();
    let recorder = scene.begin_frame(CanvasSurface::from_logical((64, 64), 1.0).unwrap());
    assert!(recorder.storage.root_order.capacity() >= order_capacity);
}

#[test]
fn unchanged_nodes_are_omitted_from_the_transaction_payload() {
    let id = RetainedNodeId::new(1, 1);
    let canvas = leaf(Color::WHITE);
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();

    let record = |scene: &mut RetainedUiScene, position| {
        let mut recorder = scene.begin_frame(CanvasSurface::from_logical((64, 64), 1.0).unwrap());
        let mut direct = Canvas::new(64, 64, 1.0);
        recorder
            .append_cached(&mut direct, id, &canvas, position)
            .unwrap();
        (
            recorder.storage.scenes.len(),
            recorder.finish(direct).unwrap(),
        )
    };

    let (changes, frame) = record(&mut scene, Affine::IDENTITY);
    assert_eq!(changes, 1);
    scene.apply(frame).unwrap();
    let version = scene.scene().version();

    let (changes, frame) = record(&mut scene, Affine::IDENTITY);
    assert_eq!(changes, 0);
    scene.apply(frame).unwrap();
    assert_eq!(scene.scene().version(), version);

    let (changes, frame) = record(&mut scene, Affine::translate((1.0, 0.0)));
    assert_eq!(changes, 1);
    scene.apply(frame).unwrap();
    let moved_version = scene.scene().version();
    assert_eq!(moved_version.get(), version.get() + 1);

    let transform = Affine::translate((16.0, 12.0)) * Affine::rotate(0.4);
    let (changes, frame) = record(&mut scene, transform);
    assert_eq!(changes, 1);
    scene.apply(frame).unwrap();
    assert_eq!(scene.scene().version().get(), moved_version.get() + 1);
}

#[test]
fn replacement_removal_and_reorder_each_commit_incrementally() {
    let a = RetainedNodeId::new(1, 1);
    let b = RetainedNodeId::new(2, 1);
    let first = leaf(Color::WHITE);
    let second = leaf(Color::BLACK);
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    scene
        .apply(frame(vec![(a, first.clone()), (b, first.clone())]))
        .unwrap();
    let initial = scene.scene().version().get();
    scene.apply(frame(vec![(b, second), (a, first)])).unwrap();
    assert_eq!(scene.scene().version().get(), initial + 1);
    assert_eq!(scene.root_order, vec![b, a]);
    scene.apply(frame(vec![(a, leaf(Color::WHITE))])).unwrap();
    assert_eq!(scene.root_order, vec![a]);
}

#[test]
fn duplicate_frame_identity_is_rejected_before_commit() {
    let id = RetainedNodeId::new(1, 1);
    let mut recorder = RetainedFrameRecorder::new((64, 64), 1.0);
    let mut direct = Canvas::new(64, 64, 1.0);
    let white = leaf(Color::WHITE);
    let black = leaf(Color::BLACK);
    recorder
        .append_cached(&mut direct, id, &white, Affine::IDENTITY)
        .unwrap();
    assert!(
        recorder
            .append_cached(&mut direct, id, &black, Affine::IDENTITY)
            .is_err()
    );
}

#[test]
fn sparse_reorder_moves_transform_only_the_mismatched_window() {
    let ids = (0..6)
        .map(|id| RetainedNodeId::new(id, 1))
        .collect::<Vec<_>>();
    for desired in [
        vec![ids[1], ids[0], ids[2], ids[3], ids[4], ids[5]],
        vec![ids[0], ids[3], ids[1], ids[2], ids[4], ids[5]],
        vec![ids[5], ids[0], ids[1], ids[2], ids[3], ids[4]],
        vec![ids[0], ids[1], ids[2], ids[3], ids[5], ids[4]],
    ] {
        let mut actual = ids.clone();
        for (id, before) in reorder_moves(&actual, &desired) {
            let old = actual.iter().position(|current| *current == id).unwrap();
            actual.remove(old);
            let new = actual
                .iter()
                .position(|current| *current == before)
                .unwrap();
            actual.insert(new, id);
        }
        assert_eq!(actual, desired);
    }
}

#[test]
fn scale_change_replaces_old_scale_leaves_atomically() {
    let id = RetainedNodeId::new(1, 1);
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((64, 64), 1.0).unwrap()).unwrap();
    scene.apply(frame(vec![(id, leaf(Color::WHITE))])).unwrap();
    let mut scaled = Canvas::new(16, 16, 2.0);
    scaled.push_rect(
        peniko::kurbo::Rect::new(0.0, 0.0, 16.0, 16.0),
        tileink::Radius::ZERO,
        Color::BLACK,
    );
    scene
        .apply(RetainedFrameDescription {
            surface: CanvasSurface::from_logical((64, 64), 2.0).unwrap(),
            storage: RetainedFrameStorage {
                scenes: vec![FrameScene {
                    id,
                    canvas: Rc::new(scaled),
                    transform: Affine::IDENTITY,
                    translation_damage: None,
                }],
                ids: [id].into_iter().collect(),
                root_order: vec![id],
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(scene.scene().scale_factor(), 2.0);
    assert_eq!(scene.root_order, vec![id]);
}

#[test]
fn replacing_layer_reparents_surviving_child_before_removing_subtree() {
    let old_layer = RetainedNodeId::new(30, 2);
    let new_layer = RetainedNodeId::new(32, 2);
    let child = RetainedNodeId::new(31, 1);
    let child_canvas = leaf(Color::WHITE);
    let descriptor = || RetainedLayerDescriptor::ClipSdf {
        sdf: tileink::Sdf::Rect(tileink::SdfRect {
            start: peniko::kurbo::Point::new(0.0, 0.0),
            end: peniko::kurbo::Point::new(8.0, 16.0),
            radius: tileink::Radius::ZERO,
        }),
        transform: Affine::IDENTITY,
    };
    let mut scene =
        RetainedUiScene::new(CanvasSurface::from_logical((16, 16), 1.0).unwrap()).unwrap();

    let mut initial = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    initial
        .begin_layer(&mut direct, old_layer, 1, descriptor())
        .unwrap();
    initial
        .append_cached(&mut direct, child, &child_canvas, Affine::IDENTITY)
        .unwrap();
    initial.end_layer(&mut direct, old_layer).unwrap();
    scene.apply(initial.finish(direct).unwrap()).unwrap();

    let mut moved = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    moved
        .begin_layer(&mut direct, new_layer, 1, descriptor())
        .unwrap();
    moved
        .append_cached(
            &mut direct,
            child,
            &child_canvas,
            Affine::translate((8.0, 0.0)),
        )
        .unwrap();
    moved.end_layer(&mut direct, new_layer).unwrap();
    scene.apply(moved.finish(direct).unwrap()).unwrap();

    assert_eq!(scene.root_order, vec![new_layer]);
    assert_eq!(scene.non_root_parents[&child], new_layer);
    assert!(!scene.layers.contains_key(&old_layer));
    assert!(scene.layers.contains_key(&new_layer));
    assert_eq!(
        scene.scenes[&child].transform,
        Affine::translate((8.0, 0.0))
    );
}

#[test]
fn positioning_clip_runs_share_masks_without_reordering_direct_or_effect_paint() {
    use peniko::kurbo::Shape;
    let mut direct = Canvas::new(64, 64, 1.0);
    let mut recorder = RetainedFrameRecorder::new((64, 64), 1.0);
    let descriptor = RetainedLayerDescriptor::ClipPath {
        path: Rect::new(0.0, 0.0, 28.0, 28.0).to_path(0.1),
        transform: Affine::IDENTITY,
        rule: tileink::FillRule::NonZero,
        tolerance: 0.1,
    };
    let draw = leaf(Color::WHITE);
    let first = RetainedNodeId::new(18, 1);
    let second = RetainedNodeId::new(19, 1);
    let third = RetainedNodeId::new(20, 1);
    let effect = RetainedNodeId::new(21, 1);

    let mask = recorder
        .begin_overflow_layer(&mut direct, 1, &descriptor)
        .unwrap();
    recorder
        .append_cached(&mut direct, first, &draw, Affine::IDENTITY)
        .unwrap();
    recorder.end_layer(&mut direct, mask).unwrap();
    assert_eq!(
        recorder
            .begin_overflow_layer(&mut direct, 1, &descriptor)
            .unwrap(),
        mask
    );
    recorder
        .append_cached(&mut direct, second, &draw, Affine::IDENTITY)
        .unwrap();
    recorder.end_layer(&mut direct, mask).unwrap();

    // An intervening direct draw outside the clip requires a new run, even before a cached leaf.
    direct.push_rect(
        Rect::new(14.0, 14.0, 30.0, 30.0),
        tileink::Radius::ZERO,
        Color::BLACK,
    );
    let next = recorder
        .begin_overflow_layer(&mut direct, 1, &descriptor)
        .unwrap();
    assert_ne!(mask, next);
    recorder
        .append_cached(&mut direct, third, &draw, Affine::IDENTITY)
        .unwrap();
    recorder.end_layer(&mut direct, next).unwrap();

    recorder
        .begin_layer(
            &mut direct,
            effect,
            1,
            RetainedLayerDescriptor::OpacityGroup { opacity: 0.6 },
        )
        .unwrap();
    let nested = recorder
        .begin_overflow_layer(&mut direct, 1, &descriptor)
        .unwrap();
    recorder.end_layer(&mut direct, nested).unwrap();
    recorder.end_layer(&mut direct, effect).unwrap();

    let storage = recorder.finish(direct).unwrap().storage;
    assert_eq!(
        storage.root_order,
        [mask, RetainedNodeId::new(u64::MAX, 1), next, effect]
    );
    assert_eq!(storage.non_root_children[&mask], [first, second]);
    assert_eq!(storage.non_root_children[&next], [third]);
    assert_eq!(storage.non_root_children[&effect], [nested]);
    assert_eq!(storage.layers.len(), 4);
}
