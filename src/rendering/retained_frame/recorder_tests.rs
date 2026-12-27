use super::*;

fn descriptor() -> RetainedLayerDescriptor {
    RetainedLayerDescriptor::ClipSdf {
        sdf: tileink::Sdf::Rect(tileink::SdfRect {
            start: peniko::kurbo::Point::ZERO,
            end: peniko::kurbo::Point::new(16.0, 16.0),
            radius: tileink::Radius::ZERO,
        }),
        transform: Affine::IDENTITY,
    }
}

fn draw(direct: &mut Canvas) {
    direct.push_rect(
        Rect::new(0.0, 0.0, 8.0, 8.0),
        tileink::Radius::ZERO,
        peniko::Color::WHITE,
    );
}

#[test]
fn a_foreground_fragment_retains_its_parent_and_ends_after_later_direct_content() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut target = Canvas::new(16, 16, 1.0);
    let clip = RetainedNodeId::new(1, 1);
    recorder
        .begin_layer(&mut target, clip, 1, descriptor())
        .unwrap();
    draw(&mut target);
    let start = recorder.begin_foreground_fragment(&mut target).unwrap();
    let foreground = RetainedNodeId::new(2, 1);
    let cached = Rc::new(Canvas::new(16, 16, 1.0));
    recorder
        .append_cached(&mut target, foreground, &cached, Affine::IDENTITY)
        .unwrap();
    let fragment = recorder
        .finish_foreground_fragment(&mut target, start)
        .unwrap();
    draw(&mut target);
    recorder.append_foreground(&mut target, fragment).unwrap();
    recorder.end_layer(&mut target, clip).unwrap();
    let frame = recorder.finish(target).unwrap();
    assert_eq!(frame.storage.non_root_parents[&foreground], clip);
    assert_eq!(
        frame.storage.non_root_children[&clip],
        [
            RetainedNodeId::new(u64::MAX, 1),
            RetainedNodeId::new(u64::MAX, 2),
            foreground
        ]
    );
}

#[test]
fn an_overflow_mask_cannot_merge_across_the_foreground_fragment_boundary() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut target = Canvas::new(16, 16, 1.0);
    let first = recorder
        .begin_overflow_layer(&mut target, 1, &descriptor())
        .unwrap();
    draw(&mut target);
    recorder.end_layer(&mut target, first).unwrap();

    let start = recorder.begin_foreground_fragment(&mut target).unwrap();
    let foreground = recorder
        .begin_overflow_layer(&mut target, 1, &descriptor())
        .unwrap();
    assert_ne!(first, foreground);
    draw(&mut target);
    recorder.end_layer(&mut target, foreground).unwrap();
    let fragment = recorder
        .finish_foreground_fragment(&mut target, start)
        .unwrap();

    draw(&mut target);
    recorder.append_foreground(&mut target, fragment).unwrap();
    let frame = recorder.finish(target).unwrap();
    assert_eq!(
        frame.storage.root_order,
        [first, RetainedNodeId::new(u64::MAX, 3), foreground]
    );
}

#[test]
fn rejected_close_preserves_open_layer_and_unflushed_drawing() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    let layer = RetainedNodeId::new(1, 1);
    recorder
        .begin_layer(&mut direct, layer, 1, descriptor())
        .unwrap();
    draw(&mut direct);
    assert!(
        recorder
            .end_layer(&mut direct, RetainedNodeId::new(2, 1))
            .is_err()
    );
    assert_eq!(direct.draw_count(), 1);
    assert!(recorder.storage.scenes.is_empty());
    recorder.end_layer(&mut direct, layer).unwrap();
    let frame = recorder.finish(direct).unwrap();
    assert_eq!(frame.storage.scenes.len(), 1);
    assert_eq!(
        frame.storage.non_root_parents[&frame.storage.scenes[0].id],
        layer
    );
}

#[test]
fn implicit_root_cannot_be_closed_and_recorder_remains_usable() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    assert!(recorder.end_layer(&mut direct, ROOT_ID).is_err());
    draw(&mut direct);
    assert_eq!(recorder.finish(direct).unwrap().storage.root_order.len(), 1);
}

#[test]
fn reserved_root_cannot_be_registered_as_content_or_layer() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    draw(&mut direct);
    let cached = Rc::new(Canvas::new(16, 16, 1.0));
    assert!(
        recorder
            .append_cached(&mut direct, ROOT_ID, &cached, Affine::IDENTITY)
            .is_err()
    );
    assert!(
        recorder
            .begin_layer(&mut direct, ROOT_ID, 1, descriptor())
            .is_err()
    );
    assert_eq!(direct.draw_count(), 1);
    assert!(recorder.storage.ids.is_empty());
    assert_eq!(recorder.finish(direct).unwrap().storage.scenes.len(), 1);
}

#[test]
fn widget_ids_cannot_collide_with_synthetic_direct_segments() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    draw(&mut direct);
    let cached = Rc::new(Canvas::new(16, 16, 1.0));
    assert!(
        recorder
            .append_cached(
                &mut direct,
                RetainedNodeId::new(u64::MAX, 1),
                &cached,
                Affine::IDENTITY
            )
            .is_err()
    );
    assert_eq!(direct.draw_count(), 1);
    let frame = recorder.finish(direct).unwrap();
    assert_eq!(frame.storage.scenes.len(), 1);
    assert_eq!(frame.storage.root_order, [RetainedNodeId::new(u64::MAX, 1)]);
}

#[test]
fn duplicate_widget_node_preserves_pending_direct_drawing() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    let id = RetainedNodeId::new(50, 1);
    let cached = Rc::new(Canvas::new(16, 16, 1.0));
    recorder
        .append_cached(&mut direct, id, &cached, Affine::IDENTITY)
        .unwrap();
    draw(&mut direct);
    assert!(
        recorder
            .append_cached(&mut direct, id, &cached, Affine::IDENTITY)
            .is_err()
    );
    assert_eq!(direct.draw_count(), 1);
    assert_eq!(recorder.finish(direct).unwrap().storage.root_order.len(), 2);
}

#[test]
fn exhausted_direct_segment_does_not_consume_canvas_or_claim_widget_id() {
    let mut recorder = RetainedFrameRecorder::new((16, 16), 1.0);
    let mut direct = Canvas::new(16, 16, 1.0);
    recorder.direct_segment = u32::MAX;
    draw(&mut direct);
    let id = RetainedNodeId::new(51, 1);
    let cached = Rc::new(Canvas::new(16, 16, 1.0));
    assert!(
        recorder
            .append_cached(&mut direct, id, &cached, Affine::IDENTITY)
            .is_err()
    );
    assert_eq!(direct.draw_count(), 1);
    assert!(recorder.storage.ids.is_empty());
    assert!(recorder.storage.root_order.is_empty());
}
