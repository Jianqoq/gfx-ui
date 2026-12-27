use gfx_ui::{build::Widget, testing::with_build_context};

#[test]
fn removing_widget_retires_owned_computations_without_event_setup() {
    with_build_context(|ctx| {
        let mut widget = super::WindowTitleBar::build(ctx).unwrap();
        crate::devtools::widgets::test_support::assert_owner_retires(
            &[
                &widget.minimize_background.clone(),
                &widget.maximize_background.clone(),
                &widget.close_background.clone(),
                &widget.minimize_icon_draws.clone(),
                &widget.maximize_icon_draws.clone(),
                &widget.close_icon_draws.clone(),
            ],
            widget.as_mut(),
            ctx,
        );
    });
}
