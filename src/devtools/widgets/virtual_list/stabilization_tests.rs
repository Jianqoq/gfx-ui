use super::VirtualList;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, settled_semantic_snapshot, with_build_context},
    var::State,
};

fn area(ctx: &mut BuildContext<'_>, items: &State<Vec<f32>>) -> Box<ScrollArea<VirtualList<Rect>>> {
    let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
    area.width(px(200.0)).height(px(800.0));
    let controller = area.controller();
    area.content
        .attach_scroll_area(controller)
        .unwrap()
        .item_height(20.0)
        .unwrap();
    area.content.bind_items(items).unwrap();
    area
}

// Root regression: a taller/shorter viewport did not change any materialized row, but
// VirtualList invalidated the whole application frame just because its height changed.
#[test]
fn height_resize_with_unchanged_rows_settles_in_one_pass() {
    for count in [0, 4] {
        with_build_context(|ctx| {
            let items = State::new(vec![20.0; count]);
            let mut area = area(ctx, &items);
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 800.0)).unwrap();
            let row_ids: Vec<_> = area
                .content
                .slots
                .iter()
                .map(|slot| slot.row.id())
                .collect();
            for height in [500.0, 180.0, 800.0, 800.5] {
                area.height(px(height));
                semantic_snapshot(area.as_mut(), ctx, (200.0, height))
                    .unwrap_or_else(|error| panic!("count={count}, height={height}: {error}"));
                assert_eq!(area.content.active_row_count, count);
                assert_eq!(
                    area.content
                        .slots
                        .iter()
                        .map(|slot| slot.row.id())
                        .collect::<Vec<_>>(),
                    row_ids
                );
                assert_eq!(area.controller().vertical_controller().max_offset(), 0.0);
            }
        });
    }
}

#[test]
fn changed_visible_rows_stabilize_before_presentation() {
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 100]);
        let mut area = area(ctx, &items);
        area.height(px(120.0));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 120.0)).unwrap();
        for height in [240.0, 0.0, 100.0] {
            area.height(px(height));
            assert!(semantic_snapshot(area.as_mut(), ctx, (200.0, height)).is_err());
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, height)).unwrap();
            if height == 0.0 {
                assert_eq!(area.content.active_row_count, 0);
            } else {
                let active = &area.content.slots[..area.content.active_row_count];
                assert!(active.len() >= (height / 20.0) as usize);
                assert_eq!(active[0].binding.index(), Some(0));
                for slot in active {
                    assert_eq!(slot.row.get_size().1, 20.0);
                }
            }
        }
    });
}

#[test]
fn viewport_width_change_updates_scroll_extent_before_presentation() {
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 4]);
        let mut area = area(ctx, &items);
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 800.0)).unwrap();
        for width in [140.0, 300.0] {
            area.width(px(width));
            assert!(semantic_snapshot(area.as_mut(), ctx, (width, 800.0)).is_err());
            settled_semantic_snapshot(area.as_mut(), ctx, (width, 800.0)).unwrap();
            assert_eq!(
                area.content.scroll_extent.get_size().0,
                area.controller().viewport().unwrap().width
            );
            assert_eq!(area.controller().viewport().unwrap().width, width);
        }
    });
}

#[test]
fn height_resize_inside_same_buffered_range_settles_in_one_pass() {
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 100]);
        let mut area = area(ctx, &items);
        area.height(px(121.0));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 121.0)).unwrap();
        let count = area.content.active_row_count;
        assert!(count < 100);
        area.height(px(122.0));
        semantic_snapshot(area.as_mut(), ctx, (200.0, 122.0)).unwrap();
        assert_eq!(area.content.active_row_count, count);
    });
}

#[test]
fn growing_viewport_repopulates_rows_at_clamped_scroll_offset() {
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 100]);
        let mut area = area(ctx, &items);
        area.height(px(100.0));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 100.0)).unwrap();
        area.controller()
            .vertical_controller()
            .set_offset(1900.0)
            .unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 100.0)).unwrap();
        area.height(px(500.0));
        assert!(semantic_snapshot(area.as_mut(), ctx, (200.0, 500.0)).is_err());
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 500.0)).unwrap();
        assert_eq!(area.controller().offset(), 1500.0);
        let active = &area.content.slots[..area.content.active_row_count];
        assert!(active[0].binding.index().unwrap() <= 75);
        assert_eq!(active.last().unwrap().binding.index(), Some(99));
    });
}

#[test]
fn changing_row_height_preserves_the_leading_row_and_intra_row_offset() {
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 100]);
        let mut area = area(ctx, &items);
        area.height(px(80.0));
        let size = (200.0, 80.0);
        settled_semantic_snapshot(area.as_mut(), ctx, size).unwrap();
        area.content.requested_scroll_offset.set(Some(45.0));
        settled_semantic_snapshot(area.as_mut(), ctx, size).unwrap();

        area.content.item_height(30.0).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, size).unwrap();
        assert_eq!(area.controller().offset(), 65.0);

        area.content.item_height(25.0).unwrap();
        area.content.requested_scroll_offset.set(Some(200.0));
        settled_semantic_snapshot(area.as_mut(), ctx, size).unwrap();
        assert_eq!(area.controller().offset(), 200.0);
    });
}

#[test]
fn index_scrolling_is_exposed_on_the_list_and_tracks_the_live_count() {
    use gfx_ui::build::ElementSetup;
    with_build_context(|ctx| {
        let items = State::new(vec![20.0; 3]);
        let mut area = area(ctx, &items);
        area.content.bg.automation_id("index-owner");
        area.content.setup_events(ctx, ()).unwrap();
        for count in [3, 1, 0, 8] {
            items.set(vec![20.0; count]);
            let snapshot = settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 800.0)).unwrap();
            let node = snapshot
                .unique_node_by_automation_id("index-owner")
                .unwrap();
            assert!(node.index_scrollable);
            assert_eq!(node.item_count, Some(count));
        }
    });
}
