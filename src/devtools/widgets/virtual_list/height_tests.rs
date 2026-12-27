use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::{
    build::Widget,
    testing::{settled_semantic_snapshot, with_build_context},
    var::{KeyedList, ListPatch},
};

#[test]
fn row_heights_only_resolve_replaced_items_and_explicit_invalidation_resolves_all() {
    with_build_context(|ctx| {
        let rows = KeyedList::new((0..1000).map(|index| (index, 20.0_f32))).unwrap();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        area.content.attach_scroll_area(area.controller()).unwrap();
        area.content
            .items(&rows)
            .unwrap()
            .item_height_by(move |_, height| {
                count.set(count.get() + 1);
                *height
            })
            .unwrap()
            .bind_row(|_, _, _, _| Ok(()));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(calls.replace(0), 1000);
        rows.replace(900, 25.0).unwrap();
        rows.replace(900, 30.0).unwrap();
        rows.replace(2, 40.0).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            calls.replace(0),
            2,
            "only the final values of the two replaced rows need resolution"
        );
        assert_eq!(area.content.extent_index.item(3), Some((80.0, 20.0)));
        assert_eq!(area.content.content_height(), 20_030.0);
        area.content.invalidate_rows();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(calls.get(), 1000);
    });
}

#[test]
fn indexed_resolvers_follow_index_dependencies_after_insertion_and_move() {
    with_build_context(|ctx| {
        let rows = KeyedList::new([(10, 20.0_f32), (20, 30.0), (30, 40.0)]).unwrap();
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        area.content.attach_scroll_area(area.controller()).unwrap();
        area.content
            .items(&rows)
            .unwrap()
            .item_height_by(|index, height| *height + index as f32)
            .unwrap()
            .bind_row(|_, _, _, _| Ok(()));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        rows.apply([
            ListPatch::Insert {
                index: 0,
                key: 40,
                value: 50.0,
            },
            ListPatch::Move { key: 20, to: 3 },
        ])
        .unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        let expected = [50.0, 21.0, 42.0, 33.0];
        let mut top = 0.0;
        for (index, height) in expected.into_iter().enumerate() {
            assert_eq!(area.content.extent_index.item(index), Some((top, height)));
            top += height;
        }
        assert_eq!(area.content.content_height(), top);
    });
}

#[test]
fn measured_rows_keep_unaffected_offscreen_corrections_and_invalidate_replaced_content() {
    with_build_context(|ctx| {
        let rows = KeyedList::new((0..1000).map(|index| (index, 50.0_f32))).unwrap();
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        let scroll = area.controller();
        area.content
            .width(px(200.0))
            .attach_scroll_area(scroll.clone())
            .unwrap();
        area.content
            .items(&rows)
            .unwrap()
            .measured_item_height(20.0)
            .unwrap()
            .bind_row(|_, _, height, row| {
                row.min_height(px(*height));
                Ok(())
            });
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(area.content.extent_index.item(0).unwrap().1, 50.0);
        area.content.requested_scroll_offset.set(Some(4000.0));
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        rows.replace(900, 80.0).unwrap();
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            area.content.extent_index.item(0).unwrap().1,
            50.0,
            "an unrelated source update must preserve measured content above the viewport"
        );
        rows.replace(0, 60.0).unwrap();
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            area.content.extent_index.item(0).unwrap().1,
            20.0,
            "replaced offscreen content falls back to the estimate"
        );
        area.content.requested_scroll_offset.set(Some(0.0));
        gfx_ui::testing::settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(area.content.extent_index.item(0).unwrap().1, 60.0);
    });
}

#[test]
fn external_reactive_height_dependencies_invalidate_all_cached_rows() {
    with_build_context(|ctx| {
        let rows = KeyedList::new([(0, 20.0_f32), (1, 30.0)]).unwrap();
        let scale = DerivedCell::new(1.0_f32);
        let value = scale.clone();
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(200.0));
        area.content.attach_scroll_area(area.controller()).unwrap();
        area.content
            .items(&rows)
            .unwrap()
            .item_height_by(move |_, height| *height * value.get_val())
            .unwrap()
            .bind_row(|_, _, _, _| Ok(()));
        area.content.watch_invalidate(&scale).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        scale.set(2.0);
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(area.content.content_height(), 100.0);
        assert_eq!(area.content.extent_index.item(1), Some((40.0, 60.0)));
    });
}
