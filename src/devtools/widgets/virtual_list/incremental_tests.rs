use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::prelude::px;
use gfx_ui::{
    build::Widget,
    testing::{settled_semantic_snapshot, with_build_context},
    var::{KeyedList, ListPatch, State},
};
use std::cell::RefCell;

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
            .bind_items(&rows)
            .unwrap()
            .bind_row_indexed(move |_, index, _| {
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
fn a_rebind_requested_during_layout_survives_a_failed_retry() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(80.0));
        let owner = area.controller();
        let refresh = DerivedCell::new(false);
        area.content
            .attach_scroll_area(owner)
            .unwrap()
            .bind_items(&State::new(vec![0]))
            .unwrap()
            .watch_invalidate(&refresh)
            .unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();

        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        area.content.bind_row_indexed(move |_, _, _| {
            observed.set(observed.get() + 1);
            match observed.get() {
                1 => refresh.set(true),
                2 => return Err(anyhow::anyhow!("row temporarily unavailable").into()),
                _ => {}
            }
            Ok(())
        });
        // The row stays resident, so the next two passes only rebind if the list
        // keeps both the synchronous request and the work consumed by the failed pass.
        area.content.before_compute_layout(ctx, true).unwrap();
        assert!(area.content.before_compute_layout(ctx, true).is_err());
        area.content.before_compute_layout(ctx, true).unwrap();
        area.content.before_compute_layout(ctx, true).unwrap();
        assert_eq!(calls.get(), 3);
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
            .bind_items(&rows)
            .unwrap()
            .bind_row_indexed(|_, index, row| {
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
