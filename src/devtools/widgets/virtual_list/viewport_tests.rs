use gfx_ui::{
    build::Widget,
    layout::StyleExt,
    prelude::px,
    testing::{settled_semantic_snapshot, with_build_context},
    var::State,
};

// Regression: helpers sized from the previous viewport counted as content overflow on shrink.
// Exercise the same ScrollArea/VirtualListBox path used by the application's instrument list.

fn measured_area(
    ctx: &mut gfx_ui::build::BuildContext,
) -> Box<
    crate::devtools::widgets::scroll_area::ScrollArea<super::VirtualList<gfx_ui::elements::Rect>>,
> {
    let mut area = crate::devtools::widgets::scroll_area::ScrollArea::<
        super::VirtualList<gfx_ui::elements::Rect>,
    >::build(ctx)
    .unwrap();
    area.width(px(200.0)).height(px(200.0));
    let controller = area.controller();
    area.content
        .attach_scroll_area(controller)
        .unwrap()
        .width(px(200.0))
        .measured_item_height(20.0)
        .unwrap();
    area
}

#[test]
fn hidden_measured_rows_preserve_estimates_until_visible_and_can_reopen() {
    with_build_context(|ctx| {
        let mut host = measured_area(ctx);
        host.display(gfx_ui::lib::taffy::Display::None);
        let items = State::new(vec![40.0]);
        host.content
            .items(&items)
            .unwrap()
            .bind_row(|_, _, height, row| {
                row.min_height(px(*height));
                Ok(())
            });
        settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(host.content.extent_index.item(0).unwrap().1, 20.0);
        for height in [40.0, 60.0] {
            host.display(gfx_ui::lib::taffy::Display::Flex);
            settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
            assert_eq!(host.content.extent_index.item(0).unwrap().1, height);
            host.display(gfx_ui::lib::taffy::Display::None);
            settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
            assert_eq!(host.content.extent_index.item(0).unwrap().1, height);
            items.set(vec![60.0]);
            settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
            assert_eq!(host.content.extent_index.item(0).unwrap().1, 20.0);
        }
    });
}

// Regression: consumers need corrected intrinsic extents during frame stabilization, not a
// native layout event after presentation, to size compact scrolling surfaces without blank space.
#[test]
fn published_content_height_tracks_measurements_and_source_resets() {
    with_build_context(|ctx| {
        let mut host = measured_area(ctx);
        let items = State::new(vec![40.0]);
        let extent = gfx_ui::var::StateCell::new(0.0);
        host.content.bind_content_height(&extent).unwrap();
        host.content
            .items(&items)
            .unwrap()
            .bind_row(|_, _, height, row| {
                row.min_height(px(*height));
                Ok(())
            });
        for (values, expected) in [(vec![40.0], 40.0), (vec![60.0, 80.0], 140.0), (vec![], 0.0)] {
            items.set(values);
            settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
            assert_eq!(extent.get_val(), expected);
            assert_eq!(extent.get_val(), host.content.content_height());
        }
        host.display(gfx_ui::lib::taffy::Display::None);
        items.set(vec![60.0, 80.0]);
        settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            extent.get_val(),
            40.0,
            "hidden layouts publish valid estimates"
        );
    });
}
