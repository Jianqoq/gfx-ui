use std::{cell::Cell, rc::Rc};

use taffy::{
    AlignContent, AlignItems, AlignSelf, BoxSizing, Clear, Dimension, Direction, Display,
    FlexDirection, FlexWrap, Float, GridAutoFlow, GridPlacement, GridTemplateAreas,
    GridTemplateComponent, JustifyContent, LengthPercentage, LengthPercentageAuto, Line, Overflow,
    Position, TextAlign, TrackSizingFunction,
};

use crate::var::{Variable, VariableCell};

/// Placement of generated visual children around ordinary content, at the same numeric order.
/// Unlike assigning extreme numeric orders, these slots still respect caller-authored order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LayoutSlot {
    Before,
    #[default]
    Content,
    After,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ExplicitLayout {
    pub width: bool,
    pub horizontal_margins: [bool; 2],
}

#[derive(Clone)]
pub struct Style {
    pub(crate) motion: Option<Box<crate::motion::native_style::NativeStyles>>,
    /// What layout strategy should be used?
    pub(crate) display: VariableCell<Display>,
    /// Placement order among flex/grid siblings, independent from authored traversal.
    pub(crate) layout_order: VariableCell<i32>,
    pub(crate) layout_slot: VariableCell<LayoutSlot>,
    /// Whether a child is display:table or not. This affects children of block layouts.
    /// This should really be part of `Display`, but it is currently seperate because table layout isn't implemented
    pub(crate) item_is_table: VariableCell<bool>,
    /// Is it a replaced element like an image or form field?
    /// <https://drafts.csswg.org/css-sizing-3/#min-content-zero>
    pub(crate) item_is_replaced: VariableCell<bool>,
    /// Should size styles apply to the content box or the border box of the node
    pub(crate) box_sizing: VariableCell<BoxSizing>,
    /// Sets the direction of text, table and grid columns, and horizontal overflow.
    pub(crate) direction: VariableCell<Direction>,
    pub(crate) contain_inline_size: VariableCell<bool>,

    // Overflow properties
    /// How children overflowing their container should affect layout
    pub(crate) overflow_x: VariableCell<Overflow>,
    pub(crate) overflow_y: VariableCell<Overflow>,
    /// How much space (in points) should be reserved for the scrollbars of `Overflow::Scroll` and `Overflow::Auto` nodes.
    pub(crate) scrollbar_width: VariableCell<f32>,

    /// Should the box be floated
    pub(crate) float: VariableCell<Float>,
    /// Should the box clear floats
    pub(crate) clear: VariableCell<Clear>,

    // Position properties
    /// What should the `position` value of this struct use as a base offset?
    pub(crate) position: VariableCell<Position>,
    /// How should the position of this element be tweaked relative to the layout defined?
    pub(crate) inset_left: VariableCell<LengthPercentageAuto>,
    pub(crate) inset_right: VariableCell<LengthPercentageAuto>,
    pub(crate) inset_top: VariableCell<LengthPercentageAuto>,
    pub(crate) inset_bottom: VariableCell<LengthPercentageAuto>,

    // Size properties
    /// Sets the initial size of the item
    pub(crate) width: VariableCell<Dimension>,
    pub(crate) width_explicit: bool,
    pub(crate) default_width: Option<Box<VariableCell<Dimension>>>,
    pub(crate) height: VariableCell<Dimension>,

    /// Controls the minimum size of the item
    pub(crate) min_width: VariableCell<LengthPercentageAuto>,
    pub(crate) min_height: VariableCell<LengthPercentageAuto>,
    /// Controls the maximum size of the item
    pub(crate) max_width: VariableCell<LengthPercentageAuto>,
    pub(crate) max_height: VariableCell<LengthPercentageAuto>,
    /// Sets the preferred aspect ratio for the item
    ///
    /// The ratio is calculated as width divided by height.
    pub(crate) aspect_ratio: VariableCell<Option<f32>>,

