use super::*;
use crate::interaction::component_event::Focused;
fn snapshot(f: &mut Fixture, origin: FocusOrigin) -> Focused {
    f.scene.set_focused_state(f.outside, false);
    f.scene
        .focus_events(&f.tree, f.first, true, origin)
        .into_iter()
        .find_map(|event| {
            if let SceneEvent::Focused(event) = event {
                Some(event)
            } else {
                None
            }
        })
        .unwrap()
}
#[test]
fn focus_event_provenance_distinguishes_keyboard_direction_from_programmatic_focus() {
    let mut f = Fixture::new();
    let forward = snapshot(&mut f, FocusOrigin::KeyboardNavigation { reverse: false });
    let backward = snapshot(&mut f, FocusOrigin::KeyboardNavigation { reverse: true });
    let scripted = snapshot(&mut f, FocusOrigin::Programmatic);
    assert_eq!(
        forward.origin,
        FocusOrigin::KeyboardNavigation { reverse: false }
    );
    assert_eq!(
        backward.origin,
        FocusOrigin::KeyboardNavigation { reverse: true }
    );
    assert_eq!(scripted.origin, FocusOrigin::Programmatic);
    assert_ne!(
        forward, backward,
        "Tab and Shift+Tab must retain their actual origin despite equal focus visibility"
    );
    assert_ne!(
        forward, scripted,
        "a scripted move cannot masquerade as keyboard traversal"
    );
}
