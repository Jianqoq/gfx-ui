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
fn navigation_role_and_live_current_page_are_distinct_from_selection() {
    with_build_context(|ctx| {
        let mut node = Rect::build(ctx).unwrap();
        node.width(px(100.0)).height(px(32.0));
        let current = StateCell::new(true);
        node.semantic_role(SemanticRole::Navigation)
            .accessible_name("pagination")
            .semantic_current_page(&current);
        for value in [true, false, true] {
            current.set(value);
            let snapshot = semantic_snapshot(&mut *node, ctx, (200.0, 100.0)).unwrap();
            let n = snapshot
                .nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("pagination"))
                .unwrap();
            assert_eq!(n.role, SemanticRole::Navigation);
            assert_eq!(n.current_page, Some(value));
            assert_eq!(n.selected, None);
            assert!(!n.focusable && !n.invokable);
        }
        node.semantics_handle().clear_current_page();
        current.set(false);
        let snapshot = semantic_snapshot(&mut *node, ctx, (200.0, 100.0)).unwrap();
        assert_eq!(snapshot.nodes[0].current_page, None);
    });
}
#[test]
fn current_page_alone_is_explicit_metadata_and_respects_visibility() {
    with_build_context(|ctx| {
        let mut node = Rect::build(ctx).unwrap();
        node.width(px(100.0)).height(px(32.0));
        node.semantic_current_page(true);
        let snapshot = semantic_snapshot(&mut *node, ctx, (100.0, 100.0)).unwrap();
        assert_eq!(snapshot.nodes.len(), 1);
        assert_eq!(snapshot.nodes[0].current_page, Some(true));
        node.visible(false);
        assert!(
            semantic_snapshot(&mut *node, ctx, (100.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
    });
}
