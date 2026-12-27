use std::{cell::Cell, rc::Rc};

use gfx_ui::{
    Color,
    build::{BuildContext, ElementSetup, RenderCtx, SceneInfo, Widget},
    elements::Rect,
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    prelude::{absolute, pct, px},
    scene::scene_ctx::SceneCtx,
    semantics::{SemanticCount, SemanticRole},
    var::StateCell,
};

use super::{DEFAULT_ITEM_HEIGHT, PoolSlot, RowExtents, VirtualList, bind_row_identity};

fn align_reusable_slots<T>(
    slots: &mut [T],
    active_count: usize,
    expected_at: impl Fn(usize, &T) -> bool,
) {
    for destination in 0..active_count {
        if expected_at(destination, &slots[destination]) {
            continue;
        }
        let source =
            (destination + 1..slots.len()).find(|&slot| expected_at(destination, &slots[slot]));
        if let Some(source) = source {
            slots.swap(destination, source);
        }
    }
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    fn viewport_range(
        &self,
        viewport: Option<crate::devtools::widgets::scroll_area::ScrollViewport>,
        offset: f32,
    ) -> (usize, usize) {
        let Some(viewport) =
            viewport.filter(|v| self.layout_visible && v.width > 0.0 && v.height > 0.0)
        else {
            return (0, 0);
        };
        // One row of overscan on each side keeps keyboard navigation smooth.
        self.extents.get().visible_range(1, offset, viewport.height)
    }
}

impl<Row: Widget + StyleExt> Widget for VirtualList<Row> {
    const HAS_PORTALS: bool = Row::HAS_PORTALS;

    fn root(&self) -> &impl Widget {
        self.bg.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.bg.as_mut()
    }

