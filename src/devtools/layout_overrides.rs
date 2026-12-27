//! Validated transient edits. Input conversion happens once, before the session is mutated;
//! frame application only writes concrete Taffy values and cannot encounter an invalid unit.

use rustc_hash::FxHashMap;
use taffy::{Dimension, LengthPercentage, LengthPercentageAuto};

use super::{
    DevtoolsLayoutEnumProperty, DevtoolsLayoutProperty, DevtoolsLayoutUnit, DevtoolsLayoutValue,
    DevtoolsOverrideError, enum_schema::apply_layout_enum_property,
};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LayoutEdit {
    property: DevtoolsLayoutProperty,
    value: DevtoolsLayoutValue,
    operation: LayoutOperation,
}

impl LayoutEdit {
    pub(super) fn new(
        property: DevtoolsLayoutProperty,
        value: DevtoolsLayoutValue,
    ) -> Result<Self, DevtoolsOverrideError> {
        if !property.accepts_value(value.value) {
            return Err(DevtoolsOverrideError::InvalidValue);
        }
        let operation = match property {
            DevtoolsLayoutProperty::Width => LayoutOperation::Width(dimension(value)?),
            DevtoolsLayoutProperty::Height => LayoutOperation::Height(dimension(value)?),
            DevtoolsLayoutProperty::MinWidth => LayoutOperation::MinWidth(length_auto(value)?),
            DevtoolsLayoutProperty::MinHeight => LayoutOperation::MinHeight(length_auto(value)?),
            DevtoolsLayoutProperty::MaxWidth => LayoutOperation::MaxWidth(length_auto(value)?),
            DevtoolsLayoutProperty::MaxHeight => LayoutOperation::MaxHeight(length_auto(value)?),
            DevtoolsLayoutProperty::MarginLeft => LayoutOperation::MarginLeft(length_auto(value)?),
            DevtoolsLayoutProperty::MarginRight => {
                LayoutOperation::MarginRight(length_auto(value)?)
            }
            DevtoolsLayoutProperty::MarginTop => LayoutOperation::MarginTop(length_auto(value)?),
            DevtoolsLayoutProperty::MarginBottom => {
                LayoutOperation::MarginBottom(length_auto(value)?)
            }
            DevtoolsLayoutProperty::Padding => LayoutOperation::Padding(padding(value)?),
            DevtoolsLayoutProperty::PaddingLeft => LayoutOperation::PaddingLeft(length(value)?),
            DevtoolsLayoutProperty::PaddingRight => LayoutOperation::PaddingRight(length(value)?),
            DevtoolsLayoutProperty::PaddingTop => LayoutOperation::PaddingTop(length(value)?),
            DevtoolsLayoutProperty::PaddingBottom => LayoutOperation::PaddingBottom(length(value)?),
            DevtoolsLayoutProperty::BorderLeft => LayoutOperation::BorderLeft(length(value)?),
            DevtoolsLayoutProperty::BorderRight => LayoutOperation::BorderRight(length(value)?),
            DevtoolsLayoutProperty::BorderTop => LayoutOperation::BorderTop(length(value)?),
            DevtoolsLayoutProperty::BorderBottom => LayoutOperation::BorderBottom(length(value)?),
            DevtoolsLayoutProperty::InsetLeft => LayoutOperation::InsetLeft(length_auto(value)?),
            DevtoolsLayoutProperty::InsetRight => LayoutOperation::InsetRight(length_auto(value)?),
            DevtoolsLayoutProperty::InsetTop => LayoutOperation::InsetTop(length_auto(value)?),
            DevtoolsLayoutProperty::InsetBottom => {
                LayoutOperation::InsetBottom(length_auto(value)?)
            }
            DevtoolsLayoutProperty::Gap => LayoutOperation::Gap(gap(value)?),
            DevtoolsLayoutProperty::ColumnGap => LayoutOperation::ColumnGap(length(value)?),
            DevtoolsLayoutProperty::RowGap => LayoutOperation::RowGap(length(value)?),
            DevtoolsLayoutProperty::GridTemplateColumns => {
                LayoutOperation::GridTemplateColumns(grid_track(value)?)
            }
            DevtoolsLayoutProperty::GridTemplateRows => {
                LayoutOperation::GridTemplateRows(grid_track(value)?)
            }
            DevtoolsLayoutProperty::GridAutoColumns => {
                LayoutOperation::GridAutoColumns(grid_track(value)?)
            }
            DevtoolsLayoutProperty::GridAutoRows => {
                LayoutOperation::GridAutoRows(grid_track(value)?)
            }
            DevtoolsLayoutProperty::GridColumnStart => {
                LayoutOperation::GridColumnStart(grid_placement(value)?)
            }
            DevtoolsLayoutProperty::GridColumnEnd => {
                LayoutOperation::GridColumnEnd(grid_placement(value)?)
            }
            DevtoolsLayoutProperty::GridRowStart => {
                LayoutOperation::GridRowStart(grid_placement(value)?)
            }
            DevtoolsLayoutProperty::GridRowEnd => {
                LayoutOperation::GridRowEnd(grid_placement(value)?)
            }
            DevtoolsLayoutProperty::FlexBasis => LayoutOperation::FlexBasis(dimension(value)?),
            DevtoolsLayoutProperty::FlexGrow => LayoutOperation::FlexGrow(unitless(value)?),
            DevtoolsLayoutProperty::FlexShrink => LayoutOperation::FlexShrink(unitless(value)?),
            DevtoolsLayoutProperty::AspectRatio => LayoutOperation::AspectRatio(unitless(value)?),
            DevtoolsLayoutProperty::ScrollbarWidth => {
                LayoutOperation::ScrollbarWidth(pixels(value)?)
            }
        };
        Ok(Self {
            property,
            value,
            operation,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
enum LayoutOperation {
    Width(Dimension),
    Height(Dimension),
    MinWidth(LengthPercentageAuto),
    MinHeight(LengthPercentageAuto),
    MaxWidth(LengthPercentageAuto),
    MaxHeight(LengthPercentageAuto),
    MarginLeft(LengthPercentageAuto),
    MarginRight(LengthPercentageAuto),
    MarginTop(LengthPercentageAuto),
    MarginBottom(LengthPercentageAuto),
    Padding(taffy::Rect<LengthPercentage>),
    PaddingLeft(LengthPercentage),
    PaddingRight(LengthPercentage),
    PaddingTop(LengthPercentage),
    PaddingBottom(LengthPercentage),
    BorderLeft(LengthPercentage),
    BorderRight(LengthPercentage),
    BorderTop(LengthPercentage),
    BorderBottom(LengthPercentage),
    InsetLeft(LengthPercentageAuto),
    InsetRight(LengthPercentageAuto),
    InsetTop(LengthPercentageAuto),
    InsetBottom(LengthPercentageAuto),
    Gap(taffy::Size<LengthPercentage>),
    ColumnGap(LengthPercentage),
    RowGap(LengthPercentage),
    GridTemplateColumns(taffy::TrackSizingFunction),
    GridTemplateRows(taffy::TrackSizingFunction),
    GridAutoColumns(taffy::TrackSizingFunction),
    GridAutoRows(taffy::TrackSizingFunction),
    GridColumnStart(taffy::GridPlacement<String>),
    GridColumnEnd(taffy::GridPlacement<String>),
    GridRowStart(taffy::GridPlacement<String>),
    GridRowEnd(taffy::GridPlacement<String>),
    FlexBasis(Dimension),
    FlexGrow(f32),
    FlexShrink(f32),
    AspectRatio(f32),
    ScrollbarWidth(f32),
}

impl LayoutOperation {
    fn apply(&self, style: &mut taffy::Style) {
        match self {
            Self::Width(value) => style.size.width = *value,
            Self::Height(value) => style.size.height = *value,
            Self::MinWidth(value) => style.min_size.width = *value,
            Self::MinHeight(value) => style.min_size.height = *value,
            Self::MaxWidth(value) => style.max_size.width = *value,
            Self::MaxHeight(value) => style.max_size.height = *value,
            Self::MarginLeft(value) => style.margin.left = *value,
            Self::MarginRight(value) => style.margin.right = *value,
            Self::MarginTop(value) => style.margin.top = *value,
            Self::MarginBottom(value) => style.margin.bottom = *value,
            Self::Padding(value) => style.padding = *value,
            Self::PaddingLeft(value) => style.padding.left = *value,
            Self::PaddingRight(value) => style.padding.right = *value,
            Self::PaddingTop(value) => style.padding.top = *value,
            Self::PaddingBottom(value) => style.padding.bottom = *value,
            Self::BorderLeft(value) => style.border.left = *value,
            Self::BorderRight(value) => style.border.right = *value,
            Self::BorderTop(value) => style.border.top = *value,
            Self::BorderBottom(value) => style.border.bottom = *value,
            Self::InsetLeft(value) => style.inset.left = *value,
            Self::InsetRight(value) => style.inset.right = *value,
            Self::InsetTop(value) => style.inset.top = *value,
            Self::InsetBottom(value) => style.inset.bottom = *value,
            Self::Gap(value) => style.gap = *value,
            Self::ColumnGap(value) => style.gap.width = *value,
            Self::RowGap(value) => style.gap.height = *value,
            Self::GridTemplateColumns(value) => {
                style.grid_template_columns = vec![taffy::GridTemplateComponent::Single(*value)]
            }
            Self::GridTemplateRows(value) => {
                style.grid_template_rows = vec![taffy::GridTemplateComponent::Single(*value)]
            }
            Self::GridAutoColumns(value) => style.grid_auto_columns = vec![*value],
            Self::GridAutoRows(value) => style.grid_auto_rows = vec![*value],
            Self::GridColumnStart(value) => style.grid_column.start = value.clone(),
            Self::GridColumnEnd(value) => style.grid_column.end = value.clone(),
            Self::GridRowStart(value) => style.grid_row.start = value.clone(),
            Self::GridRowEnd(value) => style.grid_row.end = value.clone(),
            Self::FlexBasis(value) => style.flex_basis = *value,
            Self::FlexGrow(value) => style.flex_grow = *value,
            Self::FlexShrink(value) => style.flex_shrink = *value,
            Self::AspectRatio(value) => style.aspect_ratio = Some(*value),
            Self::ScrollbarWidth(value) => style.scrollbar_width = *value,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct LayoutOverrides {
    padding: Option<LayoutEdit>,
    gap: Option<LayoutEdit>,
    values: FxHashMap<DevtoolsLayoutProperty, LayoutEdit>,
    enum_values: FxHashMap<DevtoolsLayoutEnumProperty, usize>,
}

impl LayoutOverrides {
    pub(super) fn set(&mut self, edit: LayoutEdit) {
        match edit.property {
            DevtoolsLayoutProperty::Padding => self.padding = Some(edit),
            DevtoolsLayoutProperty::Gap => self.gap = Some(edit),
            property => {
                self.values.insert(property, edit);
            }
        }
    }

    pub(super) fn get(&self, property: DevtoolsLayoutProperty) -> Option<DevtoolsLayoutValue> {
        match property {
            DevtoolsLayoutProperty::Padding => self.padding.as_ref(),
            DevtoolsLayoutProperty::Gap => self.gap.as_ref(),
            _ => self.values.get(&property),
        }
        .map(|edit| edit.value)
    }

    pub(super) fn set_enum(&mut self, property: DevtoolsLayoutEnumProperty, index: usize) {
        self.enum_values.insert(property, index);
    }

    pub(super) fn get_enum(&self, property: DevtoolsLayoutEnumProperty) -> Option<usize> {
        self.enum_values.get(&property).copied()
    }

    pub(super) fn apply(&self, style: &mut taffy::Style) {
        // Shorthands are an explicit base layer; per-side/axis edits win regardless of map order.
        for edit in self
            .padding
            .iter()
            .chain(self.gap.iter())
            .chain(self.values.values())
        {
            edit.operation.apply(style);
        }
        for (&property, &index) in &self.enum_values {
            apply_layout_enum_property(style, property, index);
        }
    }
}

fn dimension(value: DevtoolsLayoutValue) -> Result<Dimension, DevtoolsOverrideError> {
    match value.unit {
        DevtoolsLayoutUnit::Pixels => Ok(Dimension::length(value.value)),
        DevtoolsLayoutUnit::Percent => Ok(Dimension::percent(value.value / 100.0)),
        _ => Err(DevtoolsOverrideError::UnsupportedUnit),
    }
}

fn length(value: DevtoolsLayoutValue) -> Result<LengthPercentage, DevtoolsOverrideError> {
    match value.unit {
        DevtoolsLayoutUnit::Pixels => Ok(LengthPercentage::length(value.value)),
        DevtoolsLayoutUnit::Percent => Ok(LengthPercentage::percent(value.value / 100.0)),
        _ => Err(DevtoolsOverrideError::UnsupportedUnit),
    }
}

fn length_auto(value: DevtoolsLayoutValue) -> Result<LengthPercentageAuto, DevtoolsOverrideError> {
    match value.unit {
        DevtoolsLayoutUnit::Pixels => Ok(LengthPercentageAuto::length(value.value)),
        DevtoolsLayoutUnit::Percent => Ok(LengthPercentageAuto::percent(value.value / 100.0)),
        _ => Err(DevtoolsOverrideError::UnsupportedUnit),
    }
}

fn padding(
    value: DevtoolsLayoutValue,
) -> Result<taffy::Rect<LengthPercentage>, DevtoolsOverrideError> {
    let value = length(value)?;
    Ok(taffy::Rect {
        left: value,
        right: value,
        top: value,
        bottom: value,
    })
}

fn gap(value: DevtoolsLayoutValue) -> Result<taffy::Size<LengthPercentage>, DevtoolsOverrideError> {
    let value = length(value)?;
    Ok(taffy::Size {
        width: value,
        height: value,
    })
}

fn grid_track(
    value: DevtoolsLayoutValue,
) -> Result<taffy::TrackSizingFunction, DevtoolsOverrideError> {
    match value.unit {
        DevtoolsLayoutUnit::Pixels => Ok(taffy::prelude::length(value.value)),
        DevtoolsLayoutUnit::Percent => Ok(taffy::prelude::percent(value.value / 100.0)),
        DevtoolsLayoutUnit::Fraction => Ok(taffy::prelude::fr(value.value)),
        DevtoolsLayoutUnit::Unitless => Err(DevtoolsOverrideError::UnsupportedUnit),
    }
}

fn scalar(
    value: DevtoolsLayoutValue,
    unit: DevtoolsLayoutUnit,
) -> Result<f32, DevtoolsOverrideError> {
    if value.unit == unit {
        Ok(value.value)
    } else {
        Err(DevtoolsOverrideError::UnsupportedUnit)
    }
}

fn unitless(value: DevtoolsLayoutValue) -> Result<f32, DevtoolsOverrideError> {
    scalar(value, DevtoolsLayoutUnit::Unitless)
}

fn pixels(value: DevtoolsLayoutValue) -> Result<f32, DevtoolsOverrideError> {
    scalar(value, DevtoolsLayoutUnit::Pixels)
}

fn grid_placement(
    value: DevtoolsLayoutValue,
) -> Result<taffy::GridPlacement<String>, DevtoolsOverrideError> {
    let value = unitless(value)?;
    Ok(if value == 0.0 {
        taffy::GridPlacement::Auto
    } else {
        taffy::prelude::line(value as i16)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::DEVTOOLS_LAYOUT_EDITOR_PROPERTIES;

    #[test]
    fn the_editor_unit_catalog_matches_the_input_boundary() {
        for property in DEVTOOLS_LAYOUT_EDITOR_PROPERTIES
            .into_iter()
            .chain([DevtoolsLayoutProperty::Padding, DevtoolsLayoutProperty::Gap])
        {
            for unit in [
                DevtoolsLayoutUnit::Pixels,
                DevtoolsLayoutUnit::Percent,
                DevtoolsLayoutUnit::Fraction,
                DevtoolsLayoutUnit::Unitless,
            ] {
                let result = LayoutEdit::new(property, DevtoolsLayoutValue::new(8.0, unit));
                assert_eq!(
                    result.is_ok(),
                    property.supports_unit(unit),
                    "{property:?} {unit:?}"
                );
                if !property.supports_unit(unit) {
                    assert_eq!(result, Err(DevtoolsOverrideError::UnsupportedUnit));
                }
            }
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert_eq!(
                    LayoutEdit::new(
                        property,
                        DevtoolsLayoutValue::new(value, property.default_unit())
                    ),
                    Err(DevtoolsOverrideError::InvalidValue)
                );
            }
        }
    }

    #[test]
    fn per_side_and_axis_overrides_win_over_shorthands_in_both_insertion_orders() {
        use DevtoolsLayoutProperty::{Gap, Padding, PaddingLeft, RowGap};
        for edits in [
            [Padding, PaddingLeft, Gap, RowGap],
            [RowGap, Gap, PaddingLeft, Padding],
        ] {
            let mut overrides = LayoutOverrides::default();
            for property in edits {
                let value = match property {
                    PaddingLeft | RowGap => 4.0,
                    _ => 10.0,
                };
                overrides.set(
                    LayoutEdit::new(
                        property,
                        DevtoolsLayoutValue::new(value, DevtoolsLayoutUnit::Pixels),
                    )
                    .unwrap(),
                );
            }
            let mut style = taffy::Style::default();
            overrides.apply(&mut style);
            assert_eq!(style.padding.left, LengthPercentage::length(4.0));
            assert_eq!(style.padding.right, LengthPercentage::length(10.0));
            assert_eq!(style.gap.width, LengthPercentage::length(10.0));
            assert_eq!(style.gap.height, LengthPercentage::length(4.0));
        }
    }
}
