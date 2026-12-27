use gfx_ui::testing::with_build_context;

use super::*;

#[test]
fn disabled_controller_cannot_reopen_the_popup() {
    let open = StateCell::new(true);
    let enabled = StateCell::new(false);
    let controller = SelectController {
        open,
        enabled: enabled.clone(),
        highlighted: StateCell::new(None),
        selected: StateCell::new(Some(2)),
    };

    controller.close();
    controller.open();
    assert!(!controller.is_open());

    enabled.set(true);
    controller.open();
    assert!(controller.is_open());
    assert_eq!(controller.highlighted_index(), Some(2));
}

#[test]
fn default_model_is_unbound_and_has_product_facing_placeholder() {
    let model = SelectModel::default();
    assert!(model.selected.is_none());
    assert!(model.enabled.is_none());
    assert!(!model.placeholder.is_empty());
}

#[test]
fn default_scrollbar_geometry_forms_a_rounded_thumb() {
    let style = SelectStyle::default();
    assert!(style.scroll_bar.resting_thickness > 0.0);
    assert!(style.scroll_bar.min_thumb >= style.scroll_bar.resting_thickness);
    assert_eq!(
        style.scroll_bar.border_radius,
        style.scroll_bar.resting_thickness / 2.0
    );
}

#[test]
fn standard_rows_follow_a_runtime_panel_width_instead_of_freezing_the_authored_width() {
    with_build_context(|context| {
        let mut select = Select::<SelectRow>::build(context).unwrap();
        select
            .setup_styles(SelectStyle {
                width: 164.0,
                panel_padding: 4.0,
                panel_border_width: 1.0,
                ..SelectStyle::default()
            })
            .unwrap();

        assert_eq!(select.standard_row_style.min_width, 0.0);
    });
}
