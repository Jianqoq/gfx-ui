use super::*;
use gfx_ui::var::batch;
use std::{cell::RefCell, rc::Rc};

fn measured(list: f32, chrome: f64, maximum: Option<f32>) -> DropdownPanelState {
    let state = DropdownPanelState::new(StateCell::new(0.0), StateCell::new(0.0));
    state.set_max_height(maximum).unwrap();
    measure(&state, list, chrome).unwrap();
    state
}

fn measure(state: &DropdownPanelState, list: f32, chrome: f64) -> anyhow::Result<()> {
    let geometry = state.prepare_geometry(list, chrome)?;
    state.commit_geometry(
        geometry,
        position(state.bg_x.get_val(), state.bg_y.get_val()),
    );
    Ok(())
}

#[test]
fn preparing_a_measurement_publishes_neither_dimensions_nor_position() {
    let state = DropdownPanelState::new(StateCell::new(10.0), StateCell::new(20.0));
    let geometry = state.prepare_geometry(100.0, 12.0).unwrap();
    assert_eq!(geometry.panel_height(), 112.0);
    assert_eq!(state.bg_h.get_val(), Dimension::auto());
    assert_eq!(state.scroll_viewport_dimension.get_val(), Dimension::auto());
    assert_eq!((state.bg_x.get_val(), state.bg_y.get_val()), (10.0, 20.0));
    state.commit_geometry(geometry, position(40.0, 60.0));
    assert_eq!(
        state.scroll_viewport_dimension.get_val(),
        Dimension::length(100.0)
    );
    assert_eq!((state.bg_x.get_val(), state.bg_y.get_val()), (40.0, 60.0));
}

#[test]
fn first_measurement_distinguishes_intrinsic_layout_from_measured_zero() {
    let state = DropdownPanelState::new(StateCell::new(0.0), StateCell::new(0.0));
    state.set_max_height(Some(160.0)).unwrap();
    assert_eq!(state.bg_h.get_val(), Dimension::auto());
    assert_eq!(state.scroll_viewport_dimension.get_val(), Dimension::auto());
    measure(&state, 0.0, 0.0).unwrap();
    assert_eq!(state.bg_h.get_val(), Dimension::length(0.0));
    assert_eq!(
        state.scroll_viewport_dimension.get_val(),
        Dimension::length(0.0)
    );
    assert_eq!(state.viewport_height(), 0.0);
    measure(&state, 0.0, 0.0).unwrap();
}

#[test]
fn invalid_measurements_leave_the_complete_accepted_geometry_unchanged() {
    let state = measured(100.0, 12.0, Some(160.0));
    state.progress.set(0.5);
    let accepted = state.geometry.get_val();
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        assert!(measure(&state, invalid, 12.0).is_err());
        assert!(measure(&state, 100.0, f64::from(invalid)).is_err());
        assert_eq!(state.geometry.get_val(), accepted);
        assert_eq!(state.bg_h.get_val(), Dimension::length(112.0));
        assert_eq!(state.viewport_height(), 100.0);
    }
    measure(&state, 160.0, 12.0).unwrap();
    assert_eq!(state.panel_height(), 160.0);
    assert_eq!(state.viewport_height(), 148.0);
    assert_eq!(state.bg_h.get_val(), Dimension::length(160.0));
}

#[test]
fn maximum_changes_recompute_geometry_and_invalid_values_do_not_publish() {
    let state = measured(240.0, 12.0, Some(160.0));
    state.progress.set(0.5);
    let accepted = state.geometry.get_val();
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        assert!(state.set_max_height(Some(invalid)).is_err());
        assert_eq!(state.geometry.get_val(), accepted);
    }
    state.set_max_height(None).unwrap();
    assert_eq!(state.panel_height(), 252.0);
    assert_eq!(state.viewport_height(), 240.0);
    assert_eq!(state.bg_h.get_val(), Dimension::length(252.0));
    assert_eq!(
        state.transform.get_val(),
        Affine::scale_non_uniform(1.0, 0.9)
    );
}

