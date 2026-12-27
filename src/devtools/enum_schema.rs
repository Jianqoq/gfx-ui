/// A discrete Taffy layout property edited through a Devtools dropdown.
#[repr(usize)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DevtoolsLayoutEnumProperty {
    Display,
    BoxSizing,
    Direction,
    OverflowX,
    OverflowY,
    Position,
    AlignItems,
    AlignSelf,
    JustifyItems,
    JustifySelf,
    AlignContent,
    JustifyContent,
    TextAlign,
    FlexDirection,
    FlexWrap,
    GridAutoFlow,
    Float,
    Clear,
}

pub const DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT: usize =
    DevtoolsLayoutEnumProperty::Clear as usize + 1;

pub const DEVTOOLS_LAYOUT_ENUM_PROPERTIES: [DevtoolsLayoutEnumProperty;
    DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT] = [
    DevtoolsLayoutEnumProperty::Display,
    DevtoolsLayoutEnumProperty::BoxSizing,
    DevtoolsLayoutEnumProperty::Direction,
    DevtoolsLayoutEnumProperty::OverflowX,
    DevtoolsLayoutEnumProperty::OverflowY,
    DevtoolsLayoutEnumProperty::Position,
    DevtoolsLayoutEnumProperty::AlignItems,
    DevtoolsLayoutEnumProperty::AlignSelf,
    DevtoolsLayoutEnumProperty::JustifyItems,
    DevtoolsLayoutEnumProperty::JustifySelf,
    DevtoolsLayoutEnumProperty::AlignContent,
    DevtoolsLayoutEnumProperty::JustifyContent,
    DevtoolsLayoutEnumProperty::TextAlign,
    DevtoolsLayoutEnumProperty::FlexDirection,
    DevtoolsLayoutEnumProperty::FlexWrap,
    DevtoolsLayoutEnumProperty::GridAutoFlow,
    DevtoolsLayoutEnumProperty::Float,
    DevtoolsLayoutEnumProperty::Clear,
];

const DISPLAY_OPTIONS: &[&str] = &["flex", "block", "grid", "none"];
const BOX_SIZING_OPTIONS: &[&str] = &["border-box", "content-box"];
const DIRECTION_OPTIONS: &[&str] = &["ltr", "rtl"];
const OVERFLOW_OPTIONS: &[&str] = &["visible", "clip", "hidden", "scroll"];
const POSITION_OPTIONS: &[&str] = &["relative", "absolute"];
const ALIGN_ITEMS_OPTIONS: &[&str] = &[
    "normal",
    "start",
    "end",
    "flex-start",
    "flex-end",
    "center",
    "baseline",
    "stretch",
    "safe start",
    "safe end",
    "safe flex-start",
    "safe flex-end",
    "safe center",
];
const ALIGN_SELF_OPTIONS: &[&str] = &[
    "auto",
    "normal",
    "start",
    "end",
    "flex-start",
    "flex-end",
    "center",
    "baseline",
    "stretch",
    "safe start",
    "safe end",
    "safe flex-start",
    "safe flex-end",
    "safe center",
];
const ALIGN_CONTENT_OPTIONS: &[&str] = &[
    "normal",
    "start",
    "end",
    "flex-start",
    "flex-end",
    "center",
    "stretch",
    "space-between",
    "space-evenly",
    "space-around",
    "safe start",
    "safe end",
    "safe flex-start",
    "safe flex-end",
    "safe center",
];
const TEXT_ALIGN_OPTIONS: &[&str] = &["auto", "legacy-left", "legacy-right", "legacy-center"];
const FLEX_DIRECTION_OPTIONS: &[&str] = &["row", "column", "row-reverse", "column-reverse"];
const FLEX_WRAP_OPTIONS: &[&str] = &["nowrap", "wrap", "wrap-reverse"];
const GRID_AUTO_FLOW_OPTIONS: &[&str] = &["row", "column", "row dense", "column dense"];
const FLOAT_OPTIONS: &[&str] = &["none", "left", "right"];
const CLEAR_OPTIONS: &[&str] = &["none", "left", "right", "both"];

