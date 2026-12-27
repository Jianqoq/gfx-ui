use super::*;

#[test]
fn grid_tracks_and_line_placements_apply_through_typed_overrides() {
    let mut overrides = LayoutOverrides::default();
    overrides.set(
        LayoutEdit::new(
            DevtoolsLayoutProperty::GridTemplateColumns,
            DevtoolsLayoutValue::new(2.0, DevtoolsLayoutUnit::Fraction),
        )
        .unwrap(),
    );
    overrides.set(
        LayoutEdit::new(
            DevtoolsLayoutProperty::GridAutoRows,
            DevtoolsLayoutValue::new(28.0, DevtoolsLayoutUnit::Pixels),
        )
        .unwrap(),
    );
    overrides.set(
        LayoutEdit::new(
            DevtoolsLayoutProperty::GridColumnStart,
            DevtoolsLayoutValue::new(-2.0, DevtoolsLayoutUnit::Unitless),
        )
        .unwrap(),
    );
    overrides.set(
        LayoutEdit::new(
            DevtoolsLayoutProperty::GridRowEnd,
            DevtoolsLayoutValue::new(3.0, DevtoolsLayoutUnit::Unitless),
        )
        .unwrap(),
    );
    let mut style = taffy::Style::default();

    overrides.apply(&mut style);

    assert_eq!(
        template_tracks_reading(&style.grid_template_columns).value(),
        Some(DevtoolsLayoutValue::new(2.0, DevtoolsLayoutUnit::Fraction))
    );
    assert_eq!(
        tracks_reading(&style.grid_auto_rows).value(),
        Some(DevtoolsLayoutValue::new(28.0, DevtoolsLayoutUnit::Pixels))
    );
    assert_eq!(
        placement_reading(&style.grid_column.start).value(),
        Some(DevtoolsLayoutValue::new(-2.0, DevtoolsLayoutUnit::Unitless))
    );
    assert_eq!(
        placement_reading(&style.grid_row.end).value(),
        Some(DevtoolsLayoutValue::new(3.0, DevtoolsLayoutUnit::Unitless))
    );
}

#[test]
fn complex_grid_values_are_not_projected_as_editable_scalars() {
    let min: taffy::MinTrackSizingFunction = taffy::prelude::length(80.0_f32);
    let max: taffy::MaxTrackSizingFunction = taffy::prelude::fr(1.0_f32);
    let minmax: taffy::TrackSizingFunction = taffy::prelude::minmax(min, max);
    let tracks = vec![
        taffy::GridTemplateComponent::Single(taffy::prelude::length(80.0_f32)),
        taffy::GridTemplateComponent::Single(taffy::prelude::fr(1.0_f32)),
    ];
    assert_eq!(template_tracks_reading(&tracks).value(), None);
    assert_eq!(track_reading(minmax).value(), None);
    assert_eq!(
        placement_reading(&taffy::GridPlacement::Span(2)).value(),
        None
    );

    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let mut selected = selection(window_id, ElementId::new(4));
    selected.computed.set_reading(
        DevtoolsLayoutProperty::GridTemplateColumns,
        DevtoolsLayoutReading::Unrepresented,
    );
    session.inner.selected.set(Some(selected));

    assert_eq!(
        session.layout_value(DevtoolsLayoutProperty::GridTemplateColumns),
        None
    );
}

#[test]
fn empty_grid_track_lists_preserve_their_declaration() {
    let empty_template: Vec<taffy::GridTemplateComponent<String>> = Vec::new();
    let empty_auto: Vec<taffy::TrackSizingFunction> = Vec::new();
    assert_eq!(
        template_tracks_reading(&empty_template),
        DevtoolsLayoutReading::Empty
    );
    assert_eq!(
        tracks_reading(&empty_auto),
        DevtoolsLayoutReading::Automatic
    );
}

#[test]
fn every_grid_track_property_offers_fraction_units() {
    for property in [
        DevtoolsLayoutProperty::GridTemplateColumns,
        DevtoolsLayoutProperty::GridTemplateRows,
        DevtoolsLayoutProperty::GridAutoColumns,
        DevtoolsLayoutProperty::GridAutoRows,
    ] {
        assert!(property.supports_unit(DevtoolsLayoutUnit::Fraction));
    }
}

#[test]
fn grid_lines_reject_fractional_and_out_of_range_indices() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    session
        .inner
        .selected
        .set(Some(selection(window_id, ElementId::new(4))));

    for value in [1.5, i16::MAX as f32 + 1.0] {
        assert_eq!(
            session.set_layout_override(DevtoolsLayoutProperty::GridColumnStart, value),
            Err(DevtoolsOverrideError::InvalidValue)
        );
    }
}
