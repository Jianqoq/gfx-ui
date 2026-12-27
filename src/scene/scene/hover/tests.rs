//! Real pointer motion remains distinguishable from layout-driven hover changes.
use super::{LayoutTree, Scene, SceneEvent};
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

#[test]
fn stationary_pointer_refresh_preserves_the_last_pointing_device() {
    use crate::{
        input::ModifiersState,
        interaction::{PointerDevice, mouse_handler::MouseEvent},
    };

    let mut scene = Scene::default();
    let tree = LayoutTree::new();
    for device in [
        PointerDevice::Touch,
        PointerDevice::Pen,
        PointerDevice::Mouse,
    ] {
        scene.set_mouse_position((8., 12.));
        scene.record_pointer_input(&MouseEvent::Move, ModifiersState::empty(), device);
        scene.request_pointer_hover_refresh();
        scene.record_pointer_input(
            &MouseEvent::Wheel {
                delta_x: 0.,
                delta_y: 1.,
                modifiers: ModifiersState::empty(),
            },
            ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        let pointer = scene.current_pointer(&tree);
        assert_eq!(pointer.device(), device);
        assert_eq!(pointer.position, (8., 12.));
    }
}

#[test]
fn layout_reconciles_a_boundary_deferred_by_pointer_metadata() {
    use crate::interaction::observer::PointerHoverRefresh;

    with_build_context(|ctx| {
        let mut target = Rect::build(ctx).unwrap();
        let mut unrelated = Rect::build(ctx).unwrap();
        target.width(px(40.)).height(px(40.));
        unrelated.width(px(20.)).height(px(20.));
        target.before_compute_layout(ctx, true).unwrap();
        unrelated.before_compute_layout(ctx, true).unwrap();
        let viewport = (100., 100.);
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        ctx.scene.set_mouse_position((8., 12.));
        ctx.scene.pointer_hit_path.push(target.id());
        ctx.scene.pointer_boundary_target = Some(target.id());
        target.set_pointer_events(crate::interaction::PointerEvents::None);
        target.before_compute_layout(ctx, true).unwrap();
        ctx.scene.request_pointer_hover_refresh();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        let pending = ctx.scene.pointer_hover_refresh_pending.take();
        assert_eq!(pending, Some(PointerHoverRefresh::HitTest));
        ctx.scene.pointer_hit_path.clear();
        ctx.scene.notify_pointer_hits(ctx.tree, pending).unwrap();
        assert_eq!(ctx.scene.pointer_boundary_target, Some(target.id()));
        assert!(ctx.scene.pointer_target().is_none());

        unrelated.width(px(21.));
        unrelated.before_compute_layout(ctx, true).unwrap();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        let pending = ctx.scene.pointer_hover_refresh_pending.take();
        assert_eq!(pending, Some(PointerHoverRefresh::Boundary));
        ctx.scene.pointer_boundary_target = ctx.scene.pointer_target();

        unrelated.width(px(22.));
        unrelated.before_compute_layout(ctx, true).unwrap();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        assert!(ctx.scene.pending_pointer_hover_refresh().is_none());
    });
}

#[test]
fn collapsing_and_restoring_geometry_refreshes_a_stationary_boundary() {
    use crate::interaction::observer::PointerHoverRefresh;

    with_build_context(|ctx| {
        let mut target = Rect::build(ctx).unwrap();
        target.width(px(40.)).height(px(40.));
        let viewport = (100., 100.);
        semantic_snapshot(target.as_mut(), ctx, viewport).unwrap();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        ctx.scene.set_mouse_position((8., 12.));
        ctx.scene.pointer_hit_path.push(target.id());
        ctx.scene.pointer_boundary_target = Some(target.id());

        target.visible(false);
        semantic_snapshot(target.as_mut(), ctx, viewport).unwrap();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        assert_eq!(
            ctx.scene.pointer_hover_refresh_pending.take(),
            Some(PointerHoverRefresh::Boundary)
        );
        ctx.scene.pointer_hit_path.clear();
        ctx.scene.pointer_boundary_target = None;

        target.visible(true);
        semantic_snapshot(target.as_mut(), ctx, viewport).unwrap();
        ctx.scene.track_pointer_layout(ctx.tree, viewport);
        assert_eq!(
            ctx.scene.pending_pointer_hover_refresh(),
            Some(PointerHoverRefresh::Boundary)
        );
    });
}

#[test]
fn a_changed_paint_transform_qualifies_for_a_stationary_boundary() {
    use crate::{interaction::observer::PointerHoverRefresh, lib::peniko::kurbo::Affine};

    with_build_context(|ctx| {
        let mut target = Rect::build(ctx).unwrap();
        target.width(px(40.)).height(px(40.));
        semantic_snapshot(target.as_mut(), ctx, (100., 100.)).unwrap();
        ctx.scene.set_mouse_position((8., 12.));
        ctx.scene.pointer_hit_path.push(target.id());
        ctx.scene.pointer_boundary_target = Some(target.id());

        target.translate(Affine::translate((50., 0.)));
        semantic_snapshot(target.as_mut(), ctx, (100., 100.)).unwrap();
        assert_eq!(
            ctx.scene.pending_pointer_hover_refresh(),
            Some(PointerHoverRefresh::Boundary)
        );
    });
}
