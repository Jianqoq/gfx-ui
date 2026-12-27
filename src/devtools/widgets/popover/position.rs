mod geometry;

/// Preferred edge and alignment of a popover relative to its trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PopoverPlacement {
    #[default]
    BottomStart,
    Bottom,
    BottomEnd,
    TopStart,
    Top,
    TopEnd,
    RightStart,
    Right,
    RightEnd,
    LeftStart,
    Left,
    LeftEnd,
}

impl PopoverPlacement {
    fn opposite(self) -> Self {
        match self {
            Self::BottomStart => Self::TopStart,
            Self::Bottom => Self::Top,
            Self::BottomEnd => Self::TopEnd,
            Self::TopStart => Self::BottomStart,
            Self::Top => Self::Bottom,
            Self::TopEnd => Self::BottomEnd,
            Self::RightStart => Self::LeftStart,
            Self::Right => Self::Left,
            Self::RightEnd => Self::LeftEnd,
            Self::LeftStart => Self::RightStart,
            Self::Left => Self::Right,
            Self::LeftEnd => Self::RightEnd,
        }
    }

    fn is_vertical(self) -> bool {
        matches!(
            self,
            Self::BottomStart
                | Self::Bottom
                | Self::BottomEnd
                | Self::TopStart
                | Self::Top
                | Self::TopEnd
        )
    }
}

/// Logical window padding kept around a positioned popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopoverPadding {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl PopoverPadding {
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
}

impl Default for PopoverPadding {
    fn default() -> Self {
        Self::all(8.0)
    }
}

/// Layout behavior of a statically owned popover panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopoverStyleArgs {
    pub placement: PopoverPlacement,
    pub gap: f32,
    pub viewport_padding: PopoverPadding,
}

impl Default for PopoverStyleArgs {
    fn default() -> Self {
        Self {
            placement: PopoverPlacement::default(),
            gap: 4.0,
            viewport_padding: PopoverPadding::default(),
        }
    }
}

impl PopoverStyleArgs {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        for (value, property) in [
            (self.gap, "Popover.gap"),
            (self.viewport_padding.top, "Popover.padding.top"),
            (self.viewport_padding.right, "Popover.padding.right"),
            (self.viewport_padding.bottom, "Popover.padding.bottom"),
            (self.viewport_padding.left, "Popover.padding.left"),
        ] {
            crate::devtools::widgets::geometry::non_negative(value, property)?;
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResolvedPosition {
    pub(crate) origin: (f32, f32),
    pub(crate) placement: PopoverPlacement,
}

#[cfg(test)]
pub(crate) fn resolve_position(
    trigger_origin: (f32, f32),
    trigger_size: (f32, f32),
    content_size: (f32, f32),
    window_size: (f32, f32),
    style: PopoverStyleArgs,
) -> anyhow::Result<ResolvedPosition> {
    resolve_position_with_opposite_gap(
        trigger_origin,
        trigger_size,
        content_size,
        window_size,
        style,
        style.gap,
    )
}

pub(crate) fn resolve_position_with_opposite_gap(
    trigger_origin: (f32, f32),
    trigger_size: (f32, f32),
    content_size: (f32, f32),
    window_size: (f32, f32),
    style: PopoverStyleArgs,
    opposite_gap: f32,
) -> anyhow::Result<ResolvedPosition> {
    let style = style.validate()?;
    crate::devtools::widgets::geometry::finite(trigger_origin.0, "Popover.anchor.x")?;
    crate::devtools::widgets::geometry::finite(trigger_origin.1, "Popover.anchor.y")?;
    crate::devtools::widgets::geometry::size(trigger_size, "Popover.anchor.size")?;
    crate::devtools::widgets::geometry::size(content_size, "Popover.content.size")?;
    crate::devtools::widgets::geometry::size(window_size, "Popover.window.size")?;
    crate::devtools::widgets::geometry::non_negative(opposite_gap, "Popover.opposite_gap")?;
    Ok(geometry::resolve(
        trigger_origin,
        trigger_size,
        content_size,
        window_size,
        style,
        opposite_gap,
    ))
}

#[cfg(test)]
mod tests;