const DISPLAY_VALUES: &[taffy::Display] = &[
    taffy::Display::Flex,
    taffy::Display::Block,
    taffy::Display::Grid,
    taffy::Display::None,
];
const BOX_SIZING_VALUES: &[taffy::BoxSizing] =
    &[taffy::BoxSizing::BorderBox, taffy::BoxSizing::ContentBox];
const DIRECTION_VALUES: &[taffy::Direction] = &[taffy::Direction::Ltr, taffy::Direction::Rtl];
const OVERFLOW_VALUES: &[taffy::Overflow] = &[
    taffy::Overflow::Visible,
    taffy::Overflow::Clip,
    taffy::Overflow::Hidden,
    taffy::Overflow::Scroll,
];
const POSITION_VALUES: &[taffy::Position] = &[taffy::Position::Relative, taffy::Position::Absolute];
const ALIGN_ITEMS_VALUES: &[taffy::AlignItems] = &[
    taffy::AlignItems::NORMAL,
    taffy::AlignItems::START,
    taffy::AlignItems::END,
    taffy::AlignItems::FLEX_START,
    taffy::AlignItems::FLEX_END,
    taffy::AlignItems::CENTER,
    taffy::AlignItems::BASELINE,
    taffy::AlignItems::STRETCH,
    taffy::AlignItems::SAFE_START,
    taffy::AlignItems::SAFE_END,
    taffy::AlignItems::SAFE_FLEX_START,
    taffy::AlignItems::SAFE_FLEX_END,
    taffy::AlignItems::SAFE_CENTER,
];
const ALIGN_CONTENT_VALUES: &[taffy::AlignContent] = &[
    taffy::AlignContent::NORMAL,
    taffy::AlignContent::START,
    taffy::AlignContent::END,
    taffy::AlignContent::FLEX_START,
    taffy::AlignContent::FLEX_END,
    taffy::AlignContent::CENTER,
    taffy::AlignContent::STRETCH,
    taffy::AlignContent::SPACE_BETWEEN,
    taffy::AlignContent::SPACE_EVENLY,
    taffy::AlignContent::SPACE_AROUND,
    taffy::AlignContent::SAFE_START,
    taffy::AlignContent::SAFE_END,
    taffy::AlignContent::SAFE_FLEX_START,
    taffy::AlignContent::SAFE_FLEX_END,
    taffy::AlignContent::SAFE_CENTER,
];
const TEXT_ALIGN_VALUES: &[taffy::TextAlign] = &[
    taffy::TextAlign::Auto,
    taffy::TextAlign::LegacyLeft,
    taffy::TextAlign::LegacyRight,
    taffy::TextAlign::LegacyCenter,
];
const FLEX_DIRECTION_VALUES: &[taffy::FlexDirection] = &[
    taffy::FlexDirection::Row,
    taffy::FlexDirection::Column,
    taffy::FlexDirection::RowReverse,
    taffy::FlexDirection::ColumnReverse,
];
const FLEX_WRAP_VALUES: &[taffy::FlexWrap] = &[
    taffy::FlexWrap::NoWrap,
    taffy::FlexWrap::Wrap,
    taffy::FlexWrap::WrapReverse,
];
const GRID_AUTO_FLOW_VALUES: &[taffy::GridAutoFlow] = &[
    taffy::GridAutoFlow::Row,
    taffy::GridAutoFlow::Column,
    taffy::GridAutoFlow::RowDense,
    taffy::GridAutoFlow::ColumnDense,
];
const FLOAT_VALUES: &[taffy::Float] =
    &[taffy::Float::None, taffy::Float::Left, taffy::Float::Right];
const CLEAR_VALUES: &[taffy::Clear] = &[
    taffy::Clear::None,
    taffy::Clear::Left,
    taffy::Clear::Right,
    taffy::Clear::Both,
];

