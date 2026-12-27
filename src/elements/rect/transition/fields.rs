use super::value::Value;
use crate::{
    Brush,
    elements::rect::{BorderRadius, BorderWidths, RectProps},
    layout::layout_style::Style,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Field {
    Width,
    Height,
    MinWidth,
    MinHeight,
    MaxWidth,
    MaxHeight,
    Left,
    Right,
    Top,
    Bottom,
    PaddingLeft,
    PaddingRight,
    PaddingTop,
    PaddingBottom,
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    BorderLeft,
    BorderRight,
    BorderTop,
    BorderBottom,
    GapX,
    GapY,
    FlexBasis,
    FlexGrow,
    FlexShrink,
    Aspect,
    Background,
    BorderColor,
    Opacity,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Blur,
    Saturation,
}
impl Field {
    pub fn layout(self) -> bool {
        self < Self::Background
    }
    pub fn border_width(self) -> bool {
        matches!(
            self,
            Self::BorderLeft | Self::BorderRight | Self::BorderTop | Self::BorderBottom
        )
    }
}
pub(super) fn inputs(style: &Style, props: &RectProps) -> [(Field, Option<Value>); 37] {
    use Field::*;
    let number = |n: f32| n.is_finite().then_some(Value::Number(n));
    let solid = |brush: &Brush, space| match brush {
        Brush::Solid(c) => Some(Value::Color(*c, space)),
        _ => None,
    };
    let radius = props.border_radius.get();
    [
        (Width, Value::length(style.preferred_width().into_raw())),
        (Height, Value::length(style.height.get().into_raw())),
        (MinWidth, Value::length(style.min_width.get().into_raw())),
        (MinHeight, Value::length(style.min_height.get().into_raw())),
        (MaxWidth, Value::length(style.max_width.get().into_raw())),
        (MaxHeight, Value::length(style.max_height.get().into_raw())),
        (Left, Value::length(style.inset_left.get().into_raw())),
        (Right, Value::length(style.inset_right.get().into_raw())),
        (Top, Value::length(style.inset_top.get().into_raw())),
        (Bottom, Value::length(style.inset_bottom.get().into_raw())),
        (
            PaddingLeft,
            Value::length(style.padding_left.get().into_raw()),
        ),
        (
            PaddingRight,
            Value::length(style.padding_right.get().into_raw()),
        ),
        (
            PaddingTop,
            Value::length(style.padding_top.get().into_raw()),
        ),
        (
            PaddingBottom,
            Value::length(style.padding_bottom.get().into_raw()),
        ),
        (
            MarginLeft,
            Value::length(style.margin_left.get().into_raw()),
        ),
        (
            MarginRight,
            Value::length(style.margin_right.get().into_raw()),
        ),
        (MarginTop, Value::length(style.margin_top.get().into_raw())),
        (
            MarginBottom,
            Value::length(style.margin_bottom.get().into_raw()),
        ),
        (
            BorderLeft,
            Value::length(style.border_left.get().into_raw()),
        ),
        (
            BorderRight,
            Value::length(style.border_right.get().into_raw()),
        ),
        (BorderTop, Value::length(style.border_top.get().into_raw())),
        (
            BorderBottom,
            Value::length(style.border_bottom.get().into_raw()),
        ),
        (GapX, Value::length(style.gap_width.get().into_raw())),
        (GapY, Value::length(style.gap_height.get().into_raw())),
        (FlexBasis, Value::length(style.flex_basis.get().into_raw())),
        (FlexGrow, number(style.flex_grow.get())),
        (FlexShrink, number(style.flex_shrink.get())),
        (Aspect, style.aspect_ratio.get().and_then(number)),
        (Background, solid(&props.color.get(), props.color_space)),
        (
            BorderColor,
            solid(&props.border_color.get(), props.border_color_space),
        ),
        (Opacity, number(props.opacity.get())),
        (TopLeft, number(radius.top_left)),
        (TopRight, number(radius.top_right)),
        (BottomLeft, number(radius.bottom_left)),
        (BottomRight, number(radius.bottom_right)),
        (
            Blur,
            props.backdrop_blur.as_ref().and_then(|v| number(v.get())),
        ),
        (
            Saturation,
            props
                .backdrop_saturation
                .as_ref()
                .and_then(|v| number(v.get())),
        ),
    ]
}
pub(super) fn apply(style: &mut Style, field: Field, value: Value) {
    use Field::*;
    let dimension = || match value {
        Value::Length { px: 0., percent } => taffy::Dimension::percent(percent),
        Value::Length { px, percent: 0. } => taffy::Dimension::length(px),
        _ => unreachable!("mixed units are not supported by official TaffyTree"),
    };
    let auto = || match value {
        Value::Length { px: 0., percent } => taffy::LengthPercentageAuto::percent(percent),
        Value::Length { px, percent: 0. } => taffy::LengthPercentageAuto::length(px),
        _ => unreachable!("mixed units are not supported by official TaffyTree"),
    };
    let length = || match value {
        Value::Length { px: 0., percent } => taffy::LengthPercentage::percent(percent),
        Value::Length { px, percent: 0. } => taffy::LengthPercentage::length(px),
        _ => unreachable!("mixed units are not supported by official TaffyTree"),
    };
    macro_rules! set {($($field:ident=>$property:ident:$convert:ident),*$(,)?)=>{match field {$($field=>style.$property.set_value($convert()),)*_=>{}}};}
    set! {
        Width=>width:dimension,Height=>height:dimension,FlexBasis=>flex_basis:dimension,
        MinWidth=>min_width:auto,MinHeight=>min_height:auto,MaxWidth=>max_width:auto,MaxHeight=>max_height:auto,
        Left=>inset_left:auto,Right=>inset_right:auto,Top=>inset_top:auto,Bottom=>inset_bottom:auto,
        MarginLeft=>margin_left:auto,MarginRight=>margin_right:auto,MarginTop=>margin_top:auto,MarginBottom=>margin_bottom:auto,
        PaddingLeft=>padding_left:length,PaddingRight=>padding_right:length,PaddingTop=>padding_top:length,PaddingBottom=>padding_bottom:length,
        BorderLeft=>border_left:length,BorderRight=>border_right:length,BorderTop=>border_top:length,BorderBottom=>border_bottom:length,
        GapX=>gap_width:length,GapY=>gap_height:length,
    }
    match field {
        FlexGrow => style.flex_grow.set_value(value.resolve(0.)),
        FlexShrink => style.flex_shrink.set_value(value.resolve(0.)),
        Aspect => style.aspect_ratio.set_value(Some(value.resolve(0.))),
        _ => {}
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Paint {
    pub background: Option<Brush>,
    pub border: Option<Brush>,
    pub opacity: Option<f32>,
    pub radius: Option<BorderRadius>,
    pub blur: Option<f32>,
    pub saturation: Option<f32>,
    pub widths: Option<BorderWidths>,
}
impl Paint {
    pub(super) fn set(
        &mut self,
        field: Field,
        value: Value,
        source: BorderRadius,
        source_widths: BorderWidths,
    ) {
        use Field::*;
        if field.border_width() {
            let widths = self.widths.get_or_insert(source_widths);
            let value = value.resolve(0.).max(0.);
            match field {
                BorderLeft => widths.left = value,
                BorderRight => widths.right = value,
                BorderTop => widths.top = value,
                BorderBottom => widths.bottom = value,
                _ => unreachable!(),
            }
            return;
        }
        match (field, value) {
            (Background, Value::Color(c, _)) => self.background = Some(Brush::Solid(c)),
            (BorderColor, Value::Color(c, _)) => self.border = Some(Brush::Solid(c)),
            (Opacity, Value::Number(v)) => self.opacity = Some(v),
            (TopLeft | TopRight | BottomLeft | BottomRight, Value::Number(v)) => {
                let radius = self.radius.get_or_insert(source);
                let v = v.max(0.);
                match field {
                    TopLeft => radius.top_left = v,
                    TopRight => radius.top_right = v,
                    BottomLeft => radius.bottom_left = v,
                    BottomRight => radius.bottom_right = v,
                    _ => unreachable!(),
                }
            }
            (Blur, Value::Number(v)) => self.blur = Some(v.max(0.)),
            (Saturation, Value::Number(v)) => self.saturation = Some(v.max(0.)),
            _ => {}
        }
    }
}
