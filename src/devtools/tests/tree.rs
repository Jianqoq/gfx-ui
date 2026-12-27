use super::*;

#[test]
fn short_widget_names_identify_the_outer_generic_type() {
    for (full, short) in [
        ("gfx_ui::elements::Rect", "Rect"),
        ("gfx_components::VirtualList<app::Row>", "VirtualList"),
        ("gfx_ui::DynSlot<app::List<app::Row>>", "DynSlot"),
        ("List<Row>", "List"),
        ("Rect", "Rect"),
    ] {
        assert_eq!(short_type_name(full), short);
    }
}

#[test]
fn element_key_is_stable_when_the_component_path_changes() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut original = selection(window_id, ElementId::new(15));
    let key = original.element_key();

    original.component_path = "Root.rows[9].title".to_owned();

    assert_eq!(original.element_key(), key);
}

#[test]
fn trace_key_is_stable_when_the_component_path_changes() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut original = selection(window_id, ElementId::new(15));
    let key = original.trace_key();

    original.component_path = "Root.rows[9].title".to_owned();

    assert_eq!(original.trace_key(), key);
}

#[test]
fn trace_key_distinguishes_component_and_root_that_share_an_element() {
    let window_id = PlatformWindowId::next().unwrap();
    let element_id = ElementId::new(15);
    let component = selection(window_id, element_id);
    let mut root = component.clone();
    root.trace_ordinal = 1;
    root.component_path = "Root.card.root".to_owned();

    assert_eq!(component.element_key(), root.element_key());
    assert_ne!(component.trace_key(), root.trace_key());
    assert!(!component.is_same_trace(&root));
}

#[test]
fn tree_reconciliation_keeps_the_exact_trace_when_layout_identity_is_shared() {
    let window_id = PlatformWindowId::next().unwrap();
    let element_id = ElementId::new(15);
    let mut component = selection(window_id, element_id);
    component.widget = "ScrollHorizontal".to_owned();
    component.component_path = "Root.scroll_h".to_owned();
    let mut concrete_root = selection(window_id, element_id);
    concrete_root.trace_ordinal = 1;
    concrete_root.widget = "Empty".to_owned();
    concrete_root.component_path = "Root.scroll_h.root".to_owned();
    let state = State::new(Some(concrete_root.clone()));
    let tree = DevtoolsTreeSnapshot {
        window_id,
        elements: vec![
            DevtoolsTreeElement {
                depth: 0,
                hidden: false,
                selection: component,
            },
            DevtoolsTreeElement {
                depth: 1,
                hidden: false,
                selection: concrete_root.clone(),
            },
        ],
    };

    reconcile_selection_from_tree(&state, &tree);

    assert_eq!(state.get_ref().as_ref(), Some(&concrete_root));
}

#[test]
fn cached_tree_resolves_pointer_targets_without_rebuilding_the_trace() {
    let window_id = PlatformWindowId::next().unwrap();
    let element_id = ElementId::new(15);
    let snapshot = DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: selection(window_id, element_id),
        }],
    };

    let hit = cached_tree_lookup(Some(&snapshot), window_id, Some(element_id), true);
    assert!(!hit.needs_rebuild);
    assert_eq!(
        hit.selection.as_ref().map(|selection| selection.element_id),
        Some(element_id)
    );

    let missing = cached_tree_lookup(Some(&snapshot), window_id, Some(ElementId::new(99)), true);
    assert!(missing.needs_rebuild);
    let blank = cached_tree_lookup(Some(&snapshot), window_id, None, true);
    assert!(!blank.needs_rebuild);
    assert!(blank.selection.is_none());

    let topology_changed = cached_tree_lookup(Some(&snapshot), window_id, Some(element_id), false);
    assert!(topology_changed.needs_rebuild);
    assert!(topology_changed.selection.is_none());
}

#[test]
fn removing_a_trace_row_does_not_select_a_different_row_with_the_same_layout_id() {
    let window_id = PlatformWindowId::next().unwrap();
    let id = ElementId::new(9);
    let replacement = selection(window_id, id);
    let tree = DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: replacement.clone(),
        }],
    };
    let mut component = replacement.clone();
    component.widget = "Card".to_owned();
    let mut previous_ordinal = replacement;
    previous_ordinal.trace_ordinal = 1;
    for removed in [component, previous_ordinal] {
        let state = State::new(Some(removed));

        reconcile_selection_from_tree(&state, &tree);

        assert!(state.get_ref().is_none());
    }
}