impl DevtoolsLayoutEnumProperty {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::BoxSizing => "box-sizing",
            Self::Direction => "direction",
            Self::OverflowX => "overflow-x",
            Self::OverflowY => "overflow-y",
            Self::Position => "position",
            Self::AlignItems => "align-items",
            Self::AlignSelf => "align-self",
            Self::JustifyItems => "justify-items",
            Self::JustifySelf => "justify-self",
            Self::AlignContent => "align-content",
            Self::JustifyContent => "justify-content",
            Self::TextAlign => "text-align",
            Self::FlexDirection => "flex-direction",
            Self::FlexWrap => "flex-wrap",
            Self::GridAutoFlow => "grid-auto-flow",
            Self::Float => "float",
            Self::Clear => "clear",
        }
    }

    pub const fn options(self) -> &'static [&'static str] {
        match self {
            Self::Display => DISPLAY_OPTIONS,
            Self::BoxSizing => BOX_SIZING_OPTIONS,
            Self::Direction => DIRECTION_OPTIONS,
            Self::OverflowX | Self::OverflowY => OVERFLOW_OPTIONS,
            Self::Position => POSITION_OPTIONS,
            Self::AlignItems | Self::JustifyItems => ALIGN_ITEMS_OPTIONS,
            Self::AlignSelf | Self::JustifySelf => ALIGN_SELF_OPTIONS,
            Self::AlignContent | Self::JustifyContent => ALIGN_CONTENT_OPTIONS,
            Self::TextAlign => TEXT_ALIGN_OPTIONS,
            Self::FlexDirection => FLEX_DIRECTION_OPTIONS,
            Self::FlexWrap => FLEX_WRAP_OPTIONS,
            Self::GridAutoFlow => GRID_AUTO_FLOW_OPTIONS,
            Self::Float => FLOAT_OPTIONS,
            Self::Clear => CLEAR_OPTIONS,
        }
    }
}

pub(super) fn apply_layout_enum_property(
    style: &mut taffy::Style,
    property: DevtoolsLayoutEnumProperty,
    index: usize,
) {
    match property {
        DevtoolsLayoutEnumProperty::Display => style.display = DISPLAY_VALUES[index],
        DevtoolsLayoutEnumProperty::BoxSizing => style.box_sizing = BOX_SIZING_VALUES[index],
        DevtoolsLayoutEnumProperty::Direction => style.direction = DIRECTION_VALUES[index],
        DevtoolsLayoutEnumProperty::OverflowX => style.overflow.x = OVERFLOW_VALUES[index],
        DevtoolsLayoutEnumProperty::OverflowY => style.overflow.y = OVERFLOW_VALUES[index],
        DevtoolsLayoutEnumProperty::Position => style.position = POSITION_VALUES[index],
        DevtoolsLayoutEnumProperty::AlignItems => style.align_items = ALIGN_ITEMS_VALUES[index],
        DevtoolsLayoutEnumProperty::AlignSelf => style.align_self = self_alignment(index),
        DevtoolsLayoutEnumProperty::JustifyItems => style.justify_items = ALIGN_ITEMS_VALUES[index],
        DevtoolsLayoutEnumProperty::JustifySelf => style.justify_self = self_alignment(index),
        DevtoolsLayoutEnumProperty::AlignContent => {
            style.align_content = ALIGN_CONTENT_VALUES[index]
        }
        DevtoolsLayoutEnumProperty::JustifyContent => {
            style.justify_content = ALIGN_CONTENT_VALUES[index]
        }
        DevtoolsLayoutEnumProperty::TextAlign => style.text_align = TEXT_ALIGN_VALUES[index],
        DevtoolsLayoutEnumProperty::FlexDirection => {
            style.flex_direction = FLEX_DIRECTION_VALUES[index]
        }
        DevtoolsLayoutEnumProperty::FlexWrap => style.flex_wrap = FLEX_WRAP_VALUES[index],
        DevtoolsLayoutEnumProperty::GridAutoFlow => {
            style.grid_auto_flow = GRID_AUTO_FLOW_VALUES[index]
        }
        DevtoolsLayoutEnumProperty::Float => style.float = FLOAT_VALUES[index],
        DevtoolsLayoutEnumProperty::Clear => style.clear = CLEAR_VALUES[index],
    }
}

