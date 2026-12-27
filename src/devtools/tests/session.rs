use super::*;

#[test]
fn selecting_an_element_keeps_continuous_inspection_active() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let selected = selection(window_id, ElementId::new(12));
    session.set_inspecting(true);

    session.select(selected.clone());

    assert!(session.is_inspecting());
    assert_eq!(
        session.selection_state().get_ref().as_ref(),
        Some(&selected)
    );
}

#[test]
fn registering_a_target_wakes_it_only_when_the_session_is_active() {
    let session = DevtoolsSession::new();
    session.set_inspecting(false);
    let inactive_signal = Rc::new(Cell::new(false));
    session.register_target_wake(
        PlatformWindowId::next().unwrap(),
        TargetWake {
            window: ArcWeak::new(),
            redraw_signal: Rc::downgrade(&inactive_signal),
        },
    );
    assert!(!inactive_signal.get());

    session.set_inspecting(true);
    let active_signal = Rc::new(Cell::new(false));
    session.register_target_wake(
        PlatformWindowId::next().unwrap(),
        TargetWake {
            window: ArcWeak::new(),
            redraw_signal: Rc::downgrade(&active_signal),
        },
    );
    assert!(active_signal.get());
}

#[test]
fn repeated_selection_commits_advance_the_revision_without_metadata_refreshes() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let selected = selection(window_id, ElementId::new(12));
    let revision = session.selection_revision_state();

    session.select(selected.clone());
    session.select(selected.clone());
    assert_eq!(revision.get_val(), 2);

    session.inner.selected.set(Some(selected));
    assert_eq!(revision.get_val(), 2);
}

#[test]
fn selected_and_hovered_overlays_are_projected_independently() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let selected = selection(window_id, ElementId::new(12));
    let mut hovered = selection(window_id, ElementId::new(13));
    hovered.bounds = [8.0, 10.0, 60.0, 22.0];
    session.inner.selected.set(Some(selected.clone()));
    session.inner.hovered.set(Some(hovered.clone()));
    session.set_inspecting(true);

    let overlays = session.overlays_for(window_id);

    assert_eq!(overlays.len(), 2);
    assert_eq!(overlays[0].bounds, selected.bounds);
    assert!(matches!(overlays[0].kind, OverlayKind::Selected));
    assert_eq!(overlays[1].bounds, hovered.bounds);
    assert!(matches!(overlays[1].kind, OverlayKind::Hovered));
}

#[test]
fn deactivating_inspection_clears_transient_projection_state() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let selected = selection(window_id, ElementId::new(12));
    session.inner.selected.set(Some(selected.clone()));
    session.inner.hovered.set(Some(selected.clone()));
    session.set_tree(DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: selected,
        }],
    });
    let revision = session.selection_revision_state();

    session.deactivate();

    assert!(!session.is_inspecting());
    assert!(session.hovered_state().get_ref().is_none());
    assert!(session.selection_state().get_ref().is_none());
    assert!(session.tree_state().get_ref().is_none());
    assert!(session.overlays_for(window_id).is_empty());
    assert_eq!(revision.get_val(), 1);
}

#[test]
fn cancelling_input_clears_devtools_press_ownership() {
    let mut target = DevtoolsTargetState {
        session: DevtoolsSession::new(),
        window_id: PlatformWindowId::next().unwrap(),
        consumed_primary_press: true,
        tree_generation: None,
        trace_structure: None,
        style_override_work: Vec::new(),
    };

    target.cancel_primary_press();

    assert!(!target.primary_released());
}
