//! Convenience constructors for style values used by the `#[style(...)]` DSL.
//!
//! Taffy uses different value types for size, padding/border/gap, and
//! margin/inset. These helpers keep style blocks concise while still returning
//! the exact type expected by each layout setter.
//!
//! Use [`px`] / [`pct`] with any [`crate::layout::StyleExt`]
//! setter: `Px` / `Pct` convert into the correct `taffy` type inside [`crate::var::VarCellArg`].

use crate::var::VarCellArg;

pub struct Pct(f32);
pub struct Px(f32);

impl From<Px> for taffy::LengthPercentage {
    fn from(px: Px) -> Self {
        Self::length(px.0)
    }
}

impl From<Pct> for taffy::LengthPercentage {
    fn from(pct: Pct) -> Self {
        Self::percent(pct.0 / 100.0)
    }
}

impl From<Px> for taffy::LengthPercentageAuto {
    fn from(px: Px) -> Self {
        Self::length(px.0)
    }
}

impl From<Pct> for taffy::LengthPercentageAuto {
    fn from(pct: Pct) -> Self {
        Self::percent(pct.0 / 100.0)
    }
}

impl From<Px> for taffy::Dimension {
    fn from(px: Px) -> Self {
        Self::length(px.0)
    }
}

impl From<Pct> for taffy::Dimension {
    fn from(pct: Pct) -> Self {
        Self::percent(pct.0 / 100.0)
    }
}

impl<'a> From<Px> for VarCellArg<'a, taffy::Dimension> {
    fn from(px: Px) -> Self {
        VarCellArg::Value(taffy::Dimension::length(px.0))
    }
}

impl<'a> From<Pct> for VarCellArg<'a, taffy::Dimension> {
    fn from(pct: Pct) -> Self {
        VarCellArg::Value(taffy::Dimension::percent(pct.0 / 100.0))
    }
}

impl<'a> From<Px> for VarCellArg<'a, taffy::LengthPercentage> {
    fn from(px: Px) -> Self {
        VarCellArg::Value(px.into())
    }
}

impl<'a> From<Pct> for VarCellArg<'a, taffy::LengthPercentage> {
    fn from(pct: Pct) -> Self {
        VarCellArg::Value(pct.into())
    }
}

impl<'a> From<Px> for VarCellArg<'a, taffy::LengthPercentageAuto> {
    fn from(px: Px) -> Self {
        VarCellArg::Value(taffy::LengthPercentageAuto::length(px.0))
    }
}

impl<'a> From<Pct> for VarCellArg<'a, taffy::LengthPercentageAuto> {
    fn from(pct: Pct) -> Self {
        VarCellArg::Value(taffy::LengthPercentageAuto::percent(pct.0 / 100.0))
    }
}

/// Pixel length for layout fields (`width`, `height`, `padding`, `margin`, …).
pub fn px(value: f32) -> Px {
    Px(value)
}

/// Percent for layout fields — CSS-style so `pct(50.0)` means 50% (Taffy stores `0.5`).
pub fn pct(value: f32) -> Pct {
    Pct(value)
}

/// Auto value for auto-capable fields such as `margin` and `inset`.
pub fn auto() -> taffy::LengthPercentageAuto {
    taffy::LengthPercentageAuto::auto()
}

pub fn dimension_auto() -> taffy::Dimension {
    taffy::Dimension::auto()
}

pub fn relative() -> taffy::Position {
    taffy::Position::Relative
}

pub fn absolute() -> taffy::Position {
    taffy::Position::Absolute
}

// Unqualified helpers retain CSS default overflow alignment. Adding SAFE here changes
// negative-free-space layout to start alignment, moving fixed-height control text.
pub fn align_start() -> taffy::AlignItems {
    taffy::AlignItems::START
}

pub fn align_center() -> taffy::AlignItems {
    taffy::AlignItems::CENTER
}

pub fn align_end() -> taffy::AlignItems {
    taffy::AlignItems::END
}

pub fn align_flex_start() -> taffy::AlignItems {
    taffy::AlignItems::FLEX_START
}

pub fn align_flex_end() -> taffy::AlignItems {
    taffy::AlignItems::FLEX_END
}

pub fn justify_center() -> taffy::JustifyContent {
    taffy::JustifyContent::CENTER
}

