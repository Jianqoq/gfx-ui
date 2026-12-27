/// A layout property that can be overridden by a devtools controller.
#[repr(usize)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DevtoolsLayoutProperty {
    Width,
    Height,
    MinWidth,
    MinHeight,
    MaxWidth,
    MaxHeight,
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    Padding,
    PaddingLeft,
    PaddingRight,
    PaddingTop,
    PaddingBottom,
    BorderLeft,
    BorderRight,
    BorderTop,
    BorderBottom,
    InsetLeft,
    InsetRight,
    InsetTop,
    InsetBottom,
    Gap,
    ColumnGap,
    RowGap,
    GridTemplateColumns,
    GridTemplateRows,
    GridAutoColumns,
    GridAutoRows,
    GridColumnStart,
    GridColumnEnd,
    GridRowStart,
    GridRowEnd,
    FlexBasis,
    FlexGrow,
    FlexShrink,
    AspectRatio,
    ScrollbarWidth,
}

pub const DEVTOOLS_LAYOUT_PROPERTY_COUNT: usize =
    DevtoolsLayoutProperty::ScrollbarWidth as usize + 1;

/// Numeric layout properties rendered by the built-in Devtools editor, in presentation order.
///
/// `Padding` and `Gap` are shorthand-only override keys; the editor exposes their independent
/// side/axis properties instead.
pub const DEVTOOLS_LAYOUT_EDITOR_PROPERTIES: [DevtoolsLayoutProperty; 37] = [
    DevtoolsLayoutProperty::Width,
    DevtoolsLayoutProperty::Height,
    DevtoolsLayoutProperty::MinWidth,
    DevtoolsLayoutProperty::MinHeight,
    DevtoolsLayoutProperty::MaxWidth,
    DevtoolsLayoutProperty::MaxHeight,
    DevtoolsLayoutProperty::MarginLeft,
    DevtoolsLayoutProperty::MarginRight,
    DevtoolsLayoutProperty::MarginTop,
    DevtoolsLayoutProperty::MarginBottom,
    DevtoolsLayoutProperty::PaddingLeft,
    DevtoolsLayoutProperty::PaddingRight,
    DevtoolsLayoutProperty::PaddingTop,
    DevtoolsLayoutProperty::PaddingBottom,
    DevtoolsLayoutProperty::BorderLeft,
    DevtoolsLayoutProperty::BorderRight,
    DevtoolsLayoutProperty::BorderTop,
    DevtoolsLayoutProperty::BorderBottom,
    DevtoolsLayoutProperty::InsetLeft,
    DevtoolsLayoutProperty::InsetRight,
    DevtoolsLayoutProperty::InsetTop,
    DevtoolsLayoutProperty::InsetBottom,
    DevtoolsLayoutProperty::ColumnGap,
    DevtoolsLayoutProperty::RowGap,
    DevtoolsLayoutProperty::GridTemplateColumns,
    DevtoolsLayoutProperty::GridTemplateRows,
    DevtoolsLayoutProperty::GridAutoColumns,
    DevtoolsLayoutProperty::GridAutoRows,
    DevtoolsLayoutProperty::GridColumnStart,
    DevtoolsLayoutProperty::GridColumnEnd,
    DevtoolsLayoutProperty::GridRowStart,
    DevtoolsLayoutProperty::GridRowEnd,
    DevtoolsLayoutProperty::FlexBasis,
    DevtoolsLayoutProperty::FlexGrow,
    DevtoolsLayoutProperty::FlexShrink,
    DevtoolsLayoutProperty::AspectRatio,
    DevtoolsLayoutProperty::ScrollbarWidth,
];

const LENGTH_UNITS: &[DevtoolsLayoutUnit] =
    &[DevtoolsLayoutUnit::Pixels, DevtoolsLayoutUnit::Percent];
