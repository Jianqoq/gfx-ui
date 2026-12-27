use gfx_ui::{
    build::Widget,
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::*,
    semantics::SemanticRole,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[component(hierarchy:root {message})]
struct Transcript {
    #[child]
    root: Rect,
    #[child]
    message: Text,
}
#[test]
fn an_unnamed_log_keeps_its_identity_and_children_before_first_paint() {
    with_build_context(|ctx| {
        let mut transcript = Transcript::build(ctx).unwrap();
        transcript
            .root
            .width(px(320.))
            .height(px(160.))
            .semantic_role(SemanticRole::Log)
            .automation_id("messages");
        transcript
            .message
            .text("First message".to_owned())
            .automation_id("first-message");
        let snapshot = settled_semantic_snapshot(transcript.as_mut(), ctx, (320., 160.)).unwrap();
        let log = snapshot.unique_node_by_automation_id("messages").unwrap();
        let child = snapshot
            .unique_node_by_automation_id("first-message")
            .unwrap();
        assert_eq!(log.role, SemanticRole::Log);
        assert!(log.children.contains(&child.id));
        assert!(!log.focusable && !log.invokable && !log.clickable);
        assert_eq!(transcript.root.id(), transcript.id());
    });
}