pub fn justify_flex_start() -> taffy::JustifyContent {
    taffy::JustifyContent::FLEX_START
}

pub fn justify_flex_end() -> taffy::JustifyContent {
    taffy::JustifyContent::FLEX_END
}

pub fn justify_space_between() -> taffy::JustifyContent {
    taffy::JustifyContent::SPACE_BETWEEN
}

pub fn justify_space_around() -> taffy::JustifyContent {
    taffy::JustifyContent::SPACE_AROUND
}

pub fn flex() -> taffy::Display {
    taffy::Display::Flex
}

pub fn grid() -> taffy::Display {
    taffy::Display::Grid
}

pub fn fr(value: f32) -> taffy::TrackSizingFunction {
    taffy::prelude::fr(value)
}

pub fn col(value: f32) -> taffy::GridTemplateComponent<String> {
    taffy::GridTemplateComponent::Single(fr(value))
}

pub fn flex_column() -> taffy::FlexDirection {
    taffy::FlexDirection::Column
}

pub fn flex_row() -> taffy::FlexDirection {
    taffy::FlexDirection::Row
}

pub fn flex_start() -> taffy::JustifyContent {
    taffy::JustifyContent::FLEX_START
}

pub fn flex_end() -> taffy::JustifyContent {
    taffy::JustifyContent::FLEX_END
}

pub fn space_between() -> taffy::JustifyContent {
    taffy::JustifyContent::SPACE_BETWEEN
}

pub fn overflow_hidden() -> taffy::Overflow {
    taffy::Overflow::Hidden
}

pub fn align_stretch() -> taffy::AlignItems {
    taffy::AlignItems::STRETCH
}

pub fn overflow_scroll() -> taffy::Overflow {
    taffy::Overflow::Scroll
}

pub fn overflow_visible() -> taffy::Overflow {
    taffy::Overflow::Visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use taffy::{
        Style, TaffyTree,
        geometry::{Rect, Size},
        style::{AvailableSpace, Dimension, LengthPercentage},
    };
    #[test]
    fn unqualified_cross_alignment_keeps_css_overflow_instead_of_falling_back_to_start() {
        for (alignment, expected) in [
            (align_center(), 6.0),
            (align_end(), 3.0),
            (align_flex_end(), 3.0),
        ] {
            let mut tree = TaffyTree::<()>::new();
            let child = tree
                .new_leaf(Style {
                    size: Size {
                        width: Dimension::length(20.0),
                        height: Dimension::length(20.0),
                    },
                    ..Default::default()
                })
                .unwrap();
            let parent = tree
                .new_with_children(
                    Style {
                        size: Size {
                            width: Dimension::length(220.0),
                            height: Dimension::length(32.0),
                        },
                        padding: Rect {
                            left: LengthPercentage::length(10.0),
                            right: LengthPercentage::length(8.0),
                            top: LengthPercentage::length(8.0),
                            bottom: LengthPercentage::length(8.0),
                        },
                        border: Rect {
                            left: LengthPercentage::length(1.0),
                            right: LengthPercentage::length(1.0),
                            top: LengthPercentage::length(1.0),
                            bottom: LengthPercentage::length(1.0),
                        },
                        align_items: alignment,
                        ..Default::default()
                    },
                    &[child],
                )
                .unwrap();
            tree.compute_layout(
                parent,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            )
            .unwrap();
            assert_eq!(tree.layout(child).unwrap().location.y, expected);
        }
    }
    #[test]
    fn unqualified_main_alignment_keeps_overflow_even_when_children_cannot_shrink() {
        for (alignment, expected) in [
            (justify_center(), -30.0),
            (justify_flex_end(), -60.0),
            (flex_end(), -60.0),
        ] {
            let mut tree = TaffyTree::<()>::new();
            let child = tree
                .new_leaf(Style {
                    size: Size {
                        width: Dimension::length(100.0),
                        height: Dimension::length(20.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                })
                .unwrap();
            let parent = tree
                .new_with_children(
                    Style {
                        size: Size {
                            width: Dimension::length(40.0),
                            height: Dimension::length(32.0),
                        },
                        justify_content: alignment,
                        ..Default::default()
                    },
                    &[child],
                )
                .unwrap();
            tree.compute_layout(
                parent,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            )
            .unwrap();
            assert_eq!(tree.layout(child).unwrap().location.x, expected);
        }
    }
}
