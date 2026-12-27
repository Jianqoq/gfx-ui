use super::*;

fn requests(event: Option<SceneEvent>) -> Vec<(ElementId, DismissSource)> {
    fn collect(event: SceneEvent, result: &mut Vec<(ElementId, DismissSource)>) {
        match event {
            SceneEvent::DismissRequested(e) => result.push((e.id, e.source)),
            SceneEvent::MultiEvent(events) => {
                for event in events {
                    collect(event, result);
                }
            }
            _ => {}
        }
    }
    let mut result = Vec::new();
    if let Some(event) = event {
        collect(event, &mut result);
    }
    result
}
fn dismissing() -> FocusScopeOptions {
    FocusScopeOptions {
        dismiss_on_focus_out: true,
        ..nonmodal()
    }
}

#[test]
fn focus_out_is_delivered_after_real_focus_ownership_changes_without_retiring_the_scope() {
    let mut f = Fixture::new();
    f.open(dismissing());
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    let event = f.scene.take_pending_focus_event(&f.tree).unwrap();
    let SceneEvent::MultiEvent(events) = &event else {
        panic!("expected ordered focus events")
    };
    assert_eq!(events.len(), 3);
    assert!(matches!(events[0], SceneEvent::Blurred(e) if e.id == f.first));
    assert!(matches!(events[1], SceneEvent::Focused(e) if e.id == f.other));
    assert_eq!(
        requests(Some(event)),
        vec![(
            f.popup,
            DismissSource::FocusOut {
                origin: FocusOrigin::Programmatic
            }
        )]
    );
    assert_eq!(f.scene.focused_component, Some(f.other));
    assert_eq!(
        f.scene.top_focus_scope_root(&f.tree),
        Some(f.popup),
        "dismissal is cancelable by its owner"
    );
    assert_eq!(f.scene.take_pending_focus_event(&f.tree), None);
}
#[test]
fn focus_out_ignores_internal_moves_modality_updates_clear_and_initially_preserved_external_focus()
{
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Preserve,
        ..dismissing()
    });
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.first, true)
    );
    f.flush();
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.last, false)
    );
    assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    assert!(f.scene.request_clear_focus());
    assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    assert_eq!(f.scene.focused_component, None);
}
#[test]
fn focus_out_applies_to_tab_and_pointer_focus_without_synthesizing_another_focus_transaction() {
    let mut f = Fixture::new();
    f.open(dismissing());
    f.scene
        .request_focus_with_visibility(&f.tree, f.nested_button, true);
    f.flush();
    let event = f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(
        requests(Some(event)),
        vec![(
            f.popup,
            DismissSource::FocusOut {
                origin: FocusOrigin::KeyboardNavigation { reverse: false }
            }
        )]
    );
    assert_eq!(f.scene.focused_component, Some(f.outside));
    f.scene
        .request_focus_with_visibility(&f.tree, f.first, true);
    f.flush();
    let events = f
        .scene
        .focus_events(&f.tree, f.other, false, FocusOrigin::Pointer);
    assert_eq!(
        requests(Some(SceneEvent::MultiEvent(events))),
        vec![(
            f.popup,
            DismissSource::FocusOut {
                origin: FocusOrigin::Pointer
            }
        )]
    );
    assert_eq!(f.scene.focused_component, Some(f.other));
    assert!(!f.scene.focus_visible);
}
#[test]
fn focus_out_can_be_disabled_live_and_suspension_releases_it() {
    for suspend in [false, true] {
        let mut f = Fixture::new();
        f.open(dismissing());
        if suspend {
            f.scene
                .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::None);
        } else {
            f.scene
                .activate_focus_scope_with_options(&f.tree, f.popup, nonmodal());
        }
        assert!(
            f.scene
                .request_focus_with_visibility(&f.tree, f.other, true)
        );
        assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    }
}
#[test]
fn the_top_scope_shields_parents_and_only_its_own_focus_out_request_is_emitted() {
    let mut f = Fixture::new();
    f.open(dismissing());
    f.scene
        .activate_focus_scope_with_options(&f.tree, f.nested, nonmodal());
    f.flush();
    f.scene
        .request_focus_with_visibility(&f.tree, f.other, true);
    assert!(requests(f.scene.take_pending_focus_event(&f.tree)).is_empty());
    f.scene
        .request_focus_with_visibility(&f.tree, f.nested_button, true);
    f.flush();
    f.scene
        .activate_focus_scope_with_options(&f.tree, f.nested, dismissing());
    f.scene
        .request_focus_with_visibility(&f.tree, f.first, true);
    assert_eq!(
        requests(f.scene.take_pending_focus_event(&f.tree)),
        vec![(
            f.nested,
            DismissSource::FocusOut {
                origin: FocusOrigin::Programmatic
            }
        )]
    );
}

#[test]
fn reverse_tab_reports_navigation_direction_separately_from_focus_visibility() {
    let mut f = Fixture::new();
    f.open(dismissing());
    let event = f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(
        requests(Some(event)),
        vec![(
            f.popup,
            DismissSource::FocusOut {
                origin: FocusOrigin::KeyboardNavigation { reverse: true }
            }
        )]
    );
}
