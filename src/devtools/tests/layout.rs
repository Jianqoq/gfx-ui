use super::*;

#[test]
fn overrides_are_typed_and_update_the_public_selection_immediately() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let element_id = ElementId::new(7);
    session
        .inner
        .selected
        .set(Some(selection(window_id, element_id)));

    session
        .set_layout_override(DevtoolsLayoutProperty::Padding, 12.0)
        .unwrap();

    assert_eq!(
        session
            .selection_state()
            .get_ref()
            .as_ref()
            .unwrap()
            .computed
            .value(DevtoolsLayoutProperty::Padding),
        Some(DevtoolsLayoutValue::new(12.0, DevtoolsLayoutUnit::Pixels))
    );
    assert_eq!(
        session
            .inner
            .overrides
            .borrow()
            .get(&(window_id, element_id))
            .unwrap()
            .values
            .get(DevtoolsLayoutProperty::Padding),
        Some(DevtoolsLayoutValue::new(12.0, DevtoolsLayoutUnit::Pixels))
    );
}

#[test]
fn percentage_overrides_preserve_the_user_unit_and_apply_as_a_fraction() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, element_id)));
    session
        .set_layout_override_value(
            DevtoolsLayoutProperty::Width,
            DevtoolsLayoutValue::new(50.0, DevtoolsLayoutUnit::Percent),
        )
        .unwrap();
    let mut target = DevtoolsTargetState {
        session: session.clone(),
        window_id,
        consumed_primary_press: false,
        tree_generation: None,
        trace_structure: None,
        style_override_work: Vec::new(),
    };

    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();

    assert_eq!(
        tree.taffy_style(element_id).unwrap().size.width,
        Dimension::percent(0.5)
    );
    assert_eq!(
        session.layout_value(DevtoolsLayoutProperty::Width),
        Some(DevtoolsLayoutValue::new(50.0, DevtoolsLayoutUnit::Percent))
    );
}

#[test]
fn justify_content_override_changes_the_computed_child_position() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(parent, child).unwrap();

    let mut parent_style = tree.taffy_style(parent).unwrap().clone();
    parent_style.size.width = Dimension::length(100.0);
    parent_style.size.height = Dimension::length(20.0);
    parent_style.justify_content = taffy::JustifyContent::START;
    tree.set_taffy_style(parent, parent_style).unwrap();
    let mut child_style = tree.taffy_style(child).unwrap().clone();
    child_style.size.width = Dimension::length(20.0);
    child_style.size.height = Dimension::length(20.0);
    child_style.flex_grow = 0.0;
    child_style.flex_shrink = 0.0;
    tree.set_taffy_style(child, child_style).unwrap();

    session
        .inner
        .selected
        .set(Some(selection(window_id, parent)));
    let center = DevtoolsLayoutEnumProperty::JustifyContent
        .options()
        .iter()
        .position(|option| *option == "center")
        .unwrap();
    session
        .set_layout_enum_override(DevtoolsLayoutEnumProperty::JustifyContent, center)
        .unwrap();
    let mut target = DevtoolsTargetState {
        session,
        window_id,
        consumed_primary_press: false,
        tree_generation: None,
        trace_structure: None,
        style_override_work: Vec::new(),
    };

    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    tree.compute_layout(
        parent,
        taffy::Size {
            width: taffy::AvailableSpace::Definite(100.0),
            height: taffy::AvailableSpace::Definite(20.0),
        },
    )
    .unwrap();

    assert_eq!(tree.layout(child).unwrap().location.x, 40.0);
}

#[test]
fn unitless_properties_reject_percentage_units() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, ElementId::new(4))));

    assert_eq!(
        session.set_layout_override_value(
            DevtoolsLayoutProperty::FlexGrow,
            DevtoolsLayoutValue::new(50.0, DevtoolsLayoutUnit::Percent),
        ),
        Err(DevtoolsOverrideError::UnsupportedUnit)
    );
    assert!(session.inner.overrides.borrow().is_empty());
}

#[test]
fn invalid_override_values_do_not_mutate_the_session() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, ElementId::new(4))));

    assert_eq!(
        session.set_layout_override(DevtoolsLayoutProperty::Gap, f32::NAN),
        Err(DevtoolsOverrideError::InvalidValue)
    );
    assert!(session.inner.overrides.borrow().is_empty());
}

#[test]
fn negative_offsets_are_allowed_but_negative_box_sizes_are_rejected() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, ElementId::new(4))));

    session
        .set_layout_override(DevtoolsLayoutProperty::MarginLeft, -12.0)
        .unwrap();
    assert_eq!(
        session.layout_value(DevtoolsLayoutProperty::MarginLeft),
        Some(DevtoolsLayoutValue::new(-12.0, DevtoolsLayoutUnit::Pixels))
    );
    assert_eq!(
        session.set_layout_override(DevtoolsLayoutProperty::PaddingLeft, -1.0),
        Err(DevtoolsOverrideError::InvalidValue)
    );
}

#[test]
fn removed_overrides_are_retired_after_the_renderer_consumes_removals() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let id = tree.new_leaf(Style::default()).unwrap();
    session.inner.selected.set(Some(selection(window_id, id)));
    session
        .set_layout_override(DevtoolsLayoutProperty::Width, 20.0)
        .unwrap();
    let mut target =
        DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
    tree.remove(id).unwrap();
    assert_eq!(tree.take_removed_nodes(), vec![id]);

    target.apply_layout_overrides(&mut tree).unwrap();

    assert!(session.inner.overrides.borrow().is_empty());
}

#[test]
fn clearing_restores_the_authored_taffy_style() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, element_id)));
    session
        .set_layout_override(DevtoolsLayoutProperty::Width, 240.0)
        .unwrap();
    let mut target = DevtoolsTargetState {
        session: session.clone(),
        window_id,
        consumed_primary_press: false,
        tree_generation: None,
        trace_structure: None,
        style_override_work: Vec::new(),
    };

    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    assert_eq!(
        tree.taffy_style(element_id).unwrap().size.width,
        Dimension::length(240.0)
    );

    assert!(session.clear_selected_overrides());
    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    assert_eq!(
        tree.taffy_style(element_id).unwrap().size.width,
        Dimension::auto()
    );
    assert!(session.inner.overrides.borrow().is_empty());
}

#[test]
fn clearing_an_override_preserves_the_latest_authored_style() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, element_id)));
    session
        .set_layout_override(DevtoolsLayoutProperty::Width, 240.0)
        .unwrap();
    let mut target = DevtoolsTargetState {
        session: session.clone(),
        window_id,
        consumed_primary_press: false,
        tree_generation: None,
        trace_structure: None,
        style_override_work: Vec::new(),
    };

    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    target.restore_authored_layout(&mut tree).unwrap();

    let mut updated_authored = tree.taffy_style(element_id).unwrap().clone();
    updated_authored.size.width = Dimension::length(160.0);
    tree.set_taffy_style(element_id, updated_authored).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    assert_eq!(
        tree.taffy_style(element_id).unwrap().size.width,
        Dimension::length(240.0)
    );

    assert!(session.clear_selected_overrides());
    target.restore_authored_layout(&mut tree).unwrap();
    target.apply_layout_overrides(&mut tree).unwrap();
    assert_eq!(
        tree.taffy_style(element_id).unwrap().size.width,
        Dimension::length(160.0)
    );
}