#[test]
fn finite_large_measurements_are_capped_before_narrowing_to_layout_dimensions() {
    let state = measured(20.0, 0.0, Some(160.0));
    measure(&state, f32::MAX, 4.0 * f64::from(f32::MAX)).unwrap();
    assert_eq!(state.panel_height(), 160.0);
    assert_eq!(state.viewport_height(), 0.0);
    let accepted = state.geometry.get_val();
    assert!(state.set_max_height(None).is_err());
    assert_eq!(state.geometry.get_val(), accepted);
    measure(&state, 8.0, 2.0).unwrap();
    state.set_max_height(None).unwrap();
    assert_eq!(state.panel_height(), 10.0);
    assert_eq!(state.viewport_height(), 8.0);

    let uncapped = measured(8.0, 2.0, None);
    let accepted = uncapped.geometry.get_val();
    assert!(measure(&uncapped, f32::MAX, f64::from(f32::MAX)).is_err());
    assert_eq!(uncapped.geometry.get_val(), accepted);
}

#[test]
fn content_chrome_and_cap_define_one_fixed_viewport_throughout_motion() {
    for (list, chrome, maximum, panel, viewport) in [
        (50.0, 12.0, Some(200.0), 62.0, 50.0),
        (240.0, 12.0, Some(160.0), 160.0, 148.0),
        (50.0, 12.0, Some(0.0), 0.0, 0.0),
        (50.0, 200.0, Some(160.0), 160.0, 0.0),
    ] {
        let state = measured(list, chrome, maximum);
        assert_eq!(state.panel_height(), panel);
        for progress in [0.0_f32, 0.25, 0.5, 1.0] {
            state.progress.set(progress);
            assert_eq!(state.bg_h.get_val(), Dimension::length(panel));
            assert_eq!(state.viewport_height(), viewport);
            assert_eq!(
                state.transform.get_val(),
                Affine::scale_non_uniform(1.0, 0.8 + 0.2 * f64::from(progress))
            );
        }
    }
}

#[test]
fn changed_measurement_preserves_progress_and_observers_see_coherent_projections() {
    let state = measured(100.0, 12.0, Some(160.0));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let observations = observed.clone();
    let (height, transform, viewport, x, y) = (
        state.bg_h.clone(),
        state.transform.clone(),
        state.scroll_viewport_dimension.clone(),
        state.bg_x.clone(),
        state.bg_y.clone(),
    );
    let _watch = state.geometry.watch(move |_| {
        observations.borrow_mut().push((
            height.get_val(),
            transform.get_val(),
            viewport.get_val(),
            x.get_val(),
            y.get_val(),
        ))
    });
    batch(|| {
        state.progress.set(0.5);
        let geometry = state.prepare_geometry(240.0, 12.0).unwrap();
        state.commit_geometry(geometry, position(40.0, -20.0));
    });
    assert_eq!(state.progress.get_val(), 0.5);
    assert_eq!(
        &*observed.borrow(),
        &[(
            Dimension::length(160.0),
            Affine::translate((40.0, -20.0)) * Affine::scale_non_uniform(1.0, 0.9),
            Dimension::length(148.0),
            40.0,
            -20.0,
        )]
    );
    measure(&state, 240.0, 12.0).unwrap();
    assert_eq!(observed.borrow().len(), 1);
}

#[test]
fn maximum_finite_panel_has_finite_animation_outputs_at_both_endpoints() {
    let state = measured(f32::MAX, 0.0, None);
    for progress in [0.0_f32, 0.5, 1.0] {
        state.progress.set(progress);
        assert_eq!(state.bg_h.get_val(), Dimension::length(f32::MAX));
        assert_eq!(
            state.transform.get_val(),
            Affine::scale_non_uniform(1.0, 0.8 + 0.2 * f64::from(progress))
        );
    }
}

fn position(x: f64, y: f64) -> crate::devtools::widgets::dropdown_panel::PanelPosition {
    crate::devtools::widgets::dropdown_panel::PanelPosition {
        translation: (x, y),
        placement: PopoverPlacement::BottomStart,
    }
}
