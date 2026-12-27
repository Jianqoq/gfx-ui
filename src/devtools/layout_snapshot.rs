//! Inspector readings preserve the layout engine's actual state. Automatic, empty and complex
//! declarations must not become invented zero values just to populate a numeric editor.

use super::{
    DEVTOOLS_LAYOUT_ENUM_PROPERTIES, DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT,
    DEVTOOLS_LAYOUT_PROPERTY_COUNT, DevtoolsLayoutEnumProperty, DevtoolsLayoutProperty,
    DevtoolsLayoutUnit, DevtoolsLayoutValue, enum_schema::layout_enum_index,
};
use taffy::{Dimension, LengthPercentage, LengthPercentageAuto};

/// One numeric editor's interpretation of the inspected Taffy property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DevtoolsLayoutReading {
    /// Exact authored value; percentages use the user-facing 0–100 scale.
    Authored(DevtoolsLayoutValue),
    /// Used pixel value for an automatic size or margin, supplied by the completed layout.
    Computed(f32),
    /// The layout engine owns the value. Editing it creates a new explicit declaration.
    Automatic,
    /// An empty grid template (`none`). Editing it creates the first explicit track.
    Empty,
    /// A declaration that a scalar editor cannot represent without losing information.
    Unrepresented,
}

impl DevtoolsLayoutReading {
    pub const fn value(self) -> Option<DevtoolsLayoutValue> {
        match self {
            Self::Authored(value) => Some(value),
            Self::Computed(value) => {
                Some(DevtoolsLayoutValue::new(value, DevtoolsLayoutUnit::Pixels))
            }
            Self::Automatic | Self::Empty | Self::Unrepresented => None,
        }
    }

    pub const fn is_editable(self) -> bool {
        !matches!(self, Self::Unrepresented)
    }
}

/// Layout readings shown by Devtools, including values that have no scalar representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevtoolsComputedStyle {
    values: [DevtoolsLayoutReading; DEVTOOLS_LAYOUT_PROPERTY_COUNT],
    enum_values: [Option<usize>; DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT],
}

impl Default for DevtoolsComputedStyle {
    fn default() -> Self {
        Self {
            values: [DevtoolsLayoutReading::Unrepresented; DEVTOOLS_LAYOUT_PROPERTY_COUNT],
            enum_values: [None; DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT],
        }
    }
}

