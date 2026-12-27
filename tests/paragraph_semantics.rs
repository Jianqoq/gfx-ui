use gfx_ui::{
    build::Widget,
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    semantics::SemanticRole,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[component(hierarchy:root {text})]
struct Paragraph {
    #[child]
    root: Rect,
    #[child]
    text: Text,
}
#[test]
fn paragraph_preserves_static_child_text_without_creating_a_control_and_hides_as_a_subtree() {
    with_build_context(|ctx| {
        let mut paragraph = Paragraph::build(ctx).unwrap();
        paragraph
            .root
            .semantic_role(SemanticRole::Paragraph)
            .automation_id("paragraph");
        paragraph
            .text
            .text("A native paragraph".to_owned())
            .automation_id("paragraph-text");
        let snapshot = settled_semantic_snapshot(&mut *paragraph, ctx, (300.0, 200.0)).unwrap();
        let node = snapshot.unique_node_by_automation_id("paragraph").unwrap();
        assert_eq!(node.role, SemanticRole::Paragraph);
        assert!(!node.focusable && !node.invokable);
        assert!(
            snapshot
                .unique_node_by_automation_id("paragraph-text")
                .is_some()
        );
        paragraph.root.visible(false);
        let hidden = settled_semantic_snapshot(&mut *paragraph, ctx, (300.0, 200.0)).unwrap();
        assert!(hidden.nodes.is_empty());
    });
}
