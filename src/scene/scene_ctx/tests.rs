use super::*;
#[test]
fn native_window_scale_is_readable_without_confusing_local_transforms_or_child_contexts() {
    with_scene_context(|scene| {
        assert_eq!(scene.build_context().scale_factor(), 1.0);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            scene.scale_factor = scale;
            assert_eq!(scene.scale_factor(), scale);
            assert_eq!(scene.build_context().scale_factor(), scale);
            assert_eq!(scene.child_ctx((15.0, 25.0)).scale_factor(), scale);
            let mut transformed = scene.transformed_child_ctx((5.0, 7.0), Affine::scale(3.0));
            assert_eq!(
                transformed.scale_factor(),
                scale,
                "an element transform is not monitor DPI"
            );
            assert_eq!(transformed.build_context().scale_factor(), scale);
        }
    });
}

#[test]
fn scene_focus_reads_committed_ownership_without_committing_pending_requests() {
    with_scene_context(|scene| {
        assert_eq!(scene.focused_element(), None);
        let owner = ElementId::new(41);
        scene.scene.set_focused_state(owner, true);
        assert_eq!(scene.focused_element(), Some(owner));
        assert!(scene.request_clear_focus());
        assert_eq!(
            scene.focused_element(),
            Some(owner),
            "a queued blur is not committed focus"
        );
        assert_eq!(scene.child_ctx((8.0, 12.0)).focused_element(), Some(owner));
        assert_eq!(scene.build_context().focused_element(), Some(owner));
    });
}

fn with_scene_context(run: impl FnOnce(&mut SceneCtx<'_>)) {
    crate::testing::with_build_context(|ctx| {
        let mut global = FxHashMap::default();
        let mut layout = FxHashMap::default();
        let mut updated = Vec::new();
        let mut redraw = false;
        let mut scene = SceneCtx {
            parent_pos: (0.0, 0.0),
            ancestor_transform: Affine::IDENTITY,
            ancestor_collapsed: false,
            viewport_clip: None,
            unprojected_transform: None,
            projection_scale: None,
            motion_root: None,
            scene: ctx.scene,
            tree: ctx.tree,
            global_pos: &mut global,
            layout_global_pos: &mut layout,
            pos_updated_ids: &mut updated,
            show_caret: false,
            font_system: ctx.font_system,
            default_font: ctx.default_font,
            event_hooks: ctx.event_hooks,
            command_registry: ctx.command_registry,
            motion_manager: ctx.motion_manager,
            caret_blink_timer: ctx.caret_blink_timer,
            need_redraw: &mut redraw,
            redraw_signal: ctx.redraw_signal,
            scale_factor: 1.0,
        };
        run(&mut scene);
    });
}
