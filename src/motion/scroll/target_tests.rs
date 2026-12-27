use super::*;
use crate::{
    build::Widget,
    elements::{Rect, ScrollBarX, ScrollBarY},
    layout::StyleExt,
    macros::component,
    motion::{Motion, MotionProps, tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
use peniko::kurbo::Affine;

#[component(hierarchy:root {target})]
struct ScrollContent {
    #[child]
    #[view_transform]
    root: Rect,
    #[child]
    target: Motion<Rect>,
}
fn content(ctx: &mut crate::build::BuildContext<'_>) -> Box<ScrollContent> {
    let mut content = ScrollContent::build(ctx).unwrap();
    content.root.width(px(1000.0)).height(px(1000.0));
    content
        .target
        .position(absolute())
        .inset_left(px(300.0))
        .inset_top(px(400.0))
        .width(px(100.0))
        .height(px(100.0));
    content
}
fn target(content: &mut ScrollContent, ctx: &mut crate::build::BuildContext<'_>) -> ScrollTarget {
    ScrollTarget::new(
        content.root.geometry_handle(ctx).unwrap(),
        content.target.geometry_handle(ctx).unwrap(),
    )
}
#[test]
fn target_intersections_use_layout_geometry_and_stabilize_before_paint() {
    with_build_context(|ctx| {
        let mut view = content(ctx);
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((200.0, 200.0), (1000.0, 1000.0), None)
            .unwrap();
        bar.set_offset(350.0).unwrap();
        let target = target(&mut view, ctx);
        let values = ctx
            .motion(view.id())
            .unwrap()
            .scroll(
                &bar.controller(),
                ScrollOptions::default()
                    .target(target)
                    .offsets(gfx_motion::scroll::Preset::Enter.offsets()),
            )
            .unwrap();
        assert_eq!(values.progress.get(), 0.0, "wait for real native layout");
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(values.progress.get(), 1.0, "Enter spans 200..300");
        assert_eq!(values.info().velocity, 0.0);
        bar.set_offset(250.0).unwrap();
        view.root
            .translate(Affine::translate((0.0, -250.0)) * Affine::scale(1.25));
        view.target
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().y(120.0).scale(0.5))
                    .animate(visual().y(120.0).scale(0.5))
                    .transition(tween(100.0)),
            )
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(
            values.progress.get(),
            0.5,
            "presentation and scrolling cannot alter layout intersections"
        );
        view.target.inset_top(px(500.0));
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(
            values.progress.get(),
            0.0,
            "resize/reflow republishes offsets in the same transaction"
        );
    });
}
#[test]
fn horizontal_targets_and_default_all_offsets_use_the_target_size() {
    with_build_context(|ctx| {
        let mut view = content(ctx);
        let target = target(&mut view, ctx);
        view.target.width(px(400.0));
        let mut bar = ScrollBarX::build(ctx).unwrap();
        bar.set_metrics((200.0, 200.0), (1000.0, 1000.0), None)
            .unwrap();
        bar.set_offset(400.0).unwrap();
        let values = ctx
            .motion(view.id())
            .unwrap()
            .scroll(&bar.controller(), ScrollOptions::default().target(target))
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(
            values.progress.get(),
            0.5,
            "All spans target start 300 through end-container 500"
        );
        assert_eq!(
            values.length.get(),
            800.0,
            "scroll length still describes the container"
        );
    });
}
#[test]
fn target_retirement_releases_the_scroll_source_even_when_outputs_are_retained() {
    with_build_context(|ctx| {
        let mut view = content(ctx);
        let target = target(&mut view, ctx);
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((200.0, 200.0), (1000.0, 1000.0), None)
            .unwrap();
        let values = ctx
            .motion(view.id())
            .unwrap()
            .scroll(&bar.controller(), ScrollOptions::default().target(target))
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        view.target.drop_widget(ctx).unwrap();
        assert!(!values.is_alive());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn foreign_and_removed_target_handles_are_rejected_before_registration() {
    with_build_context(|ctx| {
        let mut view = content(ctx);
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((200.0, 200.0), (1000.0, 1000.0), None)
            .unwrap();
        let target = target(&mut view, ctx);
        with_build_context(|foreign| {
            let owner = Rect::build(foreign).unwrap();
            assert!(
                foreign
                    .motion(owner.id())
                    .unwrap()
                    .scroll(
                        &bar.controller(),
                        ScrollOptions::default().target(target.clone())
                    )
                    .is_err()
            );
            assert!(!foreign.motion_manager.has_running_animations());
        });
        view.target.drop_widget(ctx).unwrap();
        assert!(
            ctx.motion(view.id())
                .unwrap()
                .scroll(&bar.controller(), ScrollOptions::default().target(target))
                .is_err()
        );
    });
}
#[test]
fn hidden_targets_freeze_until_the_next_visible_layout_and_drop_does_not_retain_widgets() {
    with_build_context(|ctx| {
        let mut view = content(ctx);
        let target = target(&mut view, ctx);
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((200.0, 200.0), (1000.0, 1000.0), None)
            .unwrap();
        bar.set_offset(250.0).unwrap();
        let values = ctx
            .motion(view.id())
            .unwrap()
            .scroll(
                &bar.controller(),
                ScrollOptions::default()
                    .target(target)
                    .offsets(gfx_motion::scroll::Preset::Enter.offsets()),
            )
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(values.progress.get(), 0.5);
        view.target.visible(false);
        bar.set_offset(200.0).unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(values.progress.get(), 0.5);
        view.target.visible(true);
        settled_semantic_snapshot(view.as_mut(), ctx, (1000.0, 1000.0)).unwrap();
        assert_eq!(values.progress.get(), 0.0);
        drop(view);
        assert!(!values.is_alive());
    });
}