    // Spacing Properties
    /// How large should the margin be on each side?
    pub(crate) margin_left: VariableCell<LengthPercentageAuto>,
    pub(crate) margin_right: VariableCell<LengthPercentageAuto>,
    pub(crate) horizontal_margins_explicit: [bool; 2],
    pub(crate) margin_top: VariableCell<LengthPercentageAuto>,
    pub(crate) margin_bottom: VariableCell<LengthPercentageAuto>,
    /// How large should the padding be on each side?
    pub(crate) padding_left: VariableCell<LengthPercentage>,
    pub(crate) padding_right: VariableCell<LengthPercentage>,
    pub(crate) padding_top: VariableCell<LengthPercentage>,
    pub(crate) padding_bottom: VariableCell<LengthPercentage>,
    /// How large should the border be on each side?
    pub(crate) border_left: VariableCell<LengthPercentage>,
    pub(crate) border_right: VariableCell<LengthPercentage>,
    pub(crate) border_top: VariableCell<LengthPercentage>,
    pub(crate) border_bottom: VariableCell<LengthPercentage>,

    // Alignment properties
    /// How this node's children aligned in the cross/block axis?
    pub(crate) align_items: VariableCell<AlignItems>,
    /// How this node should be aligned in the cross/block axis
    /// Falls back to the parents [`AlignItems`] if not set
    pub(crate) align_self: VariableCell<Option<AlignSelf>>,
    /// How this node's children should be aligned in the inline axis
    pub(crate) justify_items: VariableCell<AlignItems>,
    /// How this node should be aligned in the inline axis
    /// Falls back to the parents [`JustifyItems`] if not set
    pub(crate) justify_self: VariableCell<Option<AlignSelf>>,
    /// How should content contained within this item be aligned in the cross/block axis
    pub(crate) align_content: VariableCell<AlignContent>,
    /// How should content contained within this item be aligned in the main/inline axis
    pub(crate) justify_content: VariableCell<JustifyContent>,
    /// How large should the gaps between items in a grid or flex container be?
    pub(crate) gap_width: VariableCell<LengthPercentage>,
    pub(crate) gap_height: VariableCell<LengthPercentage>,

    // Block container properties
    /// How items elements should aligned in the inline axis
    pub(crate) text_align: VariableCell<TextAlign>,

    // Flexbox container properties
    /// Which direction does the main axis flow in?
    pub(crate) flex_direction: VariableCell<FlexDirection>,
    /// Should elements wrap, or stay in a single line?
    pub(crate) flex_wrap: VariableCell<FlexWrap>,

    // Flexbox item properties
    /// Sets the initial main axis size of the item
    pub(crate) flex_basis: VariableCell<Dimension>,
    /// The relative rate at which this item grows when it is expanding to fill space
    ///
    /// 0.0 is the default value, and this value must be positive.
    pub(crate) flex_grow: VariableCell<f32>,
    /// The relative rate at which this item shrinks when it is contracting to fit into space
    ///
    /// 1.0 is the default value, and this value must be positive.
    pub(crate) flex_shrink: VariableCell<f32>,
    pub(crate) flex_shrink_declared: bool,

    // Grid container properies
    /// Defines the track sizing functions (heights) of the grid rows
    pub(crate) grid_template_rows: Variable<Vec<GridTemplateComponent<String>>>,
    /// Defines the track sizing functions (widths) of the grid columns
    pub(crate) grid_template_columns: Variable<Vec<GridTemplateComponent<String>>>,
    /// Defines the size of implicitly created rows
    pub(crate) grid_auto_rows: Variable<Vec<TrackSizingFunction>>,
    /// Defined the size of implicitly created columns
    pub(crate) grid_auto_columns: Variable<Vec<TrackSizingFunction>>,
    /// Controls how items get placed into the grid for auto-placed items
    pub(crate) grid_auto_flow: VariableCell<GridAutoFlow>,

    // Grid container named properties
    /// Defines the rectangular grid areas
    pub(crate) grid_template_areas: Variable<Option<GridTemplateAreas<String>>>,
    /// The named lines between the columns
    pub(crate) grid_template_column_names: Variable<Vec<Vec<String>>>,
    /// The named lines between the rows
    pub(crate) grid_template_row_names: Variable<Vec<Vec<String>>>,

