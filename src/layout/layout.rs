use taffy::{AlignContent, AlignItems};

use crate::{
    build::Widget,
    layout::{
        layout_style::{LayoutSlot, Style},
        visibility::Visibility,
    },
    utils::{
        flags::common::CommonFlag,
        state::{handle_arg, handle_cell_arg, handle_cell_arg_if_changed},
    },
    var::{VarArg, VarCellArg},
};

impl Style {
    pub(crate) fn to_taffy_style(&self) -> taffy::Style<String> {
        let mut style: taffy::Style<String> = self.clone().into();
        if !self.is_visible() {
            style.display = taffy::Display::None;
        }
        style
    }
}

macro_rules! handle_layout_cell_arg {
    ($self:ident, $arg:expr, $($field:ident).+) => {{
        let id = $self.id();
        let flag = $self.get_base().get_common_dirty();
        let redraw_signal = $self.get_base().get_redraw_signal();
        handle_cell_arg(
            id,
            &mut $self.style_mut().$($field).+,
            flag,
            redraw_signal,
            Self::LAYOUT_DIRTY,
            $arg,
        );
        $self
    }};
}

macro_rules! handle_layout_cell_arg_if_changed {
    ($self:ident, $arg:expr, $($field:ident).+) => {{
        let id = $self.id();
        let flag = $self.get_base().get_common_dirty();
        let redraw_signal = $self.get_base().get_redraw_signal();
        handle_cell_arg_if_changed(
            id,
            &mut $self.style_mut().$($field).+,
            flag,
            redraw_signal,
            Self::LAYOUT_DIRTY,
            $arg,
        );
        $self
    }};
}

macro_rules! handle_layout_arg {
    ($self:ident, $arg:expr, $($field:ident).+) => {{
        let id = $self.id();
        let flag = $self.get_base().get_common_dirty();
        let redraw_signal = $self.get_base().get_redraw_signal();
        handle_arg(
            id,
            &mut $self.style_mut().$($field).+,
            flag,
            redraw_signal,
            Self::LAYOUT_DIRTY,
            $arg,
        );
        $self
    }};
}