const PIXEL_UNITS: &[DevtoolsLayoutUnit] = &[DevtoolsLayoutUnit::Pixels];
const GRID_TRACK_UNITS: &[DevtoolsLayoutUnit] = &[
    DevtoolsLayoutUnit::Pixels,
    DevtoolsLayoutUnit::Percent,
    DevtoolsLayoutUnit::Fraction,
];
const UNITLESS_UNITS: &[DevtoolsLayoutUnit] = &[DevtoolsLayoutUnit::Unitless];

impl DevtoolsLayoutProperty {
    pub const fn label(self) -> &'static str {
        layout_property_descriptor(self).label
    }

    pub const fn supported_units(self) -> &'static [DevtoolsLayoutUnit] {
        layout_property_descriptor(self).units
    }

    pub const fn default_unit(self) -> DevtoolsLayoutUnit {
        self.supported_units()[0]
    }

    pub fn supports_unit(self, unit: DevtoolsLayoutUnit) -> bool {
        self.supported_units().contains(&unit)
    }

    pub const fn allows_negative(self) -> bool {
        layout_property_descriptor(self).allows_negative
    }

    pub const fn requires_integer(self) -> bool {
        layout_property_descriptor(self).requires_integer
    }

    pub(super) fn accepts_value(self, value: f32) -> bool {
        value.is_finite()
            && (value >= 0.0 || self.allows_negative())
            && (!self.requires_integer()
                || (value.fract() == 0.0 && value >= i16::MIN as f32 && value <= i16::MAX as f32))
    }
}

/// Unit used by a live layout override. Percent values use the user-facing 0–100 scale.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DevtoolsLayoutUnit {
    Pixels,
    Percent,
    Fraction,
    Unitless,
}

impl DevtoolsLayoutUnit {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pixels => "px",
            Self::Percent => "%",
            Self::Fraction => "fr",
            Self::Unitless => "",
        }
    }
}

/// Exact value and unit supplied to the transient Devtools layout layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevtoolsLayoutValue {
    pub value: f32,
    pub unit: DevtoolsLayoutUnit,
}

impl DevtoolsLayoutValue {
    pub const fn new(value: f32, unit: DevtoolsLayoutUnit) -> Self {
        Self { value, unit }
    }
}

struct LayoutPropertyDescriptor {
    #[cfg(test)]
    property: DevtoolsLayoutProperty,
    label: &'static str,
    units: &'static [DevtoolsLayoutUnit],
    allows_negative: bool,
    requires_integer: bool,
}

macro_rules! layout_property_descriptor {
    ($property:ident, $label:literal, $units:ident, $negative:literal, $integer:literal) => {
        LayoutPropertyDescriptor {
            #[cfg(test)]
            property: DevtoolsLayoutProperty::$property,
            label: $label,
            units: $units,
            allows_negative: $negative,
            requires_integer: $integer,
        }
    };
}

