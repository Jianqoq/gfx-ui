/// A primitive-owned visual property that can be edited without replacing its authored binding.
#[repr(usize)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DevtoolsStyleProperty {
    RectOpacity,
    RectRadiusTopLeft,
    RectRadiusTopRight,
    RectRadiusBottomRight,
    RectRadiusBottomLeft,
    TextFontSize,
    TextLineHeight,
    TextLetterSpacing,
}

pub const DEVTOOLS_STYLE_PROPERTY_COUNT: usize =
    DevtoolsStyleProperty::TextLetterSpacing as usize + 1;

/// Element-style properties rendered by the built-in Devtools editor, in presentation order.
pub const DEVTOOLS_STYLE_PROPERTIES: [DevtoolsStyleProperty; DEVTOOLS_STYLE_PROPERTY_COUNT] = [
    DevtoolsStyleProperty::RectOpacity,
    DevtoolsStyleProperty::RectRadiusTopLeft,
    DevtoolsStyleProperty::RectRadiusTopRight,
    DevtoolsStyleProperty::RectRadiusBottomRight,
    DevtoolsStyleProperty::RectRadiusBottomLeft,
    DevtoolsStyleProperty::TextFontSize,
    DevtoolsStyleProperty::TextLineHeight,
    DevtoolsStyleProperty::TextLetterSpacing,
];

impl DevtoolsStyleProperty {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RectOpacity => "opacity",
            Self::RectRadiusTopLeft => "radius top-left",
            Self::RectRadiusTopRight => "radius top-right",
            Self::RectRadiusBottomRight => "radius bottom-right",
            Self::RectRadiusBottomLeft => "radius bottom-left",
            Self::TextFontSize => "font size",
            Self::TextLineHeight => "line height",
            Self::TextLetterSpacing => "letter spacing",
        }
    }

    pub const fn unit_label(self) -> &'static str {
        match self {
            Self::RectOpacity => "",
            Self::RectRadiusTopLeft
            | Self::RectRadiusTopRight
            | Self::RectRadiusBottomRight
            | Self::RectRadiusBottomLeft
            | Self::TextFontSize
            | Self::TextLineHeight => "px",
            Self::TextLetterSpacing => "em",
        }
    }

    pub const fn allows_negative(self) -> bool {
        matches!(self, Self::TextLetterSpacing)
    }

    pub fn accepts_value(self, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match self {
            Self::RectOpacity => (0.0..=1.0).contains(&value),
            Self::RectRadiusTopLeft
            | Self::RectRadiusTopRight
            | Self::RectRadiusBottomRight
            | Self::RectRadiusBottomLeft => value >= 0.0,
            Self::TextFontSize | Self::TextLineHeight => value > 0.0,
            Self::TextLetterSpacing => true,
        }
    }
}

/// Primitive-owned style values captured together with one widget trace row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevtoolsStyleSnapshot {
    values: [Option<f32>; DEVTOOLS_STYLE_PROPERTY_COUNT],
}

impl Default for DevtoolsStyleSnapshot {
    fn default() -> Self {
        Self {
            values: [None; DEVTOOLS_STYLE_PROPERTY_COUNT],
        }
    }
}

impl DevtoolsStyleSnapshot {
    pub fn value(self, property: DevtoolsStyleProperty) -> Option<f32> {
        self.values[property as usize]
    }

    pub(crate) fn set(&mut self, property: DevtoolsStyleProperty, value: f32) {
        self.values[property as usize] = Some(value);
    }
}
