use super::*;
use crate::{elements::Rect, testing::with_build_context};

#[test]
fn drag_events_preserve_missing_positions_but_reject_stale_target_layout() {
    with_build_context(|ctx| {
        let target = Rect::build(ctx).unwrap();
        let positions = FxHashMap::default();
        let source = || DragEventSource {
            payload: Rc::new("payload"),
            source: target.id(),
            grab_offset: None,
        };
        let event = drag_event_from_layout(
            ctx.tree,
            &positions,
            source(),
            Some(target.id()),
            DragDropPhase::Over,
            (8.0, 9.0),
        )
        .unwrap();
        assert_eq!(event.local_position, None);
        assert_eq!(event.target_size, Some((0.0, 0.0)));
        ctx.tree.remove(target.id()).unwrap();
        assert!(
            drag_event_from_layout(
                ctx.tree,
                &positions,
                source(),
                Some(target.id()),
                DragDropPhase::Over,
                (8.0, 9.0),
            )
            .is_err()
        );
        let event = drag_event_from_layout(
            ctx.tree,
            &positions,
            source(),
            None,
            DragDropPhase::Cancelled,
            (8.0, 9.0),
        )
        .unwrap();
        assert_eq!(event.target_size, None);
    });
}
