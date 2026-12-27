use gfx_ui::{build::Widget, elements::ScrollBarY, testing::with_build_context};

#[test]
fn attached_scrollbar_owns_all_three_checked_outputs_without_event_setup() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        let visual = super::ScrollBarVisual::attach(bar.as_mut(), ctx).unwrap();
        crate::devtools::widgets::test_support::assert_owner_retires(
            &[&visual.color, &visual.track_color, &visual.paint_thickness],
            bar.as_mut(),
            ctx,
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
