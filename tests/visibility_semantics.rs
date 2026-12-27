use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::px,
    semantics::SemanticRole,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn replacing_a_primitive_visibility_source_never_leaves_a_stale_semantic_entry() {
    with_build_context(|ctx| {
        let mut node = Rect::build(ctx).unwrap();
        node.width(px(80.0))
            .height(px(32.0))
            .semantic_role(SemanticRole::Button)
            .accessible_name("Retained");
        let old = StateCell::new(true);
        node.visible(&old);
        assert_eq!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .len(),
            1
        );
        // The hidden early return must refresh the scene's previous visibility-cell identity.
        node.visible(false);
        old.set(true);
        assert!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
        let next = StateCell::new(false);
        node.visible(&next);
        assert!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
        next.set(true);
        assert_eq!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .len(),
            1
        );
        node.visible(false);
        next.set(true);
        assert!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
        node.visible(true);
        assert_eq!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .len(),
            1
        );
    });
}