const LAYOUT_PROPERTY_DESCRIPTORS: [LayoutPropertyDescriptor; DEVTOOLS_LAYOUT_PROPERTY_COUNT] = [
    layout_property_descriptor!(Width, "width", LENGTH_UNITS, false, false),
    layout_property_descriptor!(Height, "height", LENGTH_UNITS, false, false),
    layout_property_descriptor!(MinWidth, "min-width", LENGTH_UNITS, false, false),
    layout_property_descriptor!(MinHeight, "min-height", LENGTH_UNITS, false, false),
    layout_property_descriptor!(MaxWidth, "max-width", LENGTH_UNITS, false, false),
    layout_property_descriptor!(MaxHeight, "max-height", LENGTH_UNITS, false, false),
    layout_property_descriptor!(MarginLeft, "margin-left", LENGTH_UNITS, true, false),
    layout_property_descriptor!(MarginRight, "margin-right", LENGTH_UNITS, true, false),
    layout_property_descriptor!(MarginTop, "margin-top", LENGTH_UNITS, true, false),
    layout_property_descriptor!(MarginBottom, "margin-bottom", LENGTH_UNITS, true, false),
    layout_property_descriptor!(Padding, "padding", LENGTH_UNITS, false, false),
    layout_property_descriptor!(PaddingLeft, "padding-left", LENGTH_UNITS, false, false),
    layout_property_descriptor!(PaddingRight, "padding-right", LENGTH_UNITS, false, false),
    layout_property_descriptor!(PaddingTop, "padding-top", LENGTH_UNITS, false, false),
    layout_property_descriptor!(PaddingBottom, "padding-bottom", LENGTH_UNITS, false, false),
    layout_property_descriptor!(BorderLeft, "border-left", LENGTH_UNITS, false, false),
    layout_property_descriptor!(BorderRight, "border-right", LENGTH_UNITS, false, false),
    layout_property_descriptor!(BorderTop, "border-top", LENGTH_UNITS, false, false),
    layout_property_descriptor!(BorderBottom, "border-bottom", LENGTH_UNITS, false, false),
    layout_property_descriptor!(InsetLeft, "left", LENGTH_UNITS, true, false),
    layout_property_descriptor!(InsetRight, "right", LENGTH_UNITS, true, false),
    layout_property_descriptor!(InsetTop, "top", LENGTH_UNITS, true, false),
    layout_property_descriptor!(InsetBottom, "bottom", LENGTH_UNITS, true, false),
    layout_property_descriptor!(Gap, "gap", LENGTH_UNITS, false, false),
    layout_property_descriptor!(ColumnGap, "column-gap", LENGTH_UNITS, false, false),
    layout_property_descriptor!(RowGap, "row-gap", LENGTH_UNITS, false, false),
    layout_property_descriptor!(
        GridTemplateColumns,
        "grid-template-columns",
        GRID_TRACK_UNITS,
        false,
        false
    ),
    layout_property_descriptor!(
        GridTemplateRows,
        "grid-template-rows",
        GRID_TRACK_UNITS,
        false,
        false
    ),
    layout_property_descriptor!(
        GridAutoColumns,
        "grid-auto-columns",
        GRID_TRACK_UNITS,
        false,
        false
    ),
    layout_property_descriptor!(
        GridAutoRows,
        "grid-auto-rows",
        GRID_TRACK_UNITS,
        false,
        false
    ),
    layout_property_descriptor!(
        GridColumnStart,
        "grid-column-start",
        UNITLESS_UNITS,
        true,
        true
    ),
    layout_property_descriptor!(GridColumnEnd, "grid-column-end", UNITLESS_UNITS, true, true),
    layout_property_descriptor!(GridRowStart, "grid-row-start", UNITLESS_UNITS, true, true),
    layout_property_descriptor!(GridRowEnd, "grid-row-end", UNITLESS_UNITS, true, true),
    layout_property_descriptor!(FlexBasis, "flex-basis", LENGTH_UNITS, false, false),
    layout_property_descriptor!(FlexGrow, "flex-grow", UNITLESS_UNITS, false, false),
    layout_property_descriptor!(FlexShrink, "flex-shrink", UNITLESS_UNITS, false, false),
    layout_property_descriptor!(AspectRatio, "aspect-ratio", UNITLESS_UNITS, false, false),
    layout_property_descriptor!(ScrollbarWidth, "scrollbar-width", PIXEL_UNITS, false, false),
];

const fn layout_property_descriptor(
    property: DevtoolsLayoutProperty,
) -> &'static LayoutPropertyDescriptor {
    &LAYOUT_PROPERTY_DESCRIPTORS[property as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_property_descriptors_cover_every_discriminant() {
        for (index, descriptor) in LAYOUT_PROPERTY_DESCRIPTORS.iter().enumerate() {
            assert_eq!(descriptor.property as usize, index);
            assert!(!descriptor.label.is_empty());
            assert!(!descriptor.units.is_empty());
        }
    }
}