impl DevtoolsComputedStyle {
    /// Read authoritative layout and style data without repairing unsupported declarations.
    pub fn from_layout(layout: &taffy::Layout, style: &taffy::Style) -> Self {
        let mut snapshot = Self::default();
        for (property, reading) in [
            (
                DevtoolsLayoutProperty::Width,
                dimension_reading(style.size.width, Some(layout.size.width)),
            ),
            (
                DevtoolsLayoutProperty::Height,
                dimension_reading(style.size.height, Some(layout.size.height)),
            ),
            (
                DevtoolsLayoutProperty::MinWidth,
                length_auto_reading(style.min_size.width, None),
            ),
            (
                DevtoolsLayoutProperty::MinHeight,
                length_auto_reading(style.min_size.height, None),
            ),
            (
                DevtoolsLayoutProperty::MaxWidth,
                length_auto_reading(style.max_size.width, None),
            ),
            (
                DevtoolsLayoutProperty::MaxHeight,
                length_auto_reading(style.max_size.height, None),
            ),
            (
                DevtoolsLayoutProperty::MarginLeft,
                length_auto_reading(style.margin.left, Some(layout.margin.left)),
            ),
            (
                DevtoolsLayoutProperty::MarginRight,
                length_auto_reading(style.margin.right, Some(layout.margin.right)),
            ),
            (
                DevtoolsLayoutProperty::MarginTop,
                length_auto_reading(style.margin.top, Some(layout.margin.top)),
            ),
            (
                DevtoolsLayoutProperty::MarginBottom,
                length_auto_reading(style.margin.bottom, Some(layout.margin.bottom)),
            ),
            (
                DevtoolsLayoutProperty::Padding,
                length_reading(style.padding.left),
            ),
            (
                DevtoolsLayoutProperty::PaddingLeft,
                length_reading(style.padding.left),
            ),
            (
                DevtoolsLayoutProperty::PaddingRight,
                length_reading(style.padding.right),
            ),
            (
                DevtoolsLayoutProperty::PaddingTop,
                length_reading(style.padding.top),
            ),
            (
                DevtoolsLayoutProperty::PaddingBottom,
                length_reading(style.padding.bottom),
            ),
            (
                DevtoolsLayoutProperty::BorderLeft,
                length_reading(style.border.left),
            ),
            (
                DevtoolsLayoutProperty::BorderRight,
                length_reading(style.border.right),
            ),
            (
                DevtoolsLayoutProperty::BorderTop,
                length_reading(style.border.top),
            ),
            (
                DevtoolsLayoutProperty::BorderBottom,
                length_reading(style.border.bottom),
            ),
            (
                DevtoolsLayoutProperty::InsetLeft,
                length_auto_reading(style.inset.left, None),
            ),
            (
                DevtoolsLayoutProperty::InsetRight,
                length_auto_reading(style.inset.right, None),
            ),
            (
                DevtoolsLayoutProperty::InsetTop,
                length_auto_reading(style.inset.top, None),
            ),
            (
                DevtoolsLayoutProperty::InsetBottom,
                length_auto_reading(style.inset.bottom, None),
            ),
            (DevtoolsLayoutProperty::Gap, length_reading(style.gap.width)),
            (
                DevtoolsLayoutProperty::ColumnGap,
                length_reading(style.gap.width),
            ),
            (
                DevtoolsLayoutProperty::RowGap,
                length_reading(style.gap.height),
            ),
            (
                DevtoolsLayoutProperty::GridTemplateColumns,
                template_tracks_reading(&style.grid_template_columns),
            ),
            (
                DevtoolsLayoutProperty::GridTemplateRows,
                template_tracks_reading(&style.grid_template_rows),
            ),
            (
                DevtoolsLayoutProperty::GridAutoColumns,
                tracks_reading(&style.grid_auto_columns),
            ),
            (
                DevtoolsLayoutProperty::GridAutoRows,
                tracks_reading(&style.grid_auto_rows),
            ),
            (
                DevtoolsLayoutProperty::GridColumnStart,
                placement_reading(&style.grid_column.start),
            ),
            (
                DevtoolsLayoutProperty::GridColumnEnd,
                placement_reading(&style.grid_column.end),
            ),
            (
                DevtoolsLayoutProperty::GridRowStart,
                placement_reading(&style.grid_row.start),
            ),
            (
                DevtoolsLayoutProperty::GridRowEnd,
                placement_reading(&style.grid_row.end),
            ),
            (
                DevtoolsLayoutProperty::FlexBasis,
                dimension_reading(style.flex_basis, None),
            ),
            (
                DevtoolsLayoutProperty::FlexGrow,
                authored(style.flex_grow, DevtoolsLayoutUnit::Unitless),
            ),
            (
                DevtoolsLayoutProperty::FlexShrink,
                authored(style.flex_shrink, DevtoolsLayoutUnit::Unitless),
            ),
            (
                DevtoolsLayoutProperty::AspectRatio,
                match style.aspect_ratio {
                    Some(value) => authored(value, DevtoolsLayoutUnit::Unitless),
                    None => DevtoolsLayoutReading::Automatic,
                },
            ),
            (
                DevtoolsLayoutProperty::ScrollbarWidth,
                authored(style.scrollbar_width, DevtoolsLayoutUnit::Pixels),
            ),
        ] {
            snapshot.set_reading(property, reading);
        }
        for property in DEVTOOLS_LAYOUT_ENUM_PROPERTIES {
            snapshot.set_enum_value(property, layout_enum_index(style, property));
        }
        snapshot
    }

    pub fn reading(self, property: DevtoolsLayoutProperty) -> DevtoolsLayoutReading {
        self.values[property as usize]
    }

    pub fn value(self, property: DevtoolsLayoutProperty) -> Option<DevtoolsLayoutValue> {
        self.reading(property).value()
    }

    pub(super) fn set(&mut self, property: DevtoolsLayoutProperty, value: DevtoolsLayoutValue) {
        let reading = DevtoolsLayoutReading::Authored(value);
        self.set_reading(property, reading);
        let affected: &[DevtoolsLayoutProperty] = match property {
            DevtoolsLayoutProperty::Padding => &[
                DevtoolsLayoutProperty::PaddingLeft,
                DevtoolsLayoutProperty::PaddingRight,
                DevtoolsLayoutProperty::PaddingTop,
                DevtoolsLayoutProperty::PaddingBottom,
            ],
            DevtoolsLayoutProperty::Gap => &[
                DevtoolsLayoutProperty::ColumnGap,
                DevtoolsLayoutProperty::RowGap,
            ],
            DevtoolsLayoutProperty::ColumnGap => &[DevtoolsLayoutProperty::Gap],
            _ => &[],
        };
        for &property in affected {
            self.set_reading(property, reading);
        }
    }