    // Grid child properties
    /// Defines which row in the grid the item should start and end at
    pub(crate) grid_row: Variable<Line<GridPlacement<String>>>,
    /// Defines which column in the grid the item should start and end at
    pub(crate) grid_column: Variable<Line<GridPlacement<String>>>,

    pub(crate) visible: VariableCell<bool>,
    pub(crate) parent_visible: Rc<Cell<bool>>,
}

impl Style {
    pub(crate) fn preferred_width(&self) -> Dimension {
        if !self.width_explicit
            && let Some(default) = &self.default_width
        {
            return default.get();
        }
        self.width.get()
    }

    pub(crate) fn explicit_layout(&self) -> ExplicitLayout {
        use crate::motion::Property;
        let [left, right] = self.horizontal_margins_explicit;
        ExplicitLayout {
            width: self.width_explicit || self.motion_dimension(Property::Width).is_some(),
            horizontal_margins: [
                left || self.motion_number(Property::MarginLeft).is_some(),
                right || self.motion_number(Property::MarginRight).is_some(),
            ],
        }
    }

    /// Update inherited scene visibility without changing this node's Taffy display state.
    ///
    /// Manually positioned composite visuals use this after their owner has measured layout.
    /// Their geometry is not resolved by another Taffy pass, so marking `display` dirty would only
    /// create a redundant frame retry.
    pub(crate) fn set_inherited_visibility(&mut self, visible: bool) {
        self.parent_visible.set(visible);
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.visible.get() && self.parent_visible.get()
    }
}

impl Default for Style {
    fn default() -> Self {
        let taffy_style = taffy::Style::<String>::default();
        Self {
            motion: None,
            display: taffy_style.display.into(),
            layout_order: 0.into(),
            layout_slot: LayoutSlot::Content.into(),
            item_is_table: taffy_style.item_is_table.into(),
            item_is_replaced: taffy_style.item_is_replaced.into(),
            box_sizing: taffy_style.box_sizing.into(),
            direction: taffy_style.direction.into(),
            contain_inline_size: false.into(),
            overflow_x: taffy_style.overflow.x.into(),
            overflow_y: taffy_style.overflow.y.into(),
            scrollbar_width: taffy_style.scrollbar_width.into(),
            float: taffy_style.float.into(),
            clear: taffy_style.clear.into(),
            // Each widget establishes a local containing block. Taffy 0.15 defaults to Static,
            // which would ignore authored insets and hoist absolute children past their owner.
            position: Position::Relative.into(),
            inset_left: taffy_style.inset.left.into(),
            inset_right: taffy_style.inset.right.into(),
            inset_top: taffy_style.inset.top.into(),
            inset_bottom: taffy_style.inset.bottom.into(),
            width: taffy_style.size.width.into(),
            width_explicit: false,
            default_width: None,
            height: taffy_style.size.height.into(),
            min_width: taffy_style.min_size.width.into(),
            min_height: taffy_style.min_size.height.into(),
            max_width: taffy_style.max_size.width.into(),
            max_height: taffy_style.max_size.height.into(),
            aspect_ratio: taffy_style.aspect_ratio.into(),
            margin_left: taffy_style.margin.left.into(),
            margin_right: taffy_style.margin.right.into(),
            horizontal_margins_explicit: [false; 2],
            margin_top: taffy_style.margin.top.into(),
            margin_bottom: taffy_style.margin.bottom.into(),
            padding_left: taffy_style.padding.left.into(),
            padding_right: taffy_style.padding.right.into(),
            padding_top: taffy_style.padding.top.into(),
            padding_bottom: taffy_style.padding.bottom.into(),
            border_left: taffy_style.border.left.into(),
            border_right: taffy_style.border.right.into(),
            border_top: taffy_style.border.top.into(),
            border_bottom: taffy_style.border.bottom.into(),
            align_items: taffy_style.align_items.into(),
            align_self: taffy_style.align_self.into(),
            justify_items: taffy_style.justify_items.into(),
            justify_self: taffy_style.justify_self.into(),
            align_content: taffy_style.align_content.into(),
            justify_content: taffy_style.justify_content.into(),
            gap_width: taffy_style.gap.width.into(),
            gap_height: taffy_style.gap.height.into(),
            text_align: taffy_style.text_align.into(),
            flex_direction: taffy_style.flex_direction.into(),
            flex_wrap: taffy_style.flex_wrap.into(),
            flex_basis: taffy_style.flex_basis.into(),
            flex_grow: taffy_style.flex_grow.into(),
            flex_shrink: taffy_style.flex_shrink.into(),
            flex_shrink_declared: false,
            grid_template_rows: taffy_style.grid_template_rows.into(),
            grid_template_columns: taffy_style.grid_template_columns.into(),
            grid_auto_rows: taffy_style.grid_auto_rows.into(),
            grid_auto_columns: taffy_style.grid_auto_columns.into(),
            grid_auto_flow: taffy_style.grid_auto_flow.into(),
            grid_template_areas: taffy_style.grid_template_areas.into(),
            grid_template_column_names: taffy_style.grid_template_column_names.into(),
            grid_template_row_names: taffy_style.grid_template_row_names.into(),
            grid_row: taffy_style.grid_row.into(),
            grid_column: taffy_style.grid_column.into(),
            visible: true.into(),
            parent_visible: Rc::new(Cell::new(true)),
        }
    }
}

