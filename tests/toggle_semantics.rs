//! Toggle buttons publish pressed independently from checkbox checked and tab selection.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    semantics::SemanticRole,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn native_button_pressed_state_is_live_rebindable_and_clearable() {
    with_build_context(|ctx| {
        let mut button = Rect::build(ctx).unwrap();
        button
            .width(px(80.0))
            .height(px(32.0))
            .semantic_role(SemanticRole::Button)
            .automation_id("bold");
        button.on_activated(ctx, |_| Ok(()));
        let pressed = StateCell::new(false);
        button.semantic_pressed(&pressed);
        let snapshot = semantic_snapshot(button.as_mut(), ctx, (80.0, 32.0)).unwrap();
        let node = snapshot.unique_node_by_automation_id("bold").unwrap();
        assert_eq!(node.pressed, Some(false));
        assert_eq!(node.checked, None);
        assert_eq!(node.selected, None);
        assert!(node.focusable && node.invokable);
        pressed.set(true);
        let snapshot = semantic_snapshot(button.as_mut(), ctx, (80.0, 32.0)).unwrap();
        assert_eq!(
            snapshot
                .unique_node_by_automation_id("bold")
                .unwrap()
                .pressed,
            Some(true)
        );
        let replacement = StateCell::new(false);
        button.semantic_pressed(&replacement);
        pressed.set(false);
        pressed.set(true);
        let snapshot = semantic_snapshot(button.as_mut(), ctx, (80.0, 32.0)).unwrap();
        assert_eq!(
            snapshot
                .unique_node_by_automation_id("bold")
                .unwrap()
                .pressed,
            Some(false)
        );
        button.semantics_handle().clear_pressed();
        replacement.set(true);
        let snapshot = semantic_snapshot(button.as_mut(), ctx, (80.0, 32.0)).unwrap();
        assert_eq!(
            snapshot
                .unique_node_by_automation_id("bold")
                .unwrap()
                .pressed,
            None
        );
    });
}
