use super::*;

#[test]
fn dynamic_input_policy_updates_real_hit_targets_and_focus_without_losing_other_capabilities() {
    use crate::{build::Widget, elements::Rect, layout::StyleExt, prelude::px};
    crate::testing::with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(40.0)).height(px(20.0));
        root.on_wheel(ctx, |_| Ok(()));
        // Match window construction: focus requests require a live window focus root.
        ctx.scene.set_focus_root(root.id());
        let input = root.interaction_handle();
        for (tracking, focus) in [
            (false, false),
            (true, false),
            (false, true),
            (true, true),
            (false, false),
        ] {
            input.set_pointer_tracking(tracking);
            input.set_focus_target(focus);
            crate::testing::settled_semantic_snapshot(root.as_mut(), ctx, (40.0, 20.0)).unwrap();
            for (capability, expected) in [
                (Interaction::MOUSE_MOVE, tracking),
                (Interaction::PRESSABLE, focus),
                (Interaction::SCROLLABLE, true),
            ] {
                assert_eq!(
                    ctx.scene
                        .interaction_target_at(ctx.tree, root.as_ref(), (5.0, 5.0), capability)
                        .unwrap(),
                    expected.then_some(root.id())
                );
            }
            assert_eq!(
                ctx.scene
                    .request_focus_with_visibility(ctx.tree, root.id(), true),
                focus
            );
            let redraw = root.get_base().get_redraw_signal();
            redraw.set(false);
            input.set_pointer_tracking(tracking);
            input.set_focus_target(focus);
            assert!(!redraw.get());
        }
        input.set_enabled(false);
        input.set_pointer_tracking(true);
        input.set_focus_target(true);
        assert!(!input.is_enabled());
        assert_eq!(
            ctx.scene
                .interaction_target_at(
                    ctx.tree,
                    root.as_ref(),
                    (5.0, 5.0),
                    Interaction::MOUSE_MOVE | Interaction::PRESSABLE | Interaction::SCROLLABLE
                )
                .unwrap(),
            None
        );
        assert!(
            !ctx.scene
                .request_focus_with_visibility(ctx.tree, root.id(), true)
        );
        input.set_enabled(true);
        assert_eq!(
            ctx.scene
                .interaction_target_at(ctx.tree, root.as_ref(), (5.0, 5.0), Interaction::SCROLLABLE)
                .unwrap(),
            Some(root.id())
        );
        assert!(
            ctx.scene
                .request_focus_with_visibility(ctx.tree, root.id(), true)
        );
    });
}

#[test]
fn key_capture_is_dynamic_and_requests_redraw_only_on_change() {
    let base = ElementBase::new();
    let handle = base.interaction_handle();

    handle.set_key_capture(true);
    assert!(handle.is_key_capture());
    assert!(base.redraw_signal.replace(false));

    handle.set_key_capture(true);
    assert!(!base.redraw_signal.get());
    handle.set_key_capture(false);
    assert!(!handle.is_key_capture());
    assert!(base.redraw_signal.get());
}

#[test]
fn tab_capture_is_independent_from_full_key_capture() {
    let base = ElementBase::new();
    let handle = base.interaction_handle();

    handle.set_tab_capture(true);
    assert!(handle.is_tab_capture());
    assert!(!handle.is_key_capture());
    assert!(base.redraw_signal.replace(false));

    handle.set_tab_capture(true);
    assert!(!base.redraw_signal.get());
    handle.set_tab_capture(false);
    assert!(!handle.is_tab_capture());
    assert!(base.redraw_signal.get());
}

#[test]
fn ordinary_visual_elements_do_not_allocate_semantic_work() {
    let mut base = ElementBase::new();
    assert!(!base.exposes_semantics());

    base.add_interaction(Interaction::HOVERABLE);
    assert!(!base.exposes_semantics());
    base.semantics_handle().set_automation_id("visual");
    assert!(base.exposes_semantics());
}