impl From<Style> for taffy::Style<String> {
    fn from(val: Style) -> Self {
        let mut style = taffy::Style {
            display: val.display.get(),
            item_is_table: val.item_is_table.get(),
            item_is_replaced: val.item_is_replaced.get(),
            box_sizing: val.box_sizing.get(),
            direction: val.direction.get(),
            overflow: taffy::Point {
                x: val.overflow_x.get(),
                y: val.overflow_y.get(),
            },
            scrollbar_width: val.scrollbar_width.get(),
            float: val.float.get(),
            clear: val.clear.get(),
            position: val.position.get(),
            inset: taffy::Rect {
                left: val.inset_left.get(),
                right: val.inset_right.get(),
                top: val.inset_top.get(),
                bottom: val.inset_bottom.get(),
            },
            size: taffy::Size {
                width: val.preferred_width(),
                height: val.height.get(),
            },
            min_size: taffy::Size {
                width: val.min_width.get(),
                height: val.min_height.get(),
            },
            max_size: taffy::Size {
                width: val.max_width.get(),
                height: val.max_height.get(),
            },
            aspect_ratio: val.aspect_ratio.get(),
            margin: taffy::Rect {
                left: val.margin_left.get(),
                right: val.margin_right.get(),
                top: val.margin_top.get(),
                bottom: val.margin_bottom.get(),
            },
            padding: taffy::Rect {
                left: val.padding_left.get(),
                right: val.padding_right.get(),
                top: val.padding_top.get(),
                bottom: val.padding_bottom.get(),
            },
            border: taffy::Rect {
                left: val.border_left.get(),
                right: val.border_right.get(),
                top: val.border_top.get(),
                bottom: val.border_bottom.get(),
            },
            align_items: val.align_items.get(),
            align_self: val.align_self.get(),
            justify_items: val.justify_items.get(),
            justify_self: val.justify_self.get(),
            align_content: val.align_content.get(),
            justify_content: val.justify_content.get(),
            gap: taffy::Size {
                width: val.gap_width.get(),
                height: val.gap_height.get(),
            },
            text_align: val.text_align.get(),
            flex_direction: val.flex_direction.get(),
            flex_wrap: val.flex_wrap.get(),
            flex_basis: val.flex_basis.get(),
            flex_grow: val.flex_grow.get(),
            flex_shrink: val.flex_shrink.get(),
            grid_template_rows: val.grid_template_rows.get().clone(),
            grid_template_columns: val.grid_template_columns.get().clone(),
            grid_auto_rows: val.grid_auto_rows.get().clone(),
            grid_auto_columns: val.grid_auto_columns.get().clone(),
            grid_auto_flow: val.grid_auto_flow.get(),
            grid_template_areas: val.grid_template_areas.get().clone(),
            grid_template_column_names: val.grid_template_column_names.get().clone(),
            grid_template_row_names: val.grid_template_row_names.get().clone(),
            grid_row: val.grid_row.get().clone(),
            grid_column: val.grid_column.get().clone(),
            ..Default::default()
        };
        use crate::motion::Property;
        if let Some(value) = val.motion_dimension(Property::Width) {
            style.size.width = value;
        }
        if let Some(value) = val.motion_dimension(Property::Height) {
            style.size.height = value;
        }
        if let Some(value) = val.motion_number(Property::PaddingLeft) {
            style.padding.left = LengthPercentage::length(value.max(0.0));
        }
        if let Some(value) = val.motion_number(Property::PaddingRight) {
            style.padding.right = LengthPercentage::length(value.max(0.0));
        }
        if let Some(value) = val.motion_number(Property::PaddingTop) {
            style.padding.top = LengthPercentage::length(value.max(0.0));
        }
        if let Some(value) = val.motion_number(Property::PaddingBottom) {
            style.padding.bottom = LengthPercentage::length(value.max(0.0));
        }
        if let Some(value) = val.motion_number(Property::MarginLeft) {
            style.margin.left = LengthPercentageAuto::length(value);
        }
        if let Some(value) = val.motion_number(Property::MarginRight) {
            style.margin.right = LengthPercentageAuto::length(value);
        }
        if let Some(value) = val.motion_number(Property::MarginTop) {
            style.margin.top = LengthPercentageAuto::length(value);
        }
        if let Some(value) = val.motion_number(Property::MarginBottom) {
            style.margin.bottom = LengthPercentageAuto::length(value);
        }
        if let Some(value) = val.motion_number(Property::GapX) {
            style.gap.width = LengthPercentage::length(value.max(0.0));
        }
        if let Some(value) = val.motion_number(Property::GapY) {
            style.gap.height = LengthPercentage::length(value.max(0.0));
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::Style;

    #[test]
    fn individual_alignment_follows_its_source_and_retires_replaced_bindings() {
        use crate::{build::Widget, elements::Rect, layout::StyleExt, var::StateCell};
        crate::testing::with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            let alignment = StateCell::new(Some(taffy::AlignSelf::STRETCH));
            rect.align_self(&alignment);
            assert_eq!(
                rect.style().align_self.get(),
                Some(taffy::AlignSelf::STRETCH)
            );
            alignment.set(Some(taffy::AlignSelf::CENTER));
            assert_eq!(
                rect.style().align_self.get(),
                Some(taffy::AlignSelf::CENTER)
            );
            rect.align_self(None);
            alignment.set(Some(taffy::AlignSelf::STRETCH));
            assert_eq!(rect.style().align_self.get(), None);
        });
    }

    #[test]
    fn conversion_preserves_unexposed_taffy_defaults() {
        // Taffy 0.14 added containment/flex balancing and made grid areas optional. Keeping the
        // untouched values at Taffy's defaults prevents dependency upgrades from changing layout.
        let style: taffy::Style<String> = Style::default().into();

        assert_eq!(style.contain, taffy::Contain::NONE);
        assert_eq!(style.flex_line_count, 1);
        assert!(style.min_size.width.is_auto());
        assert!(style.max_size.width.is_auto());
        assert!(style.grid_template_areas.is_none());
    }

    #[test]
    fn inherited_visibility_changes_scene_state_without_changing_authored_display() {
        let mut style = Style::default();
        let authored_display = style.display.get();

        style.set_inherited_visibility(false);
        assert!(!style.is_visible());
        assert_eq!(style.display.get(), authored_display);

        style.set_inherited_visibility(true);
        assert!(style.is_visible());
        assert_eq!(style.display.get(), authored_display);
    }

    #[test]
    fn inherited_visibility_cannot_reveal_a_self_hidden_node() {
        let mut style = Style::default();
        style.visible.set_value(false);

        style.set_inherited_visibility(true);

        assert!(!style.is_visible());
    }
}
