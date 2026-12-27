use super::*;
use crate::{interaction::mouse_handler::MouseButton, scene::scene::MouseDownState};
fn press(f: &mut Fixture, button: MouseButton) {
    f.scene.set_mouse_down_state(
        button,
        Some(MouseDownState {
            component_id: Some(f.outside),
            click_origin: None,
            x: 1.,
            y: 2.,
            button,
        }),
    );
}
#[test]
fn pointer_passthrough_preserves_the_live_trigger_press_when_its_modal_opens() {
    for button in [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::Other(8),
    ] {
        let mut f = Fixture::new();
        press(&mut f, button);
        f.open(FocusScopeOptions {
            pointer_passthrough: Some(f.outside),
            ..Default::default()
        });
        assert!(
            f.scene.mouse_down_scope_is_current(button),
            "{button:?} must keep the explicit live cutout press"
        );
        assert!(f.scene.handle_captured_pointer_move(&f.tree).is_none());
        let event = f.scene.handle_mouse_up(
            button,
            crate::input::ModifiersState::SHIFT,
            &[f.first],
            None,
        );
        assert!(
            matches!(event,SceneEvent::MouseUp(crate::interaction::component_event::MouseUp{press_target,released_over_target:false,cancelled:false,..}) if press_target==f.outside)
        );
    }
}
#[test]
fn an_old_invalidated_press_is_never_revived_by_a_later_cutout() {
    let mut f = Fixture::new();
    press(&mut f, MouseButton::Left);
    f.open(FocusScopeOptions::default());
    assert!(!f.scene.mouse_down_scope_is_current(MouseButton::Left));
    f.open(FocusScopeOptions {
        pointer_passthrough: Some(f.outside),
        ..Default::default()
    });
    assert!(!f.scene.mouse_down_scope_is_current(MouseButton::Left));
}
#[test]
fn disabled_cutouts_and_a_nested_modal_cannot_preserve_a_press_outside_the_effective_domain() {
    let mut f = Fixture::new();
    press(&mut f, MouseButton::Left);
    f.set_enabled(f.outside, false);
    f.open(FocusScopeOptions {
        pointer_passthrough: Some(f.outside),
        ..Default::default()
    });
    assert!(!f.scene.mouse_down_scope_is_current(MouseButton::Left));
    // A child portal can commit before its structural modal ancestor. Once the ancestor
    // enters, its missing cutout must cancel the child's formerly permitted external press.
    let mut f = Fixture::new();
    press(&mut f, MouseButton::Left);
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions {
            pointer_passthrough: Some(f.outside),
            ..Default::default()
        }
    ));
    assert!(f.scene.mouse_down_scope_is_current(MouseButton::Left));
    f.open(FocusScopeOptions::default());
    assert!(!f.scene.is_in_active_pointer_scope(&f.tree, f.outside));
    assert!(matches!(
        f.scene.handle_captured_pointer_move(&f.tree),
        Some(SceneEvent::MouseUp(
            crate::interaction::component_event::MouseUp {
                cancelled: true,
                ..
            }
        ))
    ));
}
