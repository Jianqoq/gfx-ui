use super::*;

#[test]
fn geometryless_live_selections_refresh_their_layout_style() {
    for display in [taffy::Display::Flex, taffy::Display::None] {
        let window_id = PlatformWindowId::next().unwrap();
        let mut tree = LayoutTree::new();
        let id = tree
            .new_leaf(Style {
                display: display.into(),
                flex_grow: 4.0.into(),
                ..Style::default()
            })
            .unwrap();
        let selected = State::new(Some(selection(window_id, id)));

        refresh_geometry(&selected, window_id, &tree, &FxHashMap::default()).unwrap();

        assert_eq!(
            selected
                .get_ref()
                .as_ref()
                .unwrap()
                .computed
                .value(DevtoolsLayoutProperty::FlexGrow),
            Some(DevtoolsLayoutValue::new(4.0, DevtoolsLayoutUnit::Unitless))
        );
    }
}

#[test]
fn a_trace_of_a_removed_layout_node_reports_an_inspection_error() {
    with_build_context(|ctx| {
        let root = ElementRect::build(ctx).unwrap();
        ctx.tree.remove(root.id()).unwrap();
        let mut target = DevtoolsTargetState::for_pointer_routing_test(
            DevtoolsSession::new(),
            PlatformWindowId::next().unwrap(),
            false,
        );
        assert!(
            target
                .pointer_moved(root.as_ref(), ctx.tree, ctx.scene, (0.0, 0.0))
                .is_err()
        );
    });
}

#[test]
fn tree_updates_ignore_geometry_but_replace_projection_changes() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let original = selection(window_id, ElementId::new(15));
    session.inner.selected.set(Some(original.clone()));
    session.set_tree(DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: original.clone(),
        }],
    });

    let mut resized = original.clone();
    resized.bounds = [20.0, 30.0, 320.0, 180.0];
    session.set_tree(DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: resized,
        }],
    });
    assert_eq!(
        session.tree_state().get_ref().as_ref().unwrap().elements[0]
            .selection
            .bounds,
        original.bounds
    );

    let mut renamed = original;
    renamed.component_path = "Root.renamed_card".into();
    session.set_tree(DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: renamed,
        }],
    });
    assert_eq!(
        session.tree_state().get_ref().as_ref().unwrap().elements[0]
            .selection
            .component_path,
        "Root.renamed_card"
    );
    assert_eq!(
        session
            .selection_state()
            .get_ref()
            .as_ref()
            .unwrap()
            .component_path,
        "Root.renamed_card"
    );
}

#[test]
fn known_hover_invalidates_after_a_layout_topology_mutation() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let hovered = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(parent, &[hovered]).unwrap();
    let cached_generation = tree.structure_generation();
    let snapshot = DevtoolsTreeSnapshot {
        window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection: selection(window_id, hovered),
        }],
    };

    let sibling = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(parent, &[hovered, sibling]).unwrap();
    let lookup = cached_tree_lookup(
        Some(&snapshot),
        window_id,
        Some(hovered),
        cached_generation == tree.structure_generation(),
    );

    assert!(lookup.needs_rebuild);
}

#[test]
fn successful_frame_refreshes_a_reordered_trace_without_layout_or_pointer_mutation() {
    with_build_context(|ctx| {
        let mut root = TraceRows::build(ctx).unwrap();
        let first_id = root.rows[0].id();
        let second_id = root.rows[1].id();
        let layout_generation = ctx.tree.structure_generation();
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        let mut target = DevtoolsTargetState {
            session: session.clone(),
            window_id,
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        };

        target
            .refresh_inspection_tree(root.as_mut(), ctx.tree)
            .unwrap();
        let initial_signature = target.trace_structure;
        let initial_tree = session.tree_state().get_ref().clone().unwrap();
        let initial_first = initial_tree
            .elements
            .iter()
            .position(|element| element.selection.element_id == first_id)
            .unwrap();
        let initial_second = initial_tree
            .elements
            .iter()
            .position(|element| element.selection.element_id == second_id)
            .unwrap();
        assert!(initial_first < initial_second);

        root.rows.swap(0, 1);
        assert_eq!(ctx.tree.structure_generation(), layout_generation);
        target
            .refresh_inspection_tree(root.as_mut(), ctx.tree)
            .unwrap();

        let refreshed_tree = session.tree_state().get_ref().clone().unwrap();
        let refreshed_first = refreshed_tree
            .elements
            .iter()
            .position(|element| element.selection.element_id == first_id)
            .unwrap();
        let refreshed_second = refreshed_tree
            .elements
            .iter()
            .position(|element| element.selection.element_id == second_id)
            .unwrap();
        assert!(refreshed_second < refreshed_first);
        assert_ne!(target.trace_structure, initial_signature);
        assert!(
            refreshed_tree.elements[refreshed_second]
                .selection
                .component_path
                .ends_with("rows[0]")
        );
        assert!(
            refreshed_tree.elements[refreshed_first]
                .selection
                .component_path
                .ends_with("rows[1]")
        );
    });
}

