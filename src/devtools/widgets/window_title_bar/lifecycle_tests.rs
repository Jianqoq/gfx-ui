use gfx_ui::{build::Widget, testing::with_build_context};

#[test]
fn removing_widget_retires_owned_computations_without_event_setup() {
    with_build_context(|ctx| {
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.minimize_background.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.maximize_background.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.close_background.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.minimize_icon_draws.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.maximize_icon_draws.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        let output = widget.close_icon_draws.clone();
        crate::devtools::widgets::test_support::assert_owner_retires_state(
            widget.as_mut(),
            ctx,
            output,
        );
    });
}