pub trait StyleExt: Widget {
    /// Stable ascending flex/grid placement order; equal ranks keep authored order.
    /// This changes placement only, preserving semantics, Tab order and paint/hit traversal.
    fn layout_order<'a>(&mut self, order: impl Into<VarCellArg<'a, i32>>) -> &mut Self {
        handle_layout_cell_arg!(self, order, layout_order)
    }

    /// Place a generated visual before/after ordinary content at equal numeric layout order.
    /// This changes placement only; ownership, semantics, Tab and paint traversal stay authored.
    fn layout_slot<'a>(&mut self, slot: impl Into<VarCellArg<'a, LayoutSlot>>) -> &mut Self {
        handle_layout_cell_arg!(self, slot, layout_slot)
    }

    fn style_mut(&mut self) -> &mut Style;
    fn style(&self) -> &Style;
    fn is_visible(&self) -> bool {
        self.style().is_visible()
    }

    fn display<'a>(&mut self, display: impl Into<VarCellArg<'a, taffy::Display>>) -> &mut Self {
        handle_layout_cell_arg!(self, display, display)
    }
    /// Set this layout node's inline direction, including the side of its vertical gutter.
    /// Native text bidi direction and the styles of descendant nodes are independent.
    fn layout_direction<'a>(
        &mut self,
        direction: impl Into<VarCellArg<'a, taffy::Direction>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, direction, direction)
    }
    /// Exclude descendants from this node's intrinsic inline size, preserving authored
    /// tracks, padding, and constraints. The real layout still measures block size and children.
    fn contain_inline_size<'a>(&mut self, enabled: impl Into<VarCellArg<'a, bool>>) -> &mut Self {
        handle_layout_cell_arg_if_changed!(self, enabled, contain_inline_size)
    }
    /// Choose which box receives authored sizes, constraints, and flex basis.
    fn box_sizing<'a>(&mut self, sizing: impl Into<VarCellArg<'a, taffy::BoxSizing>>) -> &mut Self {
        handle_layout_cell_arg_if_changed!(self, sizing, box_sizing)
    }
    /// Set an explicit width that takes precedence over normal child width rules.
    fn width<'a>(&mut self, width: impl Into<VarCellArg<'a, taffy::Dimension>>) -> &mut Self {
        self.style_mut().width_explicit = true;
        handle_layout_cell_arg!(self, width, width)
    }

    /// Set a component's default width underneath normal parent rules and explicit widths.
    fn default_width<'a>(
        &mut self,
        width: impl Into<VarCellArg<'a, taffy::Dimension>>,
    ) -> &mut Self {
        let id = self.id();
        let flag = self.get_base().get_common_dirty();
        let redraw = self.get_base().get_redraw_signal();
        let target = self
            .style_mut()
            .default_width
            .get_or_insert_with(|| Box::new(taffy::Dimension::auto().into()));
        handle_cell_arg(id, target, flag, redraw, Self::LAYOUT_DIRTY, width);
        self
    }

    /// Retire the explicit width binding and reveal the live default or parent rule.
    fn clear_width(&mut self) -> &mut Self {
        if self.style().width_explicit {
            self.width(taffy::Dimension::auto());
            self.style_mut().width_explicit = false;
        }
        self
    }
    fn height<'a>(&mut self, height: impl Into<VarCellArg<'a, taffy::Dimension>>) -> &mut Self {
        handle_layout_cell_arg!(self, height, height)
    }
    fn min_width<'a>(
        &mut self,
        width: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, width, min_width)
    }
    fn max_width<'a>(
        &mut self,
        width: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, width, max_width)
    }
    fn min_height<'a>(
        &mut self,
        height: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, height, min_height)
    }
    fn max_height<'a>(
        &mut self,
        height: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, height, max_height)
    }
    fn aspect_ratio<'a>(&mut self, ratio: impl Into<VarCellArg<'a, Option<f32>>>) -> &mut Self {
        handle_layout_cell_arg!(self, ratio, aspect_ratio)
    }
    fn pad_left<'a>(
        &mut self,
        padding: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, padding, padding_left)
    }
    fn pad_right<'a>(
        &mut self,
        padding: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, padding, padding_right)
    }
    fn pad_top<'a>(
        &mut self,
        padding: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, padding, padding_top)
    }
    fn pad_bottom<'a>(
        &mut self,
        padding: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, padding, padding_bottom)
    }
    fn pad<'a>(
        &mut self,
        padding: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        let padding: VarCellArg<'a, taffy::LengthPercentage> = padding.into();
        match padding {
            VarCellArg::Value(value) => self
                .pad_left(value)
                .pad_right(value)
                .pad_top(value)
                .pad_bottom(value),
            VarCellArg::State(state_cell) => self
                .pad_left(state_cell)
                .pad_right(state_cell)
                .pad_top(state_cell)
                .pad_bottom(state_cell),
        }
    }

    fn pad_2sides<'a>(
        &mut self,
        top_bottom: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
        left_right: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        let top_bottom: VarCellArg<'a, taffy::LengthPercentage> = top_bottom.into();
        let left_right: VarCellArg<'a, taffy::LengthPercentage> = left_right.into();
        match (top_bottom, left_right) {
            (VarCellArg::Value(top_bottom), VarCellArg::Value(left_right)) => self
                .pad_left(left_right)
                .pad_right(left_right)
                .pad_top(top_bottom)
                .pad_bottom(top_bottom),
            (VarCellArg::Value(top_bottom), VarCellArg::State(left_right)) => self
                .pad_left(left_right)
                .pad_right(left_right)
                .pad_top(top_bottom)
                .pad_bottom(top_bottom),
            (VarCellArg::State(top_bottom), VarCellArg::Value(left_right)) => self
                .pad_left(left_right)
                .pad_right(left_right)
                .pad_top(top_bottom)
                .pad_bottom(top_bottom),
            (VarCellArg::State(top_bottom), VarCellArg::State(left_right)) => self
                .pad_left(left_right)
                .pad_right(left_right)
                .pad_top(top_bottom)
                .pad_bottom(top_bottom),
        }
    }

    fn border_left<'a>(
        &mut self,
        left: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, left, border_left)
    }
    fn border_right<'a>(
        &mut self,
        right: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, right, border_right)
    }
    fn border_top<'a>(
        &mut self,
        top: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, top, border_top)
    }
    fn border_bottom<'a>(
        &mut self,
        bottom: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, bottom, border_bottom)
    }
    fn border<'a>(
        &mut self,
        border: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        let border: VarCellArg<'a, taffy::LengthPercentage> = border.into();
        match border {
            VarCellArg::Value(value) => self
                .border_left(value)
                .border_right(value)
                .border_top(value)
                .border_bottom(value),
            VarCellArg::State(state_cell) => self
                .border_left(state_cell)
                .border_right(state_cell)
                .border_top(state_cell)
                .border_bottom(state_cell),
        }
    }

    fn margin_left<'a>(
        &mut self,
        left: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        self.style_mut().horizontal_margins_explicit[0] = true;
        handle_layout_cell_arg!(self, left, margin_left)
    }
    fn margin_right<'a>(
        &mut self,
        right: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        self.style_mut().horizontal_margins_explicit[1] = true;
        handle_layout_cell_arg!(self, right, margin_right)
    }
    /// Release the explicit left margin so a normal parent rule can apply.
    fn clear_margin_left(&mut self) -> &mut Self {
        self.margin_left(taffy::LengthPercentageAuto::length(0.));
        self.style_mut().horizontal_margins_explicit[0] = false;
        self
    }
    /// Release the explicit right margin so a normal parent rule can apply.
    fn clear_margin_right(&mut self) -> &mut Self {
        self.margin_right(taffy::LengthPercentageAuto::length(0.));
        self.style_mut().horizontal_margins_explicit[1] = false;
        self
    }
    fn margin_top<'a>(
        &mut self,
        top: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, top, margin_top)
    }
    fn margin_bottom<'a>(
        &mut self,
        bottom: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, bottom, margin_bottom)
    }

    fn margin<'a>(
        &mut self,
        margin: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        let margin: VarCellArg<'a, taffy::LengthPercentageAuto> = margin.into();
        match margin {
            VarCellArg::Value(value) => self
                .margin_left(value)
                .margin_right(value)
                .margin_top(value)
                .margin_bottom(value),
            VarCellArg::State(state_cell) => self
                .margin_left(state_cell)
                .margin_right(state_cell)
                .margin_top(state_cell)
                .margin_bottom(state_cell),
        }
    }

    fn justify_content<'a>(
        &mut self,
        justify: impl Into<VarCellArg<'a, AlignContent>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, justify, justify_content)
    }
    /// Align the content group within the available block space of a block or grid
    /// container, or within the cross axis of a wrapping flex container.
    fn align_content<'a>(&mut self, align: impl Into<VarCellArg<'a, AlignContent>>) -> &mut Self {
        handle_layout_cell_arg!(self, align, align_content)
    }
    /// Override this item's cross-axis alignment without changing its siblings.
    fn align_self<'a>(
        &mut self,
        align: impl Into<VarCellArg<'a, Option<taffy::AlignSelf>>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, align, align_self)
    }
    /// Override this grid item's inline-axis alignment without changing its track or siblings.
    fn justify_self<'a>(
        &mut self,
        align: impl Into<VarCellArg<'a, Option<taffy::AlignSelf>>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, align, justify_self)
    }
    /// Set the default inline-axis alignment of this grid's items.
    fn justify_items<'a>(&mut self, align: impl Into<VarCellArg<'a, AlignItems>>) -> &mut Self {
        handle_layout_cell_arg!(self, align, justify_items)
    }
    fn align_items<'a>(&mut self, align: impl Into<VarCellArg<'a, AlignItems>>) -> &mut Self {
        handle_layout_cell_arg!(self, align, align_items)
    }
    fn gap_width<'a>(
        &mut self,
        gap: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, gap, gap_width)
    }
    fn gap_height<'a>(
        &mut self,
        gap: impl Into<VarCellArg<'a, taffy::LengthPercentage>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, gap, gap_height)
    }
    fn gap<'a>(&mut self, gap: impl Into<VarCellArg<'a, taffy::LengthPercentage>>) -> &mut Self {
        let gap: VarCellArg<'a, taffy::LengthPercentage> = gap.into();
        match gap {
            VarCellArg::Value(value) => self.gap_width(value).gap_height(value),
            VarCellArg::State(state_cell) => self.gap_width(state_cell).gap_height(state_cell),
        }
    }

    fn position<'a>(&mut self, position: impl Into<VarCellArg<'a, taffy::Position>>) -> &mut Self {
        handle_layout_cell_arg!(self, position, position)
    }

    fn overflow_x<'a>(
        &mut self,
        overflow: impl Into<VarCellArg<'a, taffy::Overflow>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, overflow, overflow_x)
    }
    fn overflow_y<'a>(
        &mut self,
        overflow: impl Into<VarCellArg<'a, taffy::Overflow>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, overflow, overflow_y)
    }
    fn inset_left<'a>(
        &mut self,
        left: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, left, inset_left)
    }

    fn inset_right<'a>(
        &mut self,
        right: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, right, inset_right)
    }

    fn inset_top<'a>(
        &mut self,
        top: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, top, inset_top)
    }

    fn inset_bottom<'a>(
        &mut self,
        bottom: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, bottom, inset_bottom)
    }

    fn inset<'a>(
        &mut self,
        inset: impl Into<VarCellArg<'a, taffy::LengthPercentageAuto>>,
    ) -> &mut Self {
        let inset: VarCellArg<'a, taffy::LengthPercentageAuto> = inset.into();
        match inset {
            VarCellArg::Value(value) => self
                .inset_left(value)
                .inset_right(value)
                .inset_top(value)
                .inset_bottom(value),
            VarCellArg::State(state_cell) => self
                .inset_left(state_cell)
                .inset_right(state_cell)
                .inset_top(state_cell)
                .inset_bottom(state_cell),
        }
    }

    /// Places this item on grid row lines, including named, negative and spanning placements.
    fn grid_row<'a>(
        &mut self,
        row: impl Into<VarArg<'a, taffy::Line<taffy::GridPlacement<String>>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, row, grid_row)
    }

    /// Places this item on grid column lines without changing its parent or sibling order.
    fn grid_column<'a>(
        &mut self,
        column: impl Into<VarArg<'a, taffy::Line<taffy::GridPlacement<String>>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, column, grid_column)
    }

    fn grid_template_columns<'a>(
        &mut self,
        template_columns: impl Into<VarArg<'a, Vec<taffy::GridTemplateComponent<String>>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, template_columns, grid_template_columns)
    }

    fn grid_auto_columns<'a>(
        &mut self,
        template_columns: impl Into<VarArg<'a, Vec<taffy::TrackSizingFunction>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, template_columns, grid_auto_columns)
    }

    fn grid_template_rows<'a>(
        &mut self,
        template_rows: impl Into<VarArg<'a, Vec<taffy::GridTemplateComponent<String>>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, template_rows, grid_template_rows)
    }

    fn grid_auto_rows<'a>(
        &mut self,
        template_rows: impl Into<VarArg<'a, Vec<taffy::TrackSizingFunction>>>,
    ) -> &mut Self {
        handle_layout_arg!(self, template_rows, grid_auto_rows)
    }

    fn flex_direction<'a>(
        &mut self,
        direction: impl Into<VarCellArg<'a, taffy::FlexDirection>>,
    ) -> &mut Self {
        handle_layout_cell_arg!(self, direction, flex_direction)
    }
    /// Controls whether flex children form additional lines when their row or column is full.
    fn flex_wrap<'a>(&mut self, wrap: impl Into<VarCellArg<'a, taffy::FlexWrap>>) -> &mut Self {
        handle_layout_cell_arg!(self, wrap, flex_wrap)
    }
    fn flex_shrink<'a>(&mut self, shrink: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        // Track the declaration on the shared native style so component-root aliases preserve
        // an explicit 1.0 when a containing SVG scope supplies shrink-0.
        self.style_mut().flex_shrink_declared = true;
        handle_layout_cell_arg!(self, shrink, flex_shrink)
    }
    fn flex_grow<'a>(&mut self, grow: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_layout_cell_arg!(self, grow, flex_grow)
    }
    fn flex_basis<'a>(&mut self, basis: impl Into<VarCellArg<'a, taffy::Dimension>>) -> &mut Self {
        handle_layout_cell_arg!(self, basis, flex_basis)
    }
    /// Browser `flex: <grow>` — sets flex-grow to `grow`, flex-shrink=1, flex-basis=0%.
    fn flex<'a>(&mut self, grow: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        // Match browser shorthand expansion. Unlike 0px, 0% falls back to content when the
        // containing main size is indefinite; collapsing it changes auto-sized flex controls.
        self.flex_grow(grow)
            .flex_shrink(1.0)
            .flex_basis(taffy::Dimension::percent(0.0))
    }

    fn scrollbar_width<'a>(&mut self, width: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_layout_cell_arg!(self, width, scrollbar_width)
    }
    /// the caller must call redraw if after the layout is computed. If it is before the layout is computed, no need to call redraw.
    fn visible<'a>(&mut self, visible: impl Into<VarCellArg<'a, bool>>) -> &mut Self {
        handle_layout_cell_arg_if_changed!(self, visible, visible)
    }
    fn parent_visible(&mut self, visible: bool) -> &mut Self {
        // Most traversals inherit the same visibility. Avoid reading own visibility twice
        // and rewriting the shared parent cell; pending local invalidations remain intact.
        if self.style().parent_visible.get() == visible {
            return self;
        }
        let old = self.is_visible();
        self.style_mut().parent_visible.set(visible);
        let new = self.is_visible();
        if old != new {
            self.get_base_mut().request_redraw();
            self.get_base_mut()
                .add_common_dirty(CommonFlag::LAYOUT_DIRTY);
        }
        self
    }
    fn get_visible(&self) -> Visibility {
        let style = self.style();
        Visibility {
            self_visible: style.visible.get_live_cell(),
            parent_visible: style.parent_visible.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Widget, elements::Rect, var::StateCell};

    #[test]
    fn block_content_alignment_uses_live_safe_center_and_preserves_overflow() {
        crate::testing::with_build_context(|ctx| {
            let mut container = Rect::build(ctx).unwrap();
            container
                .display(taffy::Display::FlowRoot)
                .width(taffy::Dimension::length(120.0))
                .height(taffy::Dimension::length(80.0));
            let align = StateCell::new(AlignContent::NORMAL);
            container.align_content(&align);
            let mut child = Rect::build(ctx).unwrap();
            ctx.tree
                .set_children(container.id(), &[child.id()])
                .unwrap();
            for (alignment, height, top) in [
                (AlignContent::NORMAL, 20.0, 0.0),
                (AlignContent::SAFE_CENTER, 20.0, 30.0),
                (AlignContent::SAFE_CENTER, 100.0, 0.0),
                (AlignContent::SAFE_CENTER, 40.0, 20.0),
            ] {
                align.set(alignment);
                child.height(taffy::Dimension::length(height));
                container.before_compute_layout(ctx, true).unwrap();
                child.before_compute_layout(ctx, true).unwrap();
                ctx.tree
                    .compute_layout(
                        container.id(),
                        taffy::Size {
                            width: taffy::AvailableSpace::Definite(120.0),
                            height: taffy::AvailableSpace::Definite(80.0),
                        },
                    )
                    .unwrap();
                let actual = ctx.tree.layout(child.id()).unwrap();
                assert_eq!((actual.location.y, actual.size.height), (top, height));
            }
        });
    }

    #[test]
    fn browser_flex_shorthand_keeps_percentage_basis_and_retires_previous_sources() {
        crate::testing::with_build_context(|ctx| {
            let mut item = Rect::build(ctx).unwrap();
            let old_basis = StateCell::new(taffy::Dimension::length(50.0));
            let old_shrink = StateCell::new(0.25_f32);
            let grow = StateCell::new(2.0_f32);
            item.flex_basis(&old_basis)
                .flex_shrink(&old_shrink)
                .flex(&grow);
            old_basis.set(taffy::Dimension::length(100.0));
            old_shrink.set(0.0);
            for factor in [0.0, 1.0, 2.5] {
                grow.set(factor);
                let style = item.style().to_taffy_style();
                assert_eq!(style.flex_grow, factor);
                assert_eq!(style.flex_shrink, 1.0);
                // Actual browser flex:<number> expands to 0%, which resolves to content in
                // an indefinite main axis. A zero length is a different sizing contract.
                assert_eq!(style.flex_basis, taffy::Dimension::percent(0.0));
            }
        });
    }

    #[test]
    fn browser_flex_shorthand_keeps_live_proportions_in_definite_rows_and_columns() {
        crate::testing::with_build_context(|ctx| {
            let mut root = Rect::build(ctx).unwrap();
            let mut a = Rect::build(ctx).unwrap();
            let mut b = Rect::build(ctx).unwrap();
            let grow = StateCell::new(2.0_f32);
            a.flex(1.0);
            b.flex(&grow);
            ctx.tree.set_children(root.id(), &[a.id(), b.id()]).unwrap();
            for column in [false, true] {
                root.width(taffy::Dimension::length(if column { 20.0 } else { 300.0 }))
                    .height(taffy::Dimension::length(if column { 300.0 } else { 20.0 }))
                    .flex_direction(if column {
                        taffy::FlexDirection::Column
                    } else {
                        taffy::FlexDirection::Row
                    });
                for (factor, expected) in [
                    (2.0, (100.0, 200.0)),
                    (3.0, (75.0, 225.0)),
                    (0.0, (300.0, 0.0)),
                ] {
                    grow.set(factor);
                    for widget in [&mut root, &mut a, &mut b] {
                        widget.before_compute_layout(ctx, true).unwrap();
                    }
                    ctx.tree
                        .compute_layout(
                            root.id(),
                            taffy::Size {
                                width: taffy::AvailableSpace::Definite(300.0),
                                height: taffy::AvailableSpace::Definite(300.0),
                            },
                        )
                        .unwrap();
                    let main = |id| {
                        let size = ctx.tree.size(id).unwrap();
                        if column { size.1 } else { size.0 }
                    };
                    assert_eq!((main(a.id()), main(b.id())), expected);
                }
            }
        });
    }

    #[test]
    fn live_layout_direction_moves_the_gutter_and_child_on_the_official_layout() {
        crate::testing::with_build_context(|ctx| {
            let direction = StateCell::new(taffy::Direction::Ltr);
            let mut viewport = Rect::build(ctx).unwrap();
            let mut child = Rect::build(ctx).unwrap();
            ctx.tree.set_children(viewport.id(), &[child.id()]).unwrap();
            viewport
                .display(taffy::Display::Block)
                .width(taffy::Dimension::length(100.0))
                .height(taffy::Dimension::length(60.0))
                .overflow_y(taffy::Overflow::Scroll)
                .scrollbar_width(10.0)
                .layout_direction(&direction);
            child.width(taffy::Dimension::percent(1.0));
            for (value, expected_x) in [
                (taffy::Direction::Ltr, 0.0),
                (taffy::Direction::Rtl, 10.0),
                (taffy::Direction::Ltr, 0.0),
            ] {
                direction.set(value);
                viewport.before_compute_layout(ctx, true).unwrap();
                child.before_compute_layout(ctx, true).unwrap();
                ctx.tree
                    .compute_layout(
                        viewport.id(),
                        taffy::Size {
                            width: taffy::AvailableSpace::Definite(100.0),
                            height: taffy::AvailableSpace::Definite(60.0),
                        },
                    )
                    .unwrap();
                let child_layout = ctx.tree.layout(child.id()).unwrap();
                assert_eq!(
                    (child_layout.location.x, child_layout.size.width),
                    (expected_x, 90.0)
                );
            }
        });
    }

    #[test]
    fn flex_wrap_accepts_values_and_tracks_reactive_changes() {
        crate::testing::with_build_context(|ctx| {
            let mut row = Rect::build(ctx).unwrap();
            assert_eq!(
                row.style().to_taffy_style().flex_wrap,
                taffy::FlexWrap::NoWrap
            );
            row.flex_wrap(taffy::FlexWrap::WrapReverse);
            assert_eq!(
                row.style().to_taffy_style().flex_wrap,
                taffy::FlexWrap::WrapReverse
            );
            let wrap = StateCell::new(taffy::FlexWrap::NoWrap);
            row.flex_wrap(&wrap);
            for value in [
                taffy::FlexWrap::NoWrap,
                taffy::FlexWrap::Wrap,
                taffy::FlexWrap::WrapReverse,
            ] {
                wrap.set(value);
                assert_eq!(row.style().to_taffy_style().flex_wrap, value);
            }
            row.flex_wrap(taffy::FlexWrap::NoWrap);
            wrap.set(taffy::FlexWrap::Wrap);
            assert_eq!(
                row.style().to_taffy_style().flex_wrap,
                taffy::FlexWrap::NoWrap
            );
        });
    }
    #[test]
    fn inherited_visibility_only_invalidates_when_effective_visibility_changes() {
        crate::testing::with_build_context(|ctx| {
            let mut row = Rect::build(ctx).unwrap();
            for own_visible in [true, false] {
                row.visible(own_visible);
                for parent in [true, true, false, false, true] {
                    let was_visible = row.is_visible();
                    row.get_base_mut()
                        .remove_common_dirty(CommonFlag::LAYOUT_DIRTY);
                    ctx.redraw_signal.set(false);
                    row.parent_visible(parent);
                    assert_eq!(row.is_visible(), own_visible && parent);
                    let changed = was_visible != row.is_visible();
                    assert_eq!(
                        row.get_base().is_common_dirty(CommonFlag::LAYOUT_DIRTY),
                        changed
                    );
                    assert_eq!(ctx.redraw_signal.get(), changed);
                    assert_eq!(row.style().parent_visible.get(), parent);
                }
            }
        });
    }

    #[test]
    fn unchanged_parent_preserves_pending_visibility_and_layout_updates() {
        crate::testing::with_build_context(|ctx| {
            let mut row = Rect::build(ctx).unwrap();
            let visible = StateCell::new(true);
            row.visible(&visible);
            for parent in [true, false] {
                row.parent_visible(parent);
                for own_visible in [false, true] {
                    row.get_base_mut()
                        .remove_common_dirty(CommonFlag::LAYOUT_DIRTY);
                    ctx.redraw_signal.set(false);
                    visible.set(own_visible);
                    assert!(row.get_base().is_common_dirty(CommonFlag::LAYOUT_DIRTY));
                    row.parent_visible(parent);
                    assert!(row.get_base().is_common_dirty(CommonFlag::LAYOUT_DIRTY));
                    assert!(ctx.redraw_signal.get());
                    assert_eq!(row.is_visible(), parent && own_visible);
                }
            }
            row.visible(true).parent_visible(false);
            row.get_base_mut()
                .remove_common_dirty(CommonFlag::LAYOUT_DIRTY);
            // A hidden child must remember a new parent value for its later own-visible change.
            row.visible(false).parent_visible(true);
            row.visible(true);
            assert!(row.is_visible());
        });
    }
}
