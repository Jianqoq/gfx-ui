//! External components retain authored state bindings underneath ancestor placement rules.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
#[component(hierarchy:root {child})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    child: Rect,
}
#[test]
fn owned_child_alignment_restores_a_live_widget_binding_and_native_identity() {
    with_build_context(|c| {
        let mut s = Scene::build(c).unwrap();
        s.root
            .width(px(200.))
            .height(px(80.))
            .flex_direction(flex_column());
        let align = StateCell::new(Some(align_start()));
        s.child.width(px(20.)).height(px(20.)).align_self(&align);
        settled_semantic_snapshot(s.as_mut(), c, (200., 80.)).unwrap();
        let id = s.child.id();
        c.set_child_alignments(s.root.as_ref(), [(id, Some(align_end()))])
            .unwrap();
        settled_semantic_snapshot(s.as_mut(), c, (200., 80.)).unwrap();
        assert_eq!(c.tree.node(id).unwrap().layout().location.x, 180.);
        align.set(Some(align_stretch()));
        settled_semantic_snapshot(s.as_mut(), c, (200., 80.)).unwrap();
        assert_eq!(
            c.tree.node(id).unwrap().style().align_self,
            Some(align_end())
        );
        c.set_child_alignments(s.root.as_ref(), []).unwrap();
        settled_semantic_snapshot(s.as_mut(), c, (200., 80.)).unwrap();
        assert_eq!(
            c.tree.node(id).unwrap().style().align_self,
            Some(align_stretch())
        );
        assert_eq!(id, s.child.id());
        assert_eq!(c.tree.node(id).unwrap().layout().location.x, 0.);
    });
}
#[test]
fn owned_child_alignment_rejects_a_foreign_window_before_any_changes() {
    let foreign = with_build_context(|c| Rect::build(c).unwrap());
    with_build_context(|c| {
        let own = Rect::build(c).unwrap();
        let before = c.tree.node(own.id()).unwrap().style().clone();
        assert!(c.set_child_alignments(foreign.as_ref(), []).is_err());
        assert_eq!(c.tree.node(own.id()).unwrap().style(), &before);
    });
}
