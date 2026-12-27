use gfx_ui::{
    build::Widget,
    elements::{DynChildren, DynSlot, Rect},
    layout::StyleExt,
    prelude::*,
    props::BorderWidths,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[test]
fn dynamic_host_surfaces_keep_one_root_and_preserve_their_real_children() {
    with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let id = host.id();
        host.surface_mut()
            .color(gfx_ui::Color::BLACK)
            .border_widths(BorderWidths::all(1.0));
        host.width(px(160.0));
        host.handle()
            .push_with::<Rect, _>(|child, _| {
                child.height(px(20.0)).automation_id("child");
                Ok(())
            })
            .unwrap();
        for _ in 0..3 {
            settled_semantic_snapshot(&mut *host, ctx, (200.0, 100.0)).unwrap();
        }
        assert_eq!(id, host.surface().id());
        assert_eq!(host.surface().get_size().0, 160.0);
        assert_eq!(host.len(), 1);
        assert_eq!(ctx.tree.node(id).unwrap().child_ids().count(), 1);
        let mut slot = DynSlot::build(ctx).unwrap();
        assert_eq!(slot.id(), slot.surface().id());
        slot.surface_mut().color(gfx_ui::Color::BLACK);
        assert!(slot.child_id().is_none());
    });
}

#[test]
fn rounded_dynamic_host_clips_children_to_the_surface_silhouette() {
    use gfx_ui::{hit_test::result::BoxHitTestResult, props::BorderRadius};
    with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(100.0)).height(px(100.0)).clip_children(true);
        host.surface_mut().border_radius(BorderRadius::all(30.0));
        host.handle()
            .push_with::<Rect, _>(|child, _| {
                child.width(pct(100.0)).height(pct(100.0));
                Ok(())
            })
            .unwrap();
        settled_semantic_snapshot(&mut *host, ctx, (100.0, 100.0)).unwrap();
        assert!(
            !host
                .hit_test(&mut BoxHitTestResult::default(), (1.0, 1.0), None)
                .unwrap()
        );
        assert!(
            host.hit_test(&mut BoxHitTestResult::default(), (50.0, 1.0), None)
                .unwrap()
        );
        host.clip_children(false);
        assert!(
            host.hit_test(&mut BoxHitTestResult::default(), (1.0, 1.0), None)
                .unwrap()
        );
    });
}
