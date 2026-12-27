use super::*;

#[test]
fn clipped_window_bounds_preserve_partial_intersection_and_edge_contact() {
    with_scene_context(|scene| {
        scene.scene.viewport_size = Some((120.0, 90.0));
        let outer = ViewportClip {
            bounds: Rect::new(0.0, 0.0, 30.0, 30.0),
            transform: Affine::translate((20.0, 15.0)) * Affine::scale(2.0),
            parent: None,
        };
        let inner = ViewportClip {
            bounds: Rect::new(40.0, 30.0, 105.0, 80.0),
            transform: Affine::IDENTITY,
            parent: Some(&outer),
        };
        let mut child = scene.child_ctx((0.0, 0.0));
        child.viewport_clip = Some(&inner);
        assert_eq!(
            child.clipped_window_bounds(Rect::new(32.0, 20.0, 100.0, 88.0)),
            Some(Rect::new(40.0, 30.0, 80.0, 75.0)),
        );
        let touching = Rect::new(10.0, 35.0, 40.0, 65.0);
        assert_eq!(
            child.clipped_window_bounds(touching),
            Some(Rect::new(40.0, 35.0, 40.0, 65.0)),
        );
        assert!(child.intersects_viewport(touching));
        assert_eq!(
            child.clipped_window_bounds(Rect::new(10.0, 35.0, 39.0, 65.0)),
            None
        );
        child.reset_ancestor_clips();
        assert_eq!(
            child.clipped_window_bounds(Rect::new(10.0, 35.0, 150.0, 110.0)),
            Some(Rect::new(10.0, 35.0, 120.0, 90.0)),
        );
    });
}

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
            positioning_clips: None,
            unprojected_transform: None,
            projection_scale: None,
            motion_root: None,
            physical_root: None,
            presentation_capture: None,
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

#[test]
fn native_presentation_basis_exposes_the_committed_composition_without_moving_layout_origins() {
    with_scene_context(|scene| {
        assert_eq!(scene.presentation_transform(), Affine::IDENTITY);
        for dpi in [1., 1.25, 1.5, 2.] {
            scene.scale_factor = dpi;
            let inherited = Affine::translate((13.25, -17.5)) * Affine::scale(1.25);
            let mut parent = scene.transformed_child_ctx((11.25, 23.5), inherited);
            assert_eq!(parent.presentation_transform(), inherited);
            for local in [
                Affine::translate((0.13, -0.37)) * Affine::scale(0.997),
                Affine::rotate(0.23),
                Affine::IDENTITY,
                Affine::scale(0.),
            ] {
                let mut child = parent.transformed_child_ctx((11.25, 23.5), local);
                assert_eq!(child.presentation_transform(), inherited * local);
                assert_eq!(child.parent_pos, (11.25, 23.5));
                assert_eq!(
                    child.child_ctx((17.25, 31.5)).presentation_transform(),
                    inherited * local
                );
                let projected = Affine::translate((-1.25, 13.5)) * Affine::rotate(0.4);
                assert_eq!(
                    child
                        .projected_child_ctx(projected)
                        .presentation_transform(),
                    projected
                );
            }
            assert_eq!(
                parent.presentation_transform(),
                inherited,
                "child traversal must not mutate its parent basis"
            );
        }
        assert_eq!(scene.presentation_transform(), Affine::IDENTITY);
    });
}

#[test]
fn presentation_capture_reprojects_before_bounding_and_refreshes_on_each_pass() {
    use crate::{build::Widget, elements::Rect as Surface, utils::scene::update_scene_rect};

    with_scene_context(|scene| {
        let mut root = Surface::build(&mut scene.build_context()).unwrap();
        let mut target = Surface::build(&mut scene.build_context()).unwrap();
        scene.tree.set_children(root.id(), &[target.id()]).unwrap();
        let mut frame = PresentationFrame::default();
        let mut inner_frame = PresentationFrame::default();
        let world = Affine::translate((51., -23.)) * Affine::rotate(0.37) * Affine::scale(1.3);
        let local = Affine::translate((18., 7.)) * Affine::scale_non_uniform(1.5, 0.5);
        let mut host = scene.transformed_child_ctx((0., 0.), world);
        host.capture_presentation(root.id(), &mut frame, |ctx| {
            update_scene_rect(ctx, root.as_mut(), Rect::new(0., 0., 160., 100.))?;
            ctx.capture_presentation(target.id(), &mut inner_frame, |nested| {
                let mut transformed = nested.transformed_child_ctx((0., 0.), local);
                update_scene_rect(
                    &mut transformed,
                    target.as_mut(),
                    Rect::new(4., 6., 24., 26.),
                )
            })
        })
        .unwrap();
        assert_eq!(
            frame.geometry(target.id()),
            inner_frame.geometry(target.id())
        );
        let projected = frame.border_bounds_in(target.id(), root.id()).unwrap();
        for (actual, expected) in [projected.x0, projected.y0, projected.x1, projected.y1]
            .into_iter()
            .zip([24., 10., 54., 20.])
        {
            assert!((actual - expected).abs() < 0.0001, "{projected:?}");
        }
        let inner_scroll = frame
            .vector_to_window(target.id(), peniko::kurbo::Vec2::new(-8., -6.))
            .unwrap();
        let outer_projection = frame
            .projected_border_bounds_in(target.id(), root.id(), inner_scroll)
            .unwrap();
        for (actual, expected) in [
            outer_projection.x0,
            outer_projection.y0,
            outer_projection.x1,
            outer_projection.y1,
        ]
        .into_iter()
        .zip([12., 7., 42., 17.])
        {
            assert!((actual - expected).abs() < 0.0001, "{outer_projection:?}");
        }

        host.capture_presentation(root.id(), &mut frame, |ctx| {
            update_scene_rect(ctx, root.as_mut(), Rect::new(0., 0., 160., 100.))?;
            let mut collapsed = ctx.transformed_child_ctx((0., 0.), Affine::scale(0.));
            update_scene_rect(&mut collapsed, target.as_mut(), Rect::new(4., 6., 24., 26.))
        })
        .unwrap();
        assert!(frame.geometry(target.id()).is_none());
        assert!(frame.geometry(root.id()).is_some());

        let rejected: crate::errors::Result<()> =
            host.capture_presentation(root.id(), &mut frame, |ctx| {
                update_scene_rect(ctx, root.as_mut(), Rect::new(0., 0., 160., 100.))?;
                Err(anyhow::anyhow!("rejected capture").into())
            });
        assert!(rejected.is_err());
        assert!(frame.geometry(root.id()).is_none());
    });
}