#[test]
fn small_invertible_world_transforms_are_valid_for_paint_and_input() {
    let mut base = ElementBase::new();
    let id = crate::ids::ElementId::new(1);
    let transform = Affine::scale(2.0_f64.powi(-32));
    base.set_transform(id, Flag::new(6), transform);
    assert_eq!(base.validated_world_transform(id).unwrap(), transform);
    let inverse = base.inverse_world_transform().unwrap();
    let local = inverse * (transform * Point::new(3.0, 4.0));
    assert_eq!(local, Point::new(3.0, 4.0));
}

#[test]
fn unsupported_inverse_coefficients_fail_both_paint_and_input_validation() {
    let id = crate::ids::ElementId::new(1);
    for transform in [
        Affine::new([0.5, 0.0, 0.0, 0.5, f64::MAX, 0.0]),
        Affine::scale(1e200),
    ] {
        let mut base = ElementBase::new();
        base.set_transform(id, Flag::new(6), transform);
        assert!(base.validated_world_transform(id).is_err());
        assert!(base.inverse_world_transform().is_none());
    }
}

#[test]
fn affine_state_binding_updates_world_transform_and_unsubscribes_on_value_assignment() {
    let mut base = ElementBase::new();
    base.global_x = 10.0;
    base.global_y = 20.0;
    base.set_size(8.0, 4.0);
    let state = StateCell::new(Affine::translate((3.0, 5.0)) * Affine::rotate(0.25));
    let dirty = Flag::new(6);
    base.set_transform(crate::ids::ElementId::new(1), dirty, &state);
    base.remove_common_dirty(dirty);
    base.get_redraw_signal().set(false);

    let replacement = Affine::translate((7.0, 9.0)) * Affine::scale(1.5);
    state.set(replacement);
    assert_eq!(base.local_transform(), replacement);
    assert!(base.is_common_dirty(dirty));
    assert!(base.get_dirty().get().is_empty());
    assert!(base.get_redraw_signal().get());
    assert_eq!(
        base.world_transform(),
        Affine::translate((10.0, 20.0)) * replacement
    );
    assert!(base.world_bounds().width() > 0.0);

    base.set_transform(crate::ids::ElementId::new(1), dirty, Affine::IDENTITY);
    base.remove_common_dirty(dirty);
    state.set(Affine::translate((100.0, 100.0)));
    assert_eq!(base.local_transform(), Affine::IDENTITY);
    assert!(!base.is_common_dirty(dirty));
}

#[test]
fn interaction_motion_composes_without_replacing_the_application_transform() {
    let mut base = ElementBase::new();
    base.global_x = 10.0;
    base.global_y = 20.0;
    let application = StateCell::new(Affine::scale(2.0));
    let motion = StateCell::new(Affine::translate((6.0, -4.0)));
    let dirty = Flag::new(6);
    base.set_transform(crate::ids::ElementId::new(1), dirty, &application);
    base.set_interaction_transform(crate::ids::ElementId::new(1), dirty, &motion);

    assert_eq!(
        base.world_transform(),
        Affine::translate((10.0, 20.0)) * Affine::translate((6.0, -4.0)) * Affine::scale(2.0)
    );

    application.set(Affine::rotate(0.25));
    assert_eq!(base.local_transform(), Affine::rotate(0.25));
    assert_eq!(
        base.world_transform(),
        Affine::translate((10.0, 20.0)) * Affine::translate((6.0, -4.0)) * Affine::rotate(0.25)
    );
}

// Regression: scene traversal previously returned the motion-transformed parent origin and
// then applied the same shared motion to each child, doubling the offset at every depth.
#[test]
fn interaction_motion_does_not_feed_back_into_descendant_layout_origins() {
    let mut base = ElementBase::new();
    base.global_x = 10.0;
    base.global_y = 20.0;
    let application = StateCell::new(Affine::translate((3.0, 4.0)));
    let motion = StateCell::new(Affine::translate((6.0, -2.0)));
    let dirty = Flag::new(6);
    base.set_transform(crate::ids::ElementId::new(1), dirty, &application);
    base.set_interaction_transform(crate::ids::ElementId::new(1), dirty, &motion);

    assert_eq!(base.get_child_origin(), (13.0, 24.0));
    assert_eq!(base.get_global_pos(), (19.0, 22.0));
}

