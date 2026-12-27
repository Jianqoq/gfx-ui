use super::*;

#[test]
fn editor_property_catalog_is_unique_and_omits_only_shorthand_rows() {
    assert_eq!(
        DEVTOOLS_LAYOUT_EDITOR_PROPERTIES.len(),
        DEVTOOLS_LAYOUT_PROPERTY_COUNT - 2
    );
    assert!(!DEVTOOLS_LAYOUT_EDITOR_PROPERTIES.contains(&DevtoolsLayoutProperty::Padding));
    assert!(!DEVTOOLS_LAYOUT_EDITOR_PROPERTIES.contains(&DevtoolsLayoutProperty::Gap));
    for (index, property) in DEVTOOLS_LAYOUT_EDITOR_PROPERTIES.iter().enumerate() {
        assert!(
            !DEVTOOLS_LAYOUT_EDITOR_PROPERTIES[..index].contains(property),
            "duplicate editor property: {property:?}"
        );
    }
}

#[test]
fn element_style_property_catalog_is_complete_and_validates_values() {
    assert_eq!(
        DEVTOOLS_STYLE_PROPERTIES.len(),
        DEVTOOLS_STYLE_PROPERTY_COUNT
    );
    for (index, property) in DEVTOOLS_STYLE_PROPERTIES.iter().enumerate() {
        assert_eq!(*property as usize, index);
        assert!(!property.label().is_empty());
    }
    assert!(DevtoolsStyleProperty::RectOpacity.accepts_value(0.0));
    assert!(DevtoolsStyleProperty::RectOpacity.accepts_value(1.0));
    assert!(!DevtoolsStyleProperty::RectOpacity.accepts_value(1.1));
    assert!(DevtoolsStyleProperty::TextFontSize.accepts_value(12.0));
    assert!(!DevtoolsStyleProperty::TextFontSize.accepts_value(0.0));
    assert!(!DevtoolsStyleProperty::TextFontSize.accepts_value(f32::NAN));
    assert_eq!(DevtoolsStyleProperty::TextFontSize.unit_label(), "px");
    assert_eq!(DevtoolsStyleProperty::TextLetterSpacing.unit_label(), "em");
}

#[test]
fn an_unrepresented_alignment_is_not_reported_as_the_first_dropdown_option() {
    let mut tree = LayoutTree::new();
    let style = Style {
        align_items: taffy::AlignItems {
            keyword: taffy::AlignItemsKeyword::Baseline,
            safety: taffy::AlignmentSafety::Safe,
        }
        .into(),
        ..Style::default()
    };
    let id = tree.new_leaf(style).unwrap();
    let session = DevtoolsSession::new();
    let mut selected = selection(PlatformWindowId::next().unwrap(), id);
    selected.computed = computed_style(&tree, id).unwrap();
    session.inner.selected.set(Some(selected));
    assert_eq!(
        session.layout_enum_value(DevtoolsLayoutEnumProperty::AlignItems),
        None,
        "an unrepresented value must not be mislabeled as normal"
    );
    assert_eq!(
        session.layout_enum_value(DevtoolsLayoutEnumProperty::Position),
        Some(0)
    );
}

#[test]
fn enum_overrides_update_selection_and_apply_to_the_layout_tree() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let element_id = tree.new_leaf(Style::default()).unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, element_id)));

    session
        .set_layout_enum_override(DevtoolsLayoutEnumProperty::Position, 1)
        .unwrap();
    assert_eq!(
        session.layout_enum_value(DevtoolsLayoutEnumProperty::Position),
        Some(1)
    );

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
        tree.taffy_style(element_id).unwrap().position,
        taffy::Position::Absolute
    );
}

#[test]
fn enum_overrides_reject_indices_outside_the_property_options() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, ElementId::new(4))));

    assert_eq!(
        session.set_layout_enum_override(
            DevtoolsLayoutEnumProperty::Display,
            DevtoolsLayoutEnumProperty::Display.options().len(),
        ),
        Err(DevtoolsOverrideError::UnsupportedOption)
    );
}

#[test]
fn automatic_layout_declarations_are_not_reported_as_zero() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut tree = LayoutTree::new();
    let id = tree.new_leaf(Style::default()).unwrap();
    let mut selected = selection(window_id, id);
    selected.computed = computed_style(&tree, id).unwrap();
    session.inner.selected.set(Some(selected));

    for property in [
        DevtoolsLayoutProperty::MinWidth,
        DevtoolsLayoutProperty::MaxHeight,
        DevtoolsLayoutProperty::InsetLeft,
        DevtoolsLayoutProperty::FlexBasis,
        DevtoolsLayoutProperty::AspectRatio,
        DevtoolsLayoutProperty::GridTemplateColumns,
        DevtoolsLayoutProperty::GridAutoRows,
    ] {
        assert_eq!(session.layout_value(property), None, "{property:?}");
    }
}

#[test]
fn authored_percentages_keep_their_user_facing_scale() {
    assert_eq!(
        dimension_reading(Dimension::percent(0.75), None).value(),
        Some(DevtoolsLayoutValue::new(75.0, DevtoolsLayoutUnit::Percent))
    );
    assert_eq!(
        length_reading(LengthPercentage::length(12.0))
            .value()
            .unwrap(),
        DevtoolsLayoutValue::new(12.0, DevtoolsLayoutUnit::Pixels)
    );
}