    pub(super) fn set_reading(
        &mut self,
        property: DevtoolsLayoutProperty,
        reading: DevtoolsLayoutReading,
    ) {
        self.values[property as usize] = reading;
    }

    pub(super) fn enum_value(self, property: DevtoolsLayoutEnumProperty) -> Option<usize> {
        self.enum_values[property as usize]
    }

    pub(super) fn set_enum_value(
        &mut self,
        property: DevtoolsLayoutEnumProperty,
        index: Option<usize>,
    ) {
        self.enum_values[property as usize] = index;
    }
}

pub(super) fn computed_style(
    tree: &crate::layout::LayoutTree,
    id: crate::ids::ElementId,
) -> crate::errors::Result<DevtoolsComputedStyle> {
    // Taffy indexes SlotMap storage before returning a Result. Validate external trace identity
    // against the authoritative live set so stale traces report an error instead of panicking.
    if !tree.has_node(id) {
        return Err(
            anyhow::anyhow!("inspected widget refers to removed layout node {id:?}").into(),
        );
    }
    Ok(DevtoolsComputedStyle::from_layout(
        tree.layout(id)?,
        tree.taffy_style(id)?,
    ))
}

fn automatic_reading(computed: Option<f32>) -> DevtoolsLayoutReading {
    match computed {
        Some(value) => DevtoolsLayoutReading::Computed(value),
        None => DevtoolsLayoutReading::Automatic,
    }
}

pub(super) fn dimension_reading(value: Dimension, computed: Option<f32>) -> DevtoolsLayoutReading {
    if value.is_auto() {
        automatic_reading(computed)
    } else {
        compact_length_reading(value.into_raw())
    }
}

pub(super) fn length_reading(value: LengthPercentage) -> DevtoolsLayoutReading {
    compact_length_reading(value.into_raw())
}

fn length_auto_reading(
    value: LengthPercentageAuto,
    computed: Option<f32>,
) -> DevtoolsLayoutReading {
    if value.is_auto() {
        automatic_reading(computed)
    } else {
        compact_length_reading(value.into_raw())
    }
}

fn authored(value: f32, unit: DevtoolsLayoutUnit) -> DevtoolsLayoutReading {
    DevtoolsLayoutReading::Authored(DevtoolsLayoutValue::new(value, unit))
}

fn compact_length_reading(raw: taffy::CompactLength) -> DevtoolsLayoutReading {
    match raw.tag() {
        taffy::CompactLength::LENGTH_TAG => authored(raw.value(), DevtoolsLayoutUnit::Pixels),
        taffy::CompactLength::PERCENT_TAG => {
            authored(raw.value() * 100.0, DevtoolsLayoutUnit::Percent)
        }
        _ => DevtoolsLayoutReading::Unrepresented,
    }
}

pub(super) fn template_tracks_reading(
    tracks: &[taffy::GridTemplateComponent<String>],
) -> DevtoolsLayoutReading {
    match tracks {
        [] => DevtoolsLayoutReading::Empty,
        [taffy::GridTemplateComponent::Single(track)] => track_reading(*track),
        _ => DevtoolsLayoutReading::Unrepresented,
    }
}

pub(super) fn tracks_reading(tracks: &[taffy::TrackSizingFunction]) -> DevtoolsLayoutReading {
    match tracks {
        [] => DevtoolsLayoutReading::Automatic,
        [track] => track_reading(*track),
        _ => DevtoolsLayoutReading::Unrepresented,
    }
}

pub(super) fn track_reading(track: taffy::TrackSizingFunction) -> DevtoolsLayoutReading {
    let min = track.min_sizing_function().into_raw();
    let max = track.max_sizing_function().into_raw();
    if min.is_auto() && max.tag() == taffy::CompactLength::FR_TAG {
        return authored(max.value(), DevtoolsLayoutUnit::Fraction);
    }
    if min == max {
        compact_length_reading(min)
    } else {
        DevtoolsLayoutReading::Unrepresented
    }
}

pub(super) fn placement_reading(placement: &taffy::GridPlacement<String>) -> DevtoolsLayoutReading {
    match placement {
        taffy::GridPlacement::Auto => DevtoolsLayoutReading::Automatic,
        taffy::GridPlacement::Line(line) => {
            authored(line.as_i16() as f32, DevtoolsLayoutUnit::Unitless)
        }
        taffy::GridPlacement::NamedLine(_, _)
        | taffy::GridPlacement::Span(_)
        | taffy::GridPlacement::NamedSpan(_, _) => DevtoolsLayoutReading::Unrepresented,
    }
}