#[test]
fn ancestor_affine_scales_world_geometry_without_feeding_back_into_layout_origin() {
    let mut base = ElementBase::new();
    base.global_x = 10.0;
    base.global_y = 20.0;
    base.set_size(8.0, 4.0);
    base.set_ancestor_presentation(
        Affine::translate((100.0, 50.0)) * Affine::scale(0.5) * Affine::translate((-100.0, -50.0)),
        false,
    );

    assert_eq!(base.get_child_origin(), (10.0, 20.0));
    assert_eq!(base.get_global_pos(), (55.0, 35.0));
    assert_eq!(base.world_bounds().width(), 4.0);
    assert_eq!(base.world_bounds().height(), 2.0);
}

// Captured pointer motion is reported in screen pixels. Applying it below an ancestor scale
// would halve/double the visible drag distance inside a zoomed authoring surface.
#[test]
fn interaction_motion_remains_in_screen_space_inside_an_ancestor_affine() {
    let mut base = ElementBase::new();
    base.global_x = 10.0;
    base.global_y = 20.0;
    base.set_ancestor_presentation(Affine::scale(0.5), false);
    let motion = StateCell::new(Affine::translate((6.0, -2.0)));
    base.set_interaction_transform(crate::ids::ElementId::new(1), Flag::new(6), &motion);

    assert_eq!(base.get_global_pos(), (11.0, 8.0));
}

// Geometry invalidation has its own bitset: POSITION_DIRTY numerically overlaps Text color
// and Svg data. Motion must update positioning without invalidating their retained content.
#[test]
fn interaction_motion_invalidates_geometry_without_touching_primitive_paint_flags() {
    use crate::build::Widget;
    fn check<W: Widget>(widget: &mut W) {
        let motion = StateCell::new(Affine::IDENTITY);
        widget.get_base().get_dirty().set(Flag::EMPTY);
        widget.bind_interaction_transform(&motion);
        assert!(widget.get_base().get_dirty().get().is_empty());
        for offset in [4.0, 8.0] {
            widget
                .get_base_mut()
                .remove_common_dirty(CommonFlag::POSITION_DIRTY);
            widget.get_base().get_redraw_signal().set(false);
            motion.set(Affine::translate((offset, -offset)));
            assert!(
                widget
                    .get_base()
                    .is_common_dirty(CommonFlag::POSITION_DIRTY)
            );
            assert!(widget.get_base().get_dirty().get().is_empty());
            assert!(widget.get_base().get_redraw_signal().get());
        }
    }
    crate::testing::with_build_context(|ctx| {
        check(crate::elements::Text::build(ctx).unwrap().as_mut());
        check(crate::elements::Svg::build(ctx).unwrap().as_mut());
    });
}

#[test]
fn tab_stop_policy_preserves_focus_activation_availability_and_changes_only_when_needed() {
    let base = ElementBase::new();
    let handle = base.interaction_handle();
    handle.set_focus_target(true);
    assert!(handle.is_tab_stop());
    base.redraw_signal.set(false);
    handle.set_tab_stop(false);
    assert!(!handle.is_tab_stop());
    assert!(
        base.interaction_flags
            .get()
            .contains(Interaction::FOCUSABLE)
    );
    assert!(
        base.interaction_flags
            .get()
            .contains(Interaction::PRESSABLE)
    );
    assert!(handle.is_enabled());
    assert!(base.redraw_signal.replace(false));
    handle.set_tab_stop(false);
    assert!(!base.redraw_signal.get());
    handle.set_enabled(false);
    handle.set_tab_stop(true);
    assert!(!handle.is_enabled());
    assert!(handle.is_tab_stop());
    handle.set_enabled(true);
    assert!(
        base.interaction_flags
            .get()
            .contains(Interaction::FOCUSABLE)
    );
}
