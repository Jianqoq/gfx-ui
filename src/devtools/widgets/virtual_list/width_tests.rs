use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::{
    testing::{settled_semantic_snapshot, with_build_context},
    var::State,
};

// A binder can discover the content width while newly visible rows are being prepared.
#[test]
fn resize_preserves_width_updates_published_by_a_row_binder() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
        area.width(px(200.0)).height(px(100.0));
        let controller = area.controller();
        area.content
            .attach_scroll_area(controller)
            .unwrap()
            .item_height(20.0)
            .unwrap();
        let rows = State::new((0..100).collect::<Vec<_>>());
        area.content.items(&rows).unwrap();
        let width = StateCell::new(50.0);
        area.content.bind_item_width(&width).unwrap();
        let published = width.clone();
        area.content.bind_row = Some(Box::new(move |_, index, _| {
            if index >= 8 {
                published.set_if_changed(80.0);
            }
            Ok(())
        }));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 100.0)).unwrap();
        area.height(px(200.0));
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(width.get_val(), 80.0);
        for slot in area
            .content
            .slots
            .iter()
            .take(area.content.active_row_count)
        {
            assert_eq!(slot.row.get_size().0, 80.0);
        }
    });
}