    fn build(ctx: &mut BuildContext) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut bg = Rect::build(ctx)?;
            let mut scroll_extent = Rect::build(ctx)?;
            scroll_extent
                .position(absolute())
                .color(Color::TRANSPARENT)
                .exclude_from_semantics();
            ctx.add_child(bg.id(), scroll_extent.id())?;
            let item_count = Rc::new(Cell::new(0));
            let binding = Rc::new(super::ListBinding::new());
            let owner = Rc::downgrade(&binding);
            ctx.on_unmount(bg.id(), move |_| {
                if let Some(owner) = owner.upgrade() {
                    owner.retire();
                }
                Ok(())
            })?;
            bg.semantic_role(SemanticRole::List)
                .semantic_item_count(SemanticCount::computed({
                    let item_count = Rc::clone(&item_count);
                    move || item_count.get()
                }));
            Ok(Box::new(Self {
                bg,
                scroll_extent,
                scroll: None,
                active_row_count: 0,
                layout_visible: false,
                prepared_range: (0, 0),
                prepared_width: None,
                item_count,
                items_dirty: Rc::new(Cell::new(true)),
                force_bind: Rc::new(Cell::new(true)),
                item_token: None,
                rows_dirty: Cell::new(true),
                item_height: DEFAULT_ITEM_HEIGHT,
                extents: Rc::new(Cell::new(RowExtents::empty())),
                binding,
                pending_scroll_offset: None,
                requested_scroll_offset: Rc::new(Cell::new(None)),
                slots: Vec::new(),
                reset_pool: false,
                interaction_transform: None,
                mount_row: None,
                bind_row: None,
                index_scroll_installed: false,
            }))
        })
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.interaction_transform = Some(transform.clone());
        self.bg.bind_interaction_transform(transform);
        self.scroll_extent.bind_interaction_transform(transform);
        for slot in &mut self.slots {
            slot.row.bind_interaction_transform(transform);
        }
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        let viewport = self.scroll_controller()?.viewport();
        let width = viewport.map(|viewport| viewport.width);
        self.reset_row_pool(ctx)?;
        let current_offset = self.scroll_controller()?.offset();
        let extents = RowExtents::new(self.item_count(), self.item_height)?;
        let previous = self.extents.replace(extents);
        // Explicit tree navigation wins over preserving the leading row on resize.
        if self.requested_scroll_offset.get().is_none() && previous.height != extents.height {
            self.pending_scroll_offset = extents.restore_offset(
                previous,
                self.pending_scroll_offset.unwrap_or(current_offset),
            );
        }
        let scroll_offset = self
            .requested_scroll_offset
            .get()
            .or(self.pending_scroll_offset)
            .unwrap_or(current_offset);
        if scroll_offset != current_offset {
            self.scroll_controller()?
                .request_layout_vertical_offset(scroll_offset)?;
        }
        let total_height = extents.total();
        self.bg.height(px(total_height));
        self.scroll_extent
            .inset_left(px(0.0))
            .inset_top(px(0.0))
            .width(width.map_or(
                gfx_ui::lib::taffy::Dimension::percent(1.0),
                gfx_ui::lib::taffy::Dimension::length,
            ))
            .height(px(total_height));
        let bg_visible = self.bg.before_compute_layout(ctx, parent_visible)?;
        self.layout_visible = bg_visible;
        self.scroll_extent.before_compute_layout(ctx, bg_visible)?;

        let (start, end) = self.viewport_range(viewport, scroll_offset);
        let active_count = end - start;
        self.ensure_row_pool(ctx, active_count)?;
        align_reusable_slots(&mut self.slots, active_count, |destination, slot| {
            slot.binding.index() == Some(start + destination)
        });

        // A binder can invalidate rows synchronously. Consume only the flags we started with.
        let items_changed = self.items_dirty.replace(false);
        let force_bind = self.force_bind.replace(false);
        let rows_dirty = self.rows_dirty.replace(false);
        let pass_result = (|| -> gfx_ui::errors::Result<()> {
            for slot in 0..active_count {
                let item_idx = start + slot;
                let PoolSlot {
                    row,
                    binding,
                    token,
                } = &mut self.slots[slot];
                let range_changed = binding.index() != Some(item_idx);
                if rows_dirty || range_changed {
                    row.position(absolute());
                    row.visible(true);
                    row.height(px(extents.height));
                    row.width(pct(100.0));
                    row.inset_top(px(item_idx as f32 * extents.height));
                    row.inset_left(px(0.0));
                }

                let current_token = self
                    .item_token
                    .as_ref()
                    .and_then(|resolve| resolve(item_idx));
                if range_changed
                    || force_bind
                    || (items_changed && (self.item_token.is_none() || current_token != *token))
                {
                    bind_row_identity(binding, item_idx, || -> gfx_ui::errors::Result<()> {
                        if let Some(bind_row) = &self.bind_row {
                            bind_row(ctx, item_idx, row)?;
                        }
                        Ok(())
                    })?;
                    *token = current_token;
                }
                row.before_compute_layout(ctx, bg_visible)?;
            }

            for slot in self.slots.iter_mut().skip(active_count) {
                if slot.binding.index().is_some() {
                    slot.binding.set_index(None);
                    slot.row.visible(false);
                    slot.row.before_compute_layout(ctx, false)?;
                }
            }
            Ok(())
        })();
        if let Err(error) = pass_result {
            // Failed bind/layout work is not committed. Restore only the invalidations consumed at
            // the beginning; callbacks may already have raised additional ones independently.
            for (flag, consumed) in [
                (self.items_dirty.as_ref(), items_changed),
                (&self.force_bind, force_bind),
                (&self.rows_dirty, rows_dirty),
            ] {
                if consumed {
                    flag.set(true);
                }
            }
            return Err(error);
        }

        self.prepared_width = width;
        self.prepared_range = (start, end);
        self.active_row_count = active_count;
        Ok(parent_visible && self.is_visible())
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        // ScrollArea has already committed the queued offset before constructing this context.
        self.requested_scroll_offset.take();
        self.pending_scroll_offset.take();
        let SceneInfo { x: bg_x, y: bg_y } = self
            .bg
            .after_compute_layout(&mut ctx.child_ctx(ctx.parent_pos))?;

        let viewport = self.scroll_controller()?.viewport().ok_or_else(|| {
            anyhow::anyhow!(
                "owning ScrollArea must publish its viewport before virtual content scene layout"
            )
        })?;
        let scroll_y = self.scroll_controller()?.offset();
        // Retry only when the committed viewport changes the rows or the scroll extent.
        if self.prepared_width != Some(viewport.width)
            || self.prepared_range != self.viewport_range(Some(viewport), scroll_y)
        {
            ctx.request_redraw();
        }

        for slot in self.slots.iter_mut().take(self.active_row_count) {
            slot.row
                .after_compute_layout(&mut ctx.child_ctx((bg_x, bg_y)))?;
        }

        self.scroll_extent
            .after_compute_layout(&mut ctx.child_ctx((bg_x, bg_y)))?;
        Ok(SceneInfo { x: bg_x, y: bg_y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget(self.bg.as_mut())?;
        for slot in self.slots.iter_mut().take(self.active_row_count) {
            ctx.render_widget(slot.row.as_mut())?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording<bool> {
        if self.id() == source {
            self.render(ctx)?;
            self.render_portals(ctx)?;
            return std::ops::ControlFlow::Continue(true);
        }
        for slot in &mut self.slots {
            if slot.row.render_drag_preview(ctx, source)? {
                return std::ops::ControlFlow::Continue(true);
            }
        }
        std::ops::ControlFlow::Continue(false)
    }

    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        if Row::HAS_PORTALS {
            for slot in self.slots.iter_mut().take(self.active_row_count) {
                ctx.render_widget_portals(slot.row.as_mut())?;
            }
        }
        std::ops::ControlFlow::Continue(())
    }

    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !Row::HAS_PORTALS || !self.bg.is_visible() {
            return Ok(false);
        }
        for slot in self.slots.iter().take(self.active_row_count).rev() {
            if slot.row.hit_test_portals(result, pos)? {
                self.add_root_hit(result, pos);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.binding.retire();
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for slot in &mut self.slots {
            errors.record(slot.row.drop_widget(ctx));
        }
        errors.record(self.scroll_extent.drop_widget(ctx));
        errors.record(self.bg.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.index_scroll_installed = false;
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for slot in &mut self.slots {
            errors.record(slot.row.drop_events(ctx));
        }
        errors.record(self.scroll_extent.drop_events(ctx));
        errors.record(self.bg.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for slot in &mut self.slots {
            errors.record(slot.row.drop_animations(ctx));
        }
        errors.record(self.scroll_extent.drop_animations(ctx));
        errors.record(self.bg.drop_animations(ctx));
        errors.finish()
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.bg.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !self.bg.box_hit_test(pos)? {
            return Ok(false);
        }
        for slot in self.slots.iter().take(self.active_row_count) {
            if slot.row.hit_test(result, pos, clip_region)? {
                // Virtual rows are traversed manually, so the component macro cannot append the
                // viewport ancestor. Keep it in the path so viewport-owned wheel input remains
                // reachable over row content; this repairs event ownership at its source.
                self.add_root_hit(result, pos);
                return Ok(true);
            }
        }
        self.bg.hit_test(result, pos, clip_region)
    }
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    fn add_root_hit(&self, result: &mut BoxHitTestResult, pos: (f32, f32)) {
        result.add(HitTestEntry {
            target: self.bg.id(),
            position: pos,
            cursor: self.bg.get_base().get_cursor(),
        });
    }
}

impl<Row: Widget + StyleExt> ElementSetup for VirtualList<Row> {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = ();

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let item_count = Rc::clone(&self.item_count);
        let extents = Rc::clone(&self.extents);
        let scroll = self.scroll_controller()?.vertical_controller();
        if self.index_scroll_installed {
            return Ok(());
        }
        self.bg.on_scroll_to_index(ctx, move |event_ctx| {
            let index = event_ctx.event.index;
            let count = item_count.get();
            let offset = extents
                .get()
                .offset(index)
                .filter(|_| index < count)
                .ok_or_else(|| {
                    anyhow::anyhow!("virtual list index {index} is outside {count} items")
                })?;
            if scroll.set_offset(offset)? {
                event_ctx.request_redraw();
            }
            Ok(())
        });
        self.index_scroll_installed = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::align_reusable_slots;

    #[test]
    fn incremental_scroll_reuses_every_overlapping_logical_row() {
        let mut slots = vec![Some(0), Some(1), Some(2), Some(3)];

        align_reusable_slots(&mut slots, 3, |destination, index| {
            *index == Some(destination + 1)
        });

        assert_eq!(slots, [Some(1), Some(2), Some(3), Some(0)]);
    }
}
