//! Real pointer motion remains distinguishable from layout-driven hover changes.
use super::SceneEvent;
use crate::{
    build::Widget,
    elements::Rect,
    interaction::component_event::MouseMove,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
};

fn motion(event: SceneEvent) -> Option<MouseMove> {
    match event {
        SceneEvent::MouseMove(event) => Some(event),
        SceneEvent::MultiEvent(events) => events.into_iter().find_map(motion),
        _ => None,
    }
}

#[test]
fn first_entry_preserves_motion_from_an_unhovered_point_and_same_position_is_zero() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.on_hovered(ctx, |_| Ok(()));
        root.on_mouse_move(ctx, |_| Ok(()));
        root.width(px(100.)).height(px(100.));
        semantic_snapshot(root.as_mut(), ctx, (100., 100.)).unwrap();
        ctx.scene.set_mouse_position((5., 7.));
        assert!(motion(ctx.scene.handle_pointer_motion(ctx.tree, &[])).is_none());
        ctx.scene.set_mouse_position((20., 30.));
        let entry = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!(
            (entry.x, entry.y, entry.movement_x, entry.movement_y),
            (20., 30., 15., 23.)
        );
        let stationary = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!((stationary.movement_x, stationary.movement_y), (0., 0.));
        ctx.scene.set_mouse_position((100., 90.));
        assert!(motion(ctx.scene.handle_pointer_motion(ctx.tree, &[])).is_none());
        ctx.scene.set_mouse_position((23., 71.));
        let returned = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!((returned.movement_x, returned.movement_y), (-77., -19.));
    });
}

#[test]
fn layout_hover_changes_and_nonmove_position_writes_do_not_consume_actual_motion() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.on_hovered(ctx, |_| Ok(()));
        root.on_mouse_move(ctx, |_| Ok(()));
        root.width(px(100.)).height(px(100.));
        semantic_snapshot(root.as_mut(), ctx, (100., 100.)).unwrap();
        ctx.scene.set_mouse_position((1., 2.));
        let first = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!((first.movement_x, first.movement_y), (0., 0.));
        assert!(motion(ctx.scene.reconcile_hover(ctx.tree, &[], None)).is_none());
        assert!(motion(ctx.scene.reconcile_hover(ctx.tree, &[root.id()], None)).is_none());
        let same = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!((same.movement_x, same.movement_y), (0., 0.));
        // Down/up can synchronize the cursor position without delivering a move.
        ctx.scene.set_mouse_position((5., 8.));
        ctx.scene.set_mouse_position((8., 13.));
        let next = motion(ctx.scene.handle_pointer_motion(ctx.tree, &[root.id()])).unwrap();
        assert_eq!((next.movement_x, next.movement_y), (7., 11.));
    });
}
