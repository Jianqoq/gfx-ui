use gfx_ui::{
    build::Widget,
    elements::DynChildren,
    layout::StyleExt,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn grid_items_honor_reactive_inline_alignment_and_can_return_to_the_parent_default() {
    with_build_context(|ctx| {
        let alignment = StateCell::new(Some(align_end()));
        let source = alignment.clone();
        let mut grid = DynChildren::build(ctx).unwrap();
        grid.display(gfx_ui::lib::taffy::Display::Grid)
            .width(px(200.0))
            .justify_items(align_start());
        grid.handle()
            .push_with::<DynChildren, _>(move |item, _| {
                item.width(px(20.0))
                    .height(px(10.0))
                    .justify_self(&source)
                    .automation_id("item");
                Ok(())
            })
            .unwrap();
        let snapshot = settled_semantic_snapshot(&mut *grid, ctx, (200.0, 100.0)).unwrap();
        let item = snapshot.unique_node_by_automation_id("item").unwrap();
        let id = item.id;
        assert_eq!(item.bounds.x, 180.0);
        alignment.set(None);
        let snapshot = settled_semantic_snapshot(&mut *grid, ctx, (200.0, 100.0)).unwrap();
        assert_eq!(
            snapshot
                .unique_node_by_automation_id("item")
                .unwrap()
                .bounds
                .x,
            0.0
        );
        alignment.set(Some(align_center()));
        let snapshot = settled_semantic_snapshot(&mut *grid, ctx, (200.0, 100.0)).unwrap();
        let item = snapshot.unique_node_by_automation_id("item").unwrap();
        assert_eq!(item.bounds.x, 90.0);
        assert_eq!(item.id, id);
    });
}
