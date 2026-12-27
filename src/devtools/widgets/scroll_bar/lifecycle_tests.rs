use gfx_ui::{build::Widget, elements::ScrollBarY, testing::with_build_context};

#[test]
fn attached_scrollbar_owns_all_three_checked_outputs_without_event_setup() {
    with_build_context(|ctx| {
        for index in 0..2 {
            let mut bar = ScrollBarY::build(ctx).unwrap();
            let visual = super::ScrollBarVisual::attach(bar.as_mut(), ctx).unwrap();
            let output = [visual.color.clone(), visual.track_color.clone()][index].clone();
            crate::devtools::widgets::test_support::assert_cell_owner_retires(
                bar.as_mut(),
                ctx,
                output,
            );
        }
        let mut bar = ScrollBarY::build(ctx).unwrap();
        let visual = super::ScrollBarVisual::attach(bar.as_mut(), ctx).unwrap();
        crate::devtools::widgets::test_support::assert_cell_owner_retires(
            bar.as_mut(),
            ctx,
            visual.paint_thickness.clone(),
        );
    });
}

#[test]
fn attaching_visuals_to_a_removed_scrollbar_returns_an_error() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.drop_widget(ctx).unwrap();
        assert!(super::ScrollBarVisual::attach(bar.as_mut(), ctx).is_err());
    });
}
