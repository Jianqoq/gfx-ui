use super::*;
use crate::{
    build::Clippable,
    elements::Rect,
    macros::component,
    prelude::*,
    testing::{layout_node_count, settled_semantic_snapshot, with_build_context},
};
use gfx_motion::{Ease, tween, variants::visual};

#[component(hierarchy: root { child })]
struct Content {
    #[child]
    #[clip]
    root: Rect,
    #[child]
    child: Rect,
}

#[test]
fn crossing_zero_scale_keeps_layout_semantics_and_recovers_native_hits() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Content>::build(ctx).unwrap();
        widget.width(px(80.0)).height(px(40.0));
        widget.view.root.automation_id("collapsed-root");
        widget
            .view
            .child
            .width(px(30.0))
            .height(px(20.0))
            .automation_id("collapsed-child")
            .translate(Affine::rotate(0.73));
        let geometry = widget.view.child.geometry_handle(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().scale_x(1.0).rotate(31.0))
                    .animate(visual().scale_x(-1.0).rotate(31.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        widget.controller().pause().unwrap();
        let nodes = layout_node_count(ctx);
        for time in [0.0, 25.0, 50.0, 75.0, 100.0, 0.0] {
            widget.controller().seek(time).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            let snapshot = settled_semantic_snapshot(widget.as_mut(), ctx, (160.0, 80.0)).unwrap();
            assert_eq!(layout_node_count(ctx), nodes);
            assert!(widget.is_visible());
            assert!(!ctx.scene.is_presentation_only(ctx.tree, widget.id()));
            for name in ["collapsed-root", "collapsed-child"] {
                assert!(
                    snapshot
                        .nodes
                        .iter()
                        .any(|node| node.automation_id.as_deref() == Some(name))
                );
            }
            assert_eq!(ctx.tree.layout(widget.id()).unwrap().size.width, 80.0);
            if time == 50.0 {
                // Zero-area presentation is a miss even after a rotated descendant's
                // composed matrix picks up a nonzero determinant from rounding.
                for surface in [&widget.view.root, &widget.view.child] {
                    assert!(!surface.contains_point((40.0, 20.0)).unwrap());
                    assert!(!surface.box_hit_test((40.0, 20.0)).unwrap());
                    assert!(
                        !surface
                            .get_clip_region()
                            .unwrap()
                            .region
                            .contains_point(40.0, 20.0)
                    );
                }
                assert!(geometry.snapshot(ctx.tree).unwrap().is_none());
            } else {
                assert!(widget.view.root.contains_point((40.0, 20.0)).unwrap());
                assert!(geometry.snapshot(ctx.tree).unwrap().is_some());
            }
        }
    });
}

#[test]
fn initial_and_terminal_zero_scale_are_valid_without_hiding_the_logical_owner() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(80.0)).height(px(40.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().scale(0.0))
                    .animate(visual().scale(1.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (160.0, 80.0)).unwrap();
        assert!(widget.is_visible());
        assert!(!widget.contains_point((40.0, 20.0)).unwrap());
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (160.0, 80.0)).unwrap();
        assert!(widget.contains_point((40.0, 20.0)).unwrap());
        widget
            .configure_motion(ctx, MotionProps::new().animate(visual().scale(0.0)))
            .unwrap();
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (160.0, 80.0)).unwrap();
        assert!(widget.is_visible());
        assert!(!widget.contains_point((40.0, 20.0)).unwrap());
    });
}

#[test]
fn rounded_collapsed_text_has_no_range_caret_or_pointer_selection_geometry() {
    use crate::elements::{Text, TextSelection};
    use cosmic_text::Cursor;
    #[crate::macros::component(hierarchy:root {text})]
    struct TextFixture {
        #[child]
        #[view_transform]
        root: Rect,
        #[child]
        text: Motion<Text>,
    }
    with_build_context(|ctx| {
        let mut fixture = TextFixture::build(ctx).unwrap();
        fixture.root.width(px(160.0)).height(px(80.0));
        fixture
            .text
            .view
            .text("First line".to_owned())
            .font_size(14.0)
            .line_height(21.0);
        fixture.text.width(px(140.0)).height(px(40.0));
        let selection = fixture.text.view.selection_handle();
        fixture
            .text
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().scale_x(0.0).rotate(31.0))
                    .animate(visual().scale_x(0.0).rotate(31.0)),
            )
            .unwrap();
        let mut rounded_inverse = false;
        for rotation in [0.13, 0.37, 0.73, 0.91, 1.27] {
            // A real ancestor multiplies the collapsed transform on the left. An authored
            // leaf rotation is on the right and correctly retains an exact zero row now.
            fixture.root.translate(Affine::rotate(rotation));
            settled_semantic_snapshot(fixture.as_mut(), ctx, (160.0, 80.0)).unwrap();
            if crate::utils::transform::try_inverse(fixture.text.view.get_base().world_transform())
                .is_some()
            {
                rounded_inverse = true;
                let range = TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, 1)));
                assert!(fixture.text.view.range_rects(range).is_none());
                assert!(selection.caret_rect(21.0, 1.0).is_none());
                assert!(selection.collapse_at(0.0, 0.0).is_none());
            }
        }
        assert!(
            rounded_inverse,
            "exercise a rounded invertible product of an exactly collapsed transform"
        );
    });
}
