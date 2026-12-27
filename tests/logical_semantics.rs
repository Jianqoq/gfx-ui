//! Real retained widgets: a composite owns metadata even before a popup was ever painted.
use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    layout::{PaintVisibility, StyleExt},
    macros::component,
    prelude::*,
    semantics::{AutomationBounds, SemanticChildren, SemanticRole},
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
use std::{cell::RefCell, rc::Rc};
#[component(hierarchy:root {popup {option second} other})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    popup: Rect,
    #[child]
    option: Rect,
    #[child]
    second: Rect,
    #[child]
    other: Rect,
}
fn setup(ctx: &mut BuildContext) -> Box<Scene> {
    let mut s = Scene::build(ctx).unwrap();
    s.root
        .width(px(200.))
        .height(px(160.))
        .semantic_role(SemanticRole::ComboBox)
        .automation_id("owner");
    s.popup
        .width(px(120.))
        .height(px(80.))
        .flex_direction(flex_column())
        .visible(false)
        .semantic_role(SemanticRole::MenuListPopup)
        .automation_id("popup");
    for (row, name) in [(&mut s.option, "one"), (&mut s.second, "two")] {
        row.width(px(100.))
            .height(px(25.))
            .semantic_role(SemanticRole::MenuListOption)
            .automation_id(name)
            .accessible_name(name);
        row.on_activated(ctx, |_| Ok(()));
    }
    s.other
        .width(px(20.))
        .height(px(20.))
        .semantic_role(SemanticRole::Button)
        .automation_id("other");
    let refs = [s.option.semantic_node_ref(), s.second.semantic_node_ref()];
    s.popup.semantics_handle().set_logical_children(refs);
    let popup = s.popup.semantic_node_ref();
    s.root.semantics_handle().set_logical_children([popup]);
    s
}
#[test]
fn logical_children_expose_never_painted_rows_without_stale_bounds_or_input_capabilities() {
    with_build_context(|ctx| {
        let mut s = setup(ctx);
        s.popup
            .semantics_handle()
            .set_active_descendant(s.option.id());
        s.option.semantic_value("one");
        s.option.on_set_value_requested(ctx, |_| Ok(()));
        let snapshot = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let owner = snapshot.unique_node_by_automation_id("owner").unwrap();
        let popup = snapshot.unique_node_by_automation_id("popup").unwrap();
        let option = snapshot.unique_node_by_automation_id("one").unwrap();
        assert_eq!(owner.children, [popup.id]);
        assert_eq!(popup.children.len(), 2);
        assert_eq!(popup.active_descendant, Some(option.id));
        assert_eq!(option.parent, Some(popup.id));
        assert_eq!(option.bounds, AutomationBounds::default());
        assert!(!option.visible);
        assert!(!option.clickable && !option.invokable && !option.focusable);
        assert!(
            !option.value_settable,
            "hidden logical metadata must not authorize a native value setter"
        );
        let identity = option.id;
        s.popup.visible(true);
        let snapshot = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let option = snapshot.unique_node_by_automation_id("one").unwrap();
        assert_eq!(option.id, identity);
        assert!(option.visible && option.invokable && option.clickable && option.value_settable);
        assert!(option.bounds.center().is_some());
        s.popup.visible(false);
        let snapshot = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let option = snapshot.unique_node_by_automation_id("one").unwrap();
        assert_eq!(option.id, identity);
        assert_eq!(option.bounds, AutomationBounds::default());
        assert!(!option.invokable);
    });
}
#[test]
fn retained_logical_children_keep_identity_when_their_boxes_stop_painting() {
    with_build_context(|ctx| {
        let mut s = setup(ctx);
        s.popup.visible(true);
        let visible = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let original = visible.unique_node_by_automation_id("one").unwrap();
        assert!(original.visible && original.invokable);

        s.popup.paint_visibility(PaintVisibility::Hidden);
        let hidden = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let popup = hidden.unique_node_by_automation_id("popup").unwrap();
        let option = hidden.unique_node_by_automation_id("one").unwrap();
        assert_eq!(option.id, original.id);
        assert_eq!(option.parent, Some(popup.id));
        assert_eq!(option.bounds, AutomationBounds::default());
        assert!(!option.visible && !option.invokable);
        assert_eq!(s.option.get_base().get_size(), (100., 25.));
    });
}
#[test]
fn logical_children_read_live_state_and_order_without_layout_rebuilds() {
    with_build_context(|ctx| {
        let mut s = setup(ctx);
        let selected = StateCell::new(false);
        s.option.semantic_selected(&selected);
        let refs = Rc::new(RefCell::new(vec![
            s.option.semantic_node_ref(),
            s.second.semantic_node_ref(),
        ]));
        let source = refs.clone();
        s.popup
            .semantics_handle()
            .set_logical_children(SemanticChildren::computed(move || source.borrow().clone()));
        let a = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        let id = a.unique_node_by_automation_id("one").unwrap().id;
        assert_eq!(a.node(id).unwrap().selected, Some(false));
        selected.set(true);
        refs.borrow_mut().reverse();
        let b = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert_eq!(b.node(id).unwrap().selected, Some(true));
        assert_eq!(
            b.unique_node_by_automation_id("popup").unwrap().children[1],
            id
        );
        assert!(!ctx.tree.is_dirty(s.id()).unwrap());
    });
}
#[test]
fn logical_children_reject_duplicate_self_foreign_detached_and_retired_references() {
    with_build_context(|ctx| {
        let mut s = setup(ctx);
        let other = s.other.semantic_node_ref();
        let self_ref = s.popup.semantic_node_ref();
        let one = s.option.semantic_node_ref();
        let retired = {
            let mut row = Rect::build(ctx).unwrap();
            row.semantic_node_ref()
        };
        s.popup.semantics_handle().set_logical_children([
            one.clone(),
            one,
            other,
            self_ref,
            retired,
        ]);
        let a = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert_eq!(
            a.unique_node_by_automation_id("popup")
                .unwrap()
                .children
                .len(),
            1
        );
        // Detachment can precede widget destruction: source identity must already be withdrawn.
        ctx.tree
            .set_children(s.popup.id(), &[s.second.id()])
            .unwrap();
        let b = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert!(b.unique_node_by_automation_id("one").is_none());
    });
}
#[test]
fn logical_children_do_not_expose_hidden_owners_or_explicitly_excluded_rows() {
    with_build_context(|ctx| {
        let mut s = setup(ctx);
        s.option.exclude_from_semantics();
        let a = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert!(a.unique_node_by_automation_id("one").is_none());
        assert!(a.unique_node_by_automation_id("two").is_some());
        s.root.visible(false);
        let b = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert!(b.nodes.is_empty());
        s.root.visible(true);
        s.root.semantics_handle().clear_logical_children();
        let c = semantic_snapshot(s.as_mut(), ctx, (200., 160.)).unwrap();
        assert!(c.unique_node_by_automation_id("popup").is_none());
        assert!(c.unique_node_by_automation_id("other").is_some());
    });
}