#[test]
fn successful_frame_refreshes_visibility_without_a_structure_change() {
    with_build_context(|ctx| {
        let mut root = TraceRows::build(ctx).unwrap();
        let row_id = root.rows[0].id();
        let layout_generation = ctx.tree.structure_generation();
        let session = DevtoolsSession::new();
        let mut target = DevtoolsTargetState {
            session: session.clone(),
            window_id: PlatformWindowId::next().unwrap(),
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        };

        target
            .refresh_inspection_tree(root.as_mut(), ctx.tree)
            .unwrap();
        assert!(
            !session
                .tree_state()
                .get_ref()
                .as_ref()
                .unwrap()
                .elements
                .iter()
                .find(|element| element.selection.element_id == row_id)
                .unwrap()
                .hidden
        );

        root.rows[0].visible(false);
        root.rows[0].before_compute_layout(ctx, true).unwrap();
        assert_eq!(ctx.tree.structure_generation(), layout_generation);
        target
            .refresh_inspection_tree(root.as_mut(), ctx.tree)
            .unwrap();

        let tree = session.tree_state();
        let tree = tree.get_ref();
        let hidden = tree
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .find(|element| element.selection.element_id == row_id)
            .unwrap();
        assert!(hidden.hidden);
        assert_eq!(hidden.selection.bounds, [0.0; 4]);
    });
}

#[test]
fn tree_reconciliation_removes_detached_geometryless_selections() {
    let window_id = PlatformWindowId::next().unwrap();
    let selected = State::new(Some(selection(window_id, ElementId::new(42))));

    refresh_geometry(
        &selected,
        window_id,
        &LayoutTree::new(),
        &FxHashMap::default(),
    )
    .unwrap();
    assert!(selected.get_ref().is_none());

    reconcile_selection_from_tree(
        &selected,
        &DevtoolsTreeSnapshot {
            window_id,
            elements: Vec::new(),
        },
    );

    assert!(selected.get_ref().is_none());
}

#[test]
fn hidden_elements_remain_selected_without_frame_geometry() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let style = Style {
        visible: false.into(),
        ..Style::default()
    };
    let element_id = tree.new_leaf(style).unwrap();
    let selected = State::new(Some(selection(window_id, element_id)));

    refresh_geometry(&selected, window_id, &tree, &FxHashMap::default()).unwrap();

    assert!(selected.get_ref().is_some());
}

#[test]
fn visible_structure_only_elements_remain_selected_without_frame_geometry() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    let selected = State::new(Some(selection(window_id, element_id)));

    refresh_geometry(&selected, window_id, &tree, &FxHashMap::default()).unwrap();

    let selected = selected.get_ref();
    let selected = selected.as_ref().expect("structure-only selection");
    assert_eq!(selected.bounds, [0.0; 4]);
}

#[test]
fn structure_only_elements_remain_selected_during_topology_changes() {
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(parent, &[element_id]).unwrap();
    let previous_generation = tree.structure_generation();
    let selected = State::new(Some(selection(window_id, element_id)));

    let sibling = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(parent, &[element_id, sibling]).unwrap();
    assert_ne!(tree.structure_generation(), previous_generation);
    refresh_geometry(&selected, window_id, &tree, &FxHashMap::default()).unwrap();

    let selected = selected.get_ref();
    let selected = selected.as_ref().expect("structure-only selection");
    assert_eq!(selected.bounds, [0.0; 4]);
}