pub(super) fn layout_enum_index(
    style: &taffy::Style,
    property: DevtoolsLayoutEnumProperty,
) -> Option<usize> {
    match property {
        DevtoolsLayoutEnumProperty::Display => find_option(DISPLAY_VALUES, style.display),
        DevtoolsLayoutEnumProperty::BoxSizing => find_option(BOX_SIZING_VALUES, style.box_sizing),
        DevtoolsLayoutEnumProperty::Direction => find_option(DIRECTION_VALUES, style.direction),
        DevtoolsLayoutEnumProperty::OverflowX => find_option(OVERFLOW_VALUES, style.overflow.x),
        DevtoolsLayoutEnumProperty::OverflowY => find_option(OVERFLOW_VALUES, style.overflow.y),
        DevtoolsLayoutEnumProperty::Position => find_option(POSITION_VALUES, style.position),
        DevtoolsLayoutEnumProperty::AlignItems => {
            find_option(ALIGN_ITEMS_VALUES, style.align_items)
        }
        DevtoolsLayoutEnumProperty::AlignSelf => self_alignment_index(style.align_self),
        DevtoolsLayoutEnumProperty::JustifyItems => {
            find_option(ALIGN_ITEMS_VALUES, style.justify_items)
        }
        DevtoolsLayoutEnumProperty::JustifySelf => self_alignment_index(style.justify_self),
        DevtoolsLayoutEnumProperty::AlignContent => {
            find_option(ALIGN_CONTENT_VALUES, style.align_content)
        }
        DevtoolsLayoutEnumProperty::JustifyContent => {
            find_option(ALIGN_CONTENT_VALUES, style.justify_content)
        }
        DevtoolsLayoutEnumProperty::TextAlign => find_option(TEXT_ALIGN_VALUES, style.text_align),
        DevtoolsLayoutEnumProperty::FlexDirection => {
            find_option(FLEX_DIRECTION_VALUES, style.flex_direction)
        }
        DevtoolsLayoutEnumProperty::FlexWrap => find_option(FLEX_WRAP_VALUES, style.flex_wrap),
        DevtoolsLayoutEnumProperty::GridAutoFlow => {
            find_option(GRID_AUTO_FLOW_VALUES, style.grid_auto_flow)
        }
        DevtoolsLayoutEnumProperty::Float => find_option(FLOAT_VALUES, style.float),
        DevtoolsLayoutEnumProperty::Clear => find_option(CLEAR_VALUES, style.clear),
    }
}

fn self_alignment(index: usize) -> Option<taffy::AlignItems> {
    index.checked_sub(1).map(|index| ALIGN_ITEMS_VALUES[index])
}

fn self_alignment_index(value: Option<taffy::AlignItems>) -> Option<usize> {
    value.map_or(Some(0), |value| {
        find_option(ALIGN_ITEMS_VALUES, value).map(|index| index + 1)
    })
}

fn find_option<T: Copy + PartialEq>(values: &[T], current: T) -> Option<usize> {
    values.iter().position(|value| *value == current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_enum_option_round_trips_through_the_taffy_style() {
        for property in DEVTOOLS_LAYOUT_ENUM_PROPERTIES {
            for index in 0..property.options().len() {
                let mut style = taffy::Style::default();
                apply_layout_enum_property(&mut style, property, index);
                assert_eq!(
                    layout_enum_index(&style, property),
                    Some(index),
                    "{property:?}"
                );
            }
        }
    }
}
