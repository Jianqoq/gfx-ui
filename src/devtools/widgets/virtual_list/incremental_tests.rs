use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::var::State;
use gfx_ui::{
    build::Widget,
    testing::{settled_semantic_snapshot, with_build_context},
    var::{KeyedList, ListPatch},
};

#[test]
fn keyed_updates_only_bind_changed_visible_rows_and_explicit_invalidation_binds_all() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        let controller = area.controller();
        area.content
            .attach_scroll_area(controller)
            .unwrap()
            .item_height(20.0)
            .unwrap();
        let rows = KeyedList::new((0..1000).map(|index| (index, index))).unwrap();
        let bound = Rc::new(RefCell::new(Vec::new()));
        let seen = bound.clone();
        area.content
            .items(&rows)
            .unwrap()
            .bind_row(move |_, index, _, _| {
                seen.borrow_mut().push(index);
                Ok(())
            });
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        let active = area.content.active_row_count;
        assert!(active < 100);
        bound.borrow_mut().clear();
        rows.replace(900, 901).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert!(
            bound.borrow().is_empty(),
            "offscreen changes do not rebind resident rows"
        );
        rows.replace(2, 99).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(&*bound.borrow(), &[2]);
        bound.borrow_mut().clear();
        area.content.invalidate_rows();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(bound.borrow().len(), active);
        bound.borrow_mut().clear();
        rows.apply([ListPatch::Insert {
            index: 0,
            key: 1001,
            value: 1001,
        }])
        .unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(bound.borrow().len(), active);
    });
}

#[test]
fn requested_scroll_is_committed_before_the_child_scene_origin_in_the_same_frame() {
    use gfx_ui::semantics::SemanticRole;
    with_build_context(|ctx| {
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        let controller = area.controller();
        area.content
            .attach_scroll_area(controller.clone())
            .unwrap()
            .item_height(20.0)
            .unwrap();
        let rows = State::new((0..1000).collect::<Vec<_>>());
        area.content
            .items(&rows)
            .unwrap()
            .bind_row(|_, index, _, row| {
                row.semantic_role(SemanticRole::Row)
                    .accessible_name(index.to_string());
                Ok(())
            });
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        area.content.requested_scroll_offset.set(Some(400.0));
        let snapshot = settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        let row = snapshot
            .nodes
            .iter()
            .find(|node| node.name.as_deref() == Some("20"))
            .unwrap();
        assert_eq!(controller.offset().1, 400.0);
        assert_eq!(
            row.bounds.y,
            controller.viewport().unwrap().y,
            "scene coordinates must contain the current offset without a second frame"
        );
        assert_eq!(area.content.pending_scroll_offset, None);
    });
}
