use gfx_ui::{build::Widget, testing::with_build_context};

#[test]
fn removing_widget_retires_owned_computations_without_event_setup() {
    with_build_context(|ctx| {
        let mut widget = super::ComboBoxRow::build(ctx).unwrap();
        let output = widget.visual.clone();
        crate::devtools::widgets::test_support::assert_cell_owner_retires(
            widget.as_mut(),
            ctx,
            output,
        );
    });
}