#[test]
fn presentation_capture_keeps_independent_layout_roots_out_of_the_parent_frame() {
    use crate::{build::Widget, elements::Rect as Surface, utils::scene::update_scene_rect};

    with_scene_context(|scene| {
        let mut root = Surface::build(&mut scene.build_context()).unwrap();
        let mut portal = Surface::build(&mut scene.build_context()).unwrap();
        scene.tree.set_children(root.id(), &[portal.id()]).unwrap();
        scene
            .tree
            .set_window_layout_root(portal.id(), true)
            .unwrap();
        let mut frame = PresentationFrame::default();
        let mut portal_frame = PresentationFrame::default();
        scene
            .capture_presentation(root.id(), &mut frame, |ctx| {
                update_scene_rect(ctx, root.as_mut(), Rect::new(2., 5., 166., 101.))?;
                ctx.capture_presentation(portal.id(), &mut portal_frame, |portal_ctx| {
                    update_scene_rect(portal_ctx, portal.as_mut(), Rect::new(50., 49., 140., 100.))
                })
            })
            .unwrap();
        assert!(frame.geometry(root.id()).is_some());
        assert!(frame.geometry(portal.id()).is_none());
        assert!(portal_frame.geometry(portal.id()).is_some());
    });
}

#[test]
fn retained_inline_control_tracks_prepared_text_without_replacing_its_focus_owner() {
    use crate::{
        build::Widget,
        elements::{Rect, Text},
        layout::StyleExt,
        prelude::px,
        text::{RichText, TextInlineObject, TextSpan},
        utils::scene::update_scene_rect,
    };
    use peniko::kurbo::Rect as Bounds;

    with_scene_context(|scene| {
        let (mut root, mut text, mut target) = {
            let mut ctx = scene.build_context();
            let root = Rect::build(&mut ctx).unwrap();
            let text = Text::build(&mut ctx).unwrap();
            let target = Rect::build(&mut ctx).unwrap();
            ctx.add_child(root.id(), text.id()).unwrap();
            ctx.add_child(root.id(), target.id()).unwrap();
            (root, text, target)
        };
        let source = RichText::new([
            TextSpan::new("Open status "),
            TextSpan {
                metadata: 33,
                ..TextSpan::new("\u{fffc}")
            },
        ])
        .unwrap();
        text.rich_text(source);
        text.set_inline_objects([TextInlineObject::new(33, 54., 28., 20.).unwrap()])
            .unwrap();
        target.width(px(0.)).height(px(0.));
        target.interaction_handle().set_focus_target(true);
        let target_id = target.id();
        let mut frame = |scene: &mut SceneCtx<'_>, width| {
            root.width(px(width)).height(px(160.));
            text.width(px(width));
            {
                let mut ctx = scene.build_context();
                root.before_compute_layout(&mut ctx, true).unwrap();
                text.before_compute_layout(&mut ctx, true).unwrap();
                target.before_compute_layout(&mut ctx, true).unwrap();
                ctx.compute_layout(root.id(), (270., 160.)).unwrap();
            }
            let mut parent = scene.transformed_child_ctx((0., 0.), Affine::translate((14., 11.)));
            let info = root.after_compute_layout(&mut parent).unwrap();
            let mut children = parent.child_ctx((info.x, info.y));
            text.after_compute_layout(&mut children).unwrap();
            let (to_window, object) = text
                .with_prepared_layout(|view| {
                    (
                        view.content_to_window(),
                        view.inline_objects().next().unwrap(),
                    )
                })
                .unwrap();
            let (x, y, w, h) = object.bounds;
            let local = Bounds::new(x.into(), y.into(), (x + w).into(), (y + h).into());
            update_scene_rect(
                &mut children.projected_child_ctx(to_window),
                target.as_mut(),
                local,
            )
            .unwrap();
            let expected = to_window.transform_rect_bbox(local);
            assert_eq!(target.get_base().world_bounds(), expected);
            let center = expected.center();
            assert!(
                target
                    .contains_point((center.x as f32, center.y as f32))
                    .unwrap()
            );
            expected
        };
        let first = frame(scene, 230.);
        scene.scene.set_focused_state(target_id, true);
        let second = frame(scene, 65.);
        assert!(second.y0 > first.y0);
        assert_eq!(second.width(), first.width());
        assert_eq!(scene.focused_element(), Some(target_id));
    });
}
