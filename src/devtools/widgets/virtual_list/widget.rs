use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::{
    Color,
    build::{BuildContext, Clippable, ElementSetup, RenderCtx, SceneInfo, Widget},
    elements::Rect,
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    prelude::{absolute, px},
    props::{BorderRadius, BorderWidths},
    scene::scene_ctx::SceneCtx,
    semantics::{SemanticCount, SemanticRole},
    var::StateCell,
};

use super::{
    DEFAULT_BUFF_CNT, DEFAULT_ITEM_HEIGHT, DragPreviewClipTransform, ItemHeightPolicy, PoolSlot,
    VirtualList, bind_row_identity,
    reorder::{ReorderPin, ReorderProjection, projected_top},
    take_dirty,
};

fn measured_outer_height(height: f32, margin_top: f32, margin_bottom: f32) -> f32 {
    height + margin_top + margin_bottom
}

fn uses_auto_row_height(measured: bool, has_custom_measurer: bool) -> bool {
    measured && !has_custom_measurer
}

fn needs_measurement_pass(measurement_dirty: bool, width_changed: bool) -> bool {
    measurement_dirty || width_changed
}

fn needs_projected_row_layout(
    rows_dirty: bool,
    range_changed: bool,
    projection_changed: bool,
) -> bool {
    rows_dirty || range_changed || projection_changed
}

fn needs_reorder_preview_layout(rows_dirty: bool, projection_changed: bool) -> bool {
    rows_dirty || projection_changed
}

fn align_reusable_slots<T>(
    slots: &mut [T],
    active_count: usize,
    expected_at: impl Fn(usize, &T) -> bool,
    reserved: impl Fn(&T) -> bool,
) {
    for destination in 0..active_count {
        if expected_at(destination, &slots[destination]) {
            continue;
        }
        let source = (destination + 1..slots.len())
            .find(|&slot| expected_at(destination, &slots[slot]))
            .or_else(|| {
                reserved(&slots[destination])
                    .then(|| (destination + 1..slots.len()).find(|&slot| !reserved(&slots[slot])))
                    .flatten()
            });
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
        projected: bool,
    ) -> (usize, usize) {
        let Some(viewport) =
            viewport.filter(|v| self.layout_visible && v.width > 0.0 && v.height > 0.0)
        else {
            return (0, 0);
        };
        let (start, end) = self
            .extent_index
            .visible_range(self.buff_cnt, offset, viewport.height);
        if projected {
            // Extracting the source can expose a row at either viewport edge.
            (
                start.saturating_sub(1),
                end.saturating_add(1).min(self.item_count()),
            )
        } else {
            (start, end)
        }
    }
}

fn resolve_drag_preview_clip_transform(
    resolver: Option<&DragPreviewClipTransform>,
    source: gfx_ui::ids::ElementId,
) -> Option<Affine> {
    resolver.and_then(|resolve| resolve(source))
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
            let mut viewport_proxy = Rect::build(ctx)?;
            let mut scroll_extent = Rect::build(ctx)?;
            let mut reorder_preview = Rect::build(ctx)?;
            for rect in [&mut viewport_proxy, &mut scroll_extent] {
                rect.position(absolute())
                    .color(Color::TRANSPARENT)
                    .exclude_from_semantics();
            }
            viewport_proxy.width(px(0.0)).height(px(0.0));
            reorder_preview
                .position(absolute())
                .color(Color::TRANSPARENT)
                .border_color(Color::rgb(0, 120, 255))
                .border_widths(BorderWidths::all(1.0))
                .border_radius(BorderRadius::all(4.0))
                .automation_id("virtual-reorder-preview")
                .visible(false);
            ctx.tree.set_children(
                bg.id(),
                &[
                    viewport_proxy.id(),
                    scroll_extent.id(),
                    reorder_preview.id(),
                ],
            )?;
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
                viewport_proxy,
                scroll_extent,
                scroll: None,
                reorder_preview,
                drag_preview_clip: None,
                drag_preview_clip_transform: None,
                active_row_count: 0,
                layout_visible: false,
                prepared_range: (0, 0),
                prepared_width: None,
                item_count,
                items_dirty: Rc::new(Cell::new(true)),
                force_bind: Rc::new(Cell::new(true)),
                item_token: None,
                rows_dirty: Rc::new(Cell::new(true)),
                item_height: ItemHeightPolicy::Fixed(DEFAULT_ITEM_HEIGHT),
                height_source_factory: None,
                binding,
                row_height_measurer: None,
                extent_index: super::VirtualExtentIndex::new(DEFAULT_ITEM_HEIGHT),
                preferred_anchor: None,
                height_dirty: Rc::new(Cell::new(true)),
                content_height_binding: None,
                last_measurement_width: None,
                measurement_dirty: false,
                pending_scroll_offset: None,
                requested_scroll_offset: Rc::new(Cell::new(None)),
                width: super::WidthPolicy::Viewport,
                buff_cnt: DEFAULT_BUFF_CNT,
                slots: Vec::new(),
                reset_pool: false,
                interaction_transform: None,
                reorder_pin: RefCell::new(None),
                last_reorder_projection: None,
                mount_row: None,
                bind_row: None,
                index_scroll_installed: false,
            }))
        })
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.interaction_transform = Some(transform.clone());
        self.bg.bind_interaction_transform(transform);
        self.viewport_proxy.bind_interaction_transform(transform);
        self.scroll_extent.bind_interaction_transform(transform);
        self.reorder_preview.bind_interaction_transform(transform);
        if let Some(clip) = &mut self.drag_preview_clip {
            clip.bind_interaction_transform(transform);
        }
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
        let width = self
            .width
            .resolve(viewport.map(|viewport| viewport.width))?;
        self.reset_row_pool(ctx)?;
        let source_changed = self.items_dirty.get();
        let measurement_epoch_dirty = self.height_dirty.get();
        self.sync_extents(source_changed)?;
        let current_offset = self.scroll_offset()?;
        let scroll_offset = self
            .reveal_offset(viewport.map_or(0.0, |viewport| viewport.height))
            .or(self.requested_scroll_offset.get())
            .or(self.pending_scroll_offset)
            .unwrap_or(current_offset.1);
        if scroll_offset != current_offset.1 {
            self.scroll_controller()?
                .request_layout_vertical_offset(scroll_offset)?;
        }
        let total_height = self.total_height();
        if let Some(height) = &self.content_height_binding {
            height.set_if_changed(total_height);
        }
        // VirtualList is content-sized. The proxy receives the owning viewport's committed scene
        // origin after layout so it remains correct even when a composite consumes one scroll
        // axis internally (DataGrid consumes horizontal movement inside each row).
        self.bg.height(px(total_height));
        self.scroll_extent
            .inset_left(px(0.0))
            .inset_top(px(0.0))
            .width(width.content.map_or(
                gfx_ui::lib::taffy::Dimension::percent(1.0),
                gfx_ui::lib::taffy::Dimension::length,
            ))
            .height(px(total_height));
        let bg_visible = self.bg.before_compute_layout(ctx, parent_visible)?;
        self.layout_visible = bg_visible;
        self.viewport_proxy.before_compute_layout(ctx, bg_visible)?;
        self.scroll_extent.before_compute_layout(ctx, bg_visible)?;
        if let Some(clip) = &mut self.drag_preview_clip {
            clip.before_compute_layout(ctx, bg_visible)?;
        }

        // An unpublished or collapsed viewport has no visible rows. Its first real layout
        // requests a same-frame retry below instead of constructing an estimated row pool.
        let nonempty = bg_visible
            && viewport.is_some_and(|viewport| viewport.width > 0.0 && viewport.height > 0.0);
        let pinned = nonempty
            .then(|| {
                self.reorder_pin
                    .borrow()
                    .as_ref()
                    .and_then(|pin| pin.current(ctx.drag_preview_source(), source_changed))
            })
            .flatten();
        let projection = pinned.as_ref().and_then(ReorderPin::projection);
        let (start, end) = self.viewport_range(viewport, scroll_offset, projection.is_some());
        let active_count = end.saturating_sub(start);
        let projection_changed = self.last_reorder_projection != projection;
        self.ensure_row_pool(ctx, active_count + usize::from(pinned.is_some()))?;
        let pinned_element = pinned.as_ref().map(|pinned| pinned.element);
        let pinned_index = pinned.as_ref().and_then(|pinned| pinned.index);
        align_reusable_slots(
            &mut self.slots,
            active_count,
            |destination, slot| {
                let index = start + destination;
                pinned.as_ref().is_some_and(|pinned| {
                    slot.row.id() == pinned.element && pinned.index == Some(index)
                }) || (pinned_element != Some(slot.row.id())
                    && pinned_index != Some(index)
                    && slot.binding.index() == Some(index))
            },
            |slot| pinned_element == Some(slot.row.id()),
        );
        let pinned_slot = pinned_element
            .and_then(|element| self.slots.iter().position(|slot| slot.row.id() == element));

        // Consume only the invalidation that starts this pass. A binder may synchronously mutate
        // the source or bound width; its watcher must leave the next pass dirty instead of being
        // overwritten when this pass finishes.
        let items_changed = take_dirty(&self.items_dirty);
        let force_bind = take_dirty(&self.force_bind);
        let rows_dirty = take_dirty(&self.rows_dirty);
        let item_width = width.row;
        let measured = matches!(self.item_height, ItemHeightPolicy::Measured { .. });
        // A custom measurer reads intrinsic descendants that do not size the row root (DataGrid's
        // absolutely positioned cells are the canonical case). Keep that root on the corrected
        // indexed height; only the default root measurer may leave the root itself at `auto`.
        let auto_height = uses_auto_row_height(measured, self.row_height_measurer.is_some());
        let mut measurement_dirty = measured && (source_changed || measurement_epoch_dirty);
        let pass_result = (|| -> gfx_ui::errors::Result<()> {
            for slot in 0..active_count {
                let item_idx = start + slot;
                let PoolSlot {
                    row,
                    binding,
                    token,
                } = &mut self.slots[slot];
                let range_changed = binding.index() != Some(item_idx);
                if needs_projected_row_layout(rows_dirty, range_changed, projection_changed) {
                    let (mut top, height) = self.extent_index.item(item_idx).ok_or_else(|| {
                        anyhow::anyhow!("missing virtual extent for item {item_idx}")
                    })?;
                    if let Some(ReorderProjection {
                        source,
                        destination,
                    }) = projection
                    {
                        let source_height = self
                            .extent_index
                            .item(source)
                            .ok_or_else(|| {
                                anyhow::anyhow!("missing virtual extent for source item {source}")
                            })?
                            .1;
                        top = projected_top(item_idx, top, source, source_height, destination);
                    }
                    Self::configure_row_layout(row, top, height, item_width, auto_height);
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
                if measured && ctx.tree.is_dirty(row.id())? {
                    measurement_dirty = true;
                }
            }

            for (slot_index, slot) in self.slots.iter_mut().enumerate().skip(active_count) {
                if pinned_slot == Some(slot_index) {
                    // Keep the physical source row bound while auto-scroll recycles the visible
                    // slots. Its live subtree is still needed by the frontmost preview pass.
                    slot.row.before_compute_layout(ctx, bg_visible)?;
                    continue;
                }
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
            super::restore_consumed_dirty(&self.items_dirty, items_changed);
            super::restore_consumed_dirty(&self.force_bind, force_bind);
            super::restore_consumed_dirty(&self.rows_dirty, rows_dirty);
            return Err(error);
        }

        self.prepared_width = Some(width);
        self.prepared_range = (start, end);
        self.active_row_count = active_count;
        self.last_reorder_projection = projection;
        if needs_reorder_preview_layout(rows_dirty, projection_changed) {
            Self::configure_reorder_preview(
                self.reorder_preview.as_mut(),
                &self.extent_index,
                projection,
                item_width,
            )?;
        }
        self.reorder_preview.before_compute_layout(
            ctx,
            bg_visible && projection.is_some_and(|p| p.destination.is_some()),
        )?;
        self.measurement_dirty = measurement_dirty;
        Ok(parent_visible && self.is_visible())
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        // ScrollArea has already committed the queued offset before constructing this context.
        // Navigation takes precedence and retires any superseded measured anchor in this pass.
        self.requested_scroll_offset.take();
        self.pending_scroll_offset.take();
        let SceneInfo { x: bg_x, y: bg_y } = self
            .bg
            .after_compute_layout(&mut ctx.child_ctx(ctx.parent_pos))?;

        let (bg_width, bg_height) = self.bg.get_size();
        let viewport = self.scroll_controller()?.viewport().ok_or_else(|| {
            anyhow::anyhow!(
                "owning ScrollArea must publish its viewport before virtual content scene layout"
            )
        })?;
        let scroll_y = self.scroll_offset()?.1;
        let width_changed = self.prepared_width != Some(self.width.resolve(Some(viewport.width))?);
        if width_changed {
            // A binder may publish another width during preparation; consume it before presenting.
            self.rows_dirty.set(true);
        }
        // Root fix: viewport height alone does not invalidate the prepared rows. Compare the
        // committed, clamped viewport against the actual range used by this pass, including
        // reorder overscan. Keep the same-frame retry when rows or horizontal extents change.
        if width_changed
            || self.prepared_range
                != self.viewport_range(
                    Some(viewport),
                    scroll_y,
                    self.last_reorder_projection.is_some(),
                )
        {
            ctx.request_redraw();
        }

        for slot in self.slots.iter_mut().take(self.active_row_count) {
            slot.row
                .after_compute_layout(&mut ctx.child_ctx((bg_x, bg_y)))?;
        }

        self.reorder_preview
            .after_compute_layout(&mut ctx.child_ctx((bg_x, bg_y)))?;

        // Hidden ancestors produce zero Taffy sizes, not intrinsic row measurements. Preserve
        // indexed estimates/corrections until a visible layout supplies valid geometry again.
        if let ItemHeightPolicy::Measured { estimate } = &self.item_height
            && self.layout_visible
            && bg_width > 0.0
            && bg_height > 0.0
        {
            let estimate = *estimate;
            let measurement_width = self
                .slots
                .first()
                .filter(|_| self.active_row_count > 0)
                .map_or(bg_width, |slot| slot.row.get_base().get_size().0);
            let anchor = self.scroll_anchor(scroll_y);
            let width_changed = self
                .last_measurement_width
                .replace(measurement_width)
                .is_some_and(|previous| previous != measurement_width);
            if width_changed {
                // Intrinsic wrapping depends on the row constraint. Discard every old correction
                // before applying this pass's new-width measurements.
                self.extent_index
                    .reset_measured(self.item_count(), estimate)?;
                if let Some(source) = &mut *self.binding.heights.borrow_mut() {
                    source.clear_measurements();
                }
            }
            let mut measurements_changed = false;
            if needs_measurement_pass(self.measurement_dirty, width_changed) {
                let mut measurements = Vec::with_capacity(self.active_row_count);
                for slot in self.slots.iter().take(self.active_row_count) {
                    if let Some(index) = slot.binding.index() {
                        let height = if let Some(measure) = &self.row_height_measurer {
                            measure(slot.row.as_ref(), ctx.tree)?
                        } else {
                            let layout = ctx.tree.layout(slot.row.id())?;
                            measured_outer_height(
                                layout.size.height,
                                layout.margin.top,
                                layout.margin.bottom,
                            )
                        };
                        measurements.push((index, height));
                    }
                }
                measurements_changed = self.extent_index.apply_measurements(&measurements)?;
                if let Some(source) = &mut *self.binding.heights.borrow_mut() {
                    source.record_measurements(&self.extent_index, &measurements, estimate)?;
                }
            }
            self.measurement_dirty = false;
            if width_changed || measurements_changed {
                self.pending_scroll_offset =
                    anchor.map(|anchor| self.restore_scroll_anchor(anchor));
                self.rows_dirty.set(true);
                // The renderer retries inside the current frame transaction, so estimated
                // geometry cannot reach presentation as an intermediate frame.
                ctx.request_redraw();
            }
        }

        if let Some(height) = &self.content_height_binding
            && height.get_val() != self.total_height()
        {
            height.set(self.total_height());
            ctx.request_redraw();
        }

        self.finish_index_reveal(ctx, viewport.height)?;

        // Root-cause fix: viewport helpers are scene geometry, not list content. Their previous
        // height used to create false overflow on every shrinking frame, even with just two rows.
        let viewport_rect = gfx_ui::lib::peniko::kurbo::Rect::from_origin_size(
            (0.0, 0.0),
            (f64::from(viewport.width), f64::from(viewport.height)),
        );
        gfx_ui::utils::scene::update_scene_rect(
            &mut ctx.child_ctx((viewport.x, viewport.y)),
            self.viewport_proxy.as_mut(),
            viewport_rect,
        )?;
        self.scroll_extent
            .after_compute_layout(&mut ctx.child_ctx((bg_x, bg_y)))?;
        if let Some(clip) = &mut self.drag_preview_clip {
            gfx_ui::utils::scene::update_scene_rect(
                &mut ctx.child_ctx((viewport.x, viewport.y)),
                clip.as_mut(),
                viewport_rect,
            )?;
        }

        Ok(SceneInfo { x: bg_x, y: bg_y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget(self.bg.as_mut())?;
        for slot in self.slots.iter_mut().take(self.active_row_count) {
            ctx.render_widget(slot.row.as_mut())?;
        }
        ctx.render_widget(self.reorder_preview.as_mut())?;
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
        if self.reorder_preview.render_drag_preview(ctx, source)? {
            return std::ops::ControlFlow::Continue(true);
        }
        std::ops::ControlFlow::Continue(false)
    }

    fn render_drag_preview_companions(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording {
        use gfx_ui::build::RecordingResultExt as _;
        let Some(clip) = &mut self.drag_preview_clip else {
            return std::ops::ControlFlow::Continue(());
        };
        // `None` means this source has no distributed presentation in this list. Do not create an
        // empty frontmost clip or visit every pooled row for unrelated drag transactions.
        let Some(transform) =
            resolve_drag_preview_clip_transform(self.drag_preview_clip_transform.as_ref(), source)
        else {
            return std::ops::ControlFlow::Continue(());
        };
        let clipped = ctx
            .with_drag_preview_companion_transform(transform, |ctx| clip.begin_clip(ctx))
            .recording()?;
        if !clipped {
            return std::ops::ControlFlow::Continue(());
        }
        for slot in self.slots.iter_mut().take(self.active_row_count) {
            slot.row.render_drag_preview_companions(ctx, source)?;
        }
        clip.end_clip(ctx).recording()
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
        errors.record(self.viewport_proxy.drop_widget(ctx));
        errors.record(self.scroll_extent.drop_widget(ctx));
        errors.record(self.reorder_preview.drop_widget(ctx));
        if let Some(clip) = &mut self.drag_preview_clip {
            errors.record(clip.drop_widget(ctx));
        }
        errors.record(self.bg.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.index_scroll_installed = false;
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for slot in &mut self.slots {
            errors.record(slot.row.drop_events(ctx));
        }
        errors.record(self.viewport_proxy.drop_events(ctx));
        errors.record(self.scroll_extent.drop_events(ctx));
        errors.record(self.reorder_preview.drop_events(ctx));
        if let Some(clip) = &mut self.drag_preview_clip {
            errors.record(clip.drop_events(ctx));
        }
        errors.record(self.bg.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for slot in &mut self.slots {
            errors.record(slot.row.drop_animations(ctx));
        }
        errors.record(self.viewport_proxy.drop_animations(ctx));
        errors.record(self.scroll_extent.drop_animations(ctx));
        errors.record(self.reorder_preview.drop_animations(ctx));
        if let Some(clip) = &mut self.drag_preview_clip {
            errors.record(clip.drop_animations(ctx));
        }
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
        // Primitive hit testing intentionally has no parent traversal context. This preview is
        // visited manually, so guard its display state here; otherwise its retained landing
        // bounds invisibly cover the row that moved into the same slot.
        if self.reorder_preview.is_visible()
            && self.reorder_preview.hit_test(result, pos, clip_region)?
        {
            self.add_root_hit(result, pos);
            return Ok(true);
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
        let extents = self.extent_index();
        let scroll = self.scroll_controller()?.vertical_controller();
        if self.index_scroll_installed {
            return Ok(());
        }
        super::install_index_scroll_handler(self.bg.as_mut(), ctx, item_count, extents, scroll);
        self.index_scroll_installed = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Affine, DragPreviewClipTransform, Rc, align_reusable_slots, measured_outer_height,
        needs_measurement_pass, needs_projected_row_layout, needs_reorder_preview_layout,
        resolve_drag_preview_clip_transform, uses_auto_row_height,
    };

    #[derive(Debug, PartialEq)]
    struct ReusableSlot {
        index: usize,
        dragged: bool,
    }

    const fn reusable_slot(index: usize, dragged: bool) -> ReusableSlot {
        ReusableSlot { index, dragged }
    }

    // Regression: an unmatched source used to fall back to identity, opening an empty retained
    // clip and traversing every visible row during unrelated drag transactions. Explicit identity
    // remains meaningful for the matching column at the beginning of its drag.
    #[test]
    fn only_a_matching_source_enters_the_companion_pass() {
        let matching = gfx_ui::ids::ElementId::new(7);
        let resolver: DragPreviewClipTransform =
            Rc::new(move |source| (source == matching).then_some(Affine::IDENTITY));

        assert_eq!(
            resolve_drag_preview_clip_transform(Some(&resolver), matching),
            Some(Affine::IDENTITY)
        );
        assert_eq!(
            resolve_drag_preview_clip_transform(Some(&resolver), gfx_ui::ids::ElementId::new(8)),
            None
        );
        assert_eq!(resolve_drag_preview_clip_transform(None, matching), None);
    }

    #[test]
    fn incremental_scroll_reuses_every_overlapping_logical_row() {
        let mut slots = vec![Some(0), Some(1), Some(2), Some(3)];

        align_reusable_slots(
            &mut slots,
            3,
            |destination, index| *index == Some(destination + 1),
            |_| false,
        );

        assert_eq!(slots, [Some(1), Some(2), Some(3), Some(0)]);
    }

    // Regression: an offscreen drag source occupies the spare slot and must never be rebound to
    // newly visible content while edge auto-scroll rotates the ordinary row pool around it.
    #[test]
    fn incremental_scroll_keeps_an_offscreen_drag_source_outside_the_active_pool() {
        let mut slots = vec![
            reusable_slot(0, true),
            reusable_slot(1, false),
            reusable_slot(2, false),
            reusable_slot(3, false),
        ];

        align_reusable_slots(
            &mut slots,
            3,
            |destination, slot| !slot.dragged && slot.index == destination + 1,
            |slot| slot.dragged,
        );

        assert_eq!(
            slots.iter().map(|slot| slot.index).collect::<Vec<_>>(),
            [1, 2, 3, 0]
        );
        assert!(slots[3].dragged);
    }

    #[test]
    fn visible_drag_source_is_aligned_to_its_authoritative_index() {
        let mut slots = vec![
            reusable_slot(1, false),
            reusable_slot(2, false),
            reusable_slot(0, true),
        ];

        align_reusable_slots(
            &mut slots,
            3,
            |destination, slot| {
                (slot.dragged && destination == 0) || (!slot.dragged && slot.index == destination)
            },
            |slot| slot.dragged,
        );

        assert!(slots[0].dragged);
        assert_eq!(
            slots.iter().map(|slot| slot.index).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    // Regression: an external source transaction can move the dragged identity backward while an
    // ordinary slot is still bound to that destination index. The physical preview row must win;
    // otherwise the ordinary slot renders a duplicate source and the preview row is recycled out.
    #[test]
    fn backward_source_move_keeps_the_dragged_slot_authoritative() {
        let mut slots = vec![
            reusable_slot(0, false),
            reusable_slot(1, false),
            reusable_slot(2, true),
            reusable_slot(3, false),
            reusable_slot(4, false),
        ];
        let pinned_index = 0;

        align_reusable_slots(
            &mut slots,
            4,
            |destination, slot| {
                (slot.dragged && destination == pinned_index)
                    || (!slot.dragged && destination != pinned_index && slot.index == destination)
            },
            |slot| slot.dragged,
        );

        assert!(slots[0].dragged);
        assert!(slots.iter().skip(4).all(|slot| !slot.dragged));
    }

    // Regression: Taffy's node size excludes margins. Using only size.height made adjacent
    // intrinsic rows overlap because their indexed extent omitted both vertical margins.
    #[test]
    fn intrinsic_extent_includes_vertical_margins() {
        assert_eq!(measured_outer_height(40.0, 6.0, 8.0), 54.0);
    }

    // Regression: a custom descendant measurer may read absolutely positioned content that does
    // not contribute to its row root. Leaving that root at auto exposed a 1px DataGrid row even
    // though the corrected extent index held the full wrapped-cell height.
    #[test]
    fn custom_measurement_keeps_the_row_root_on_its_corrected_extent() {
        assert!(uses_auto_row_height(true, false));
        assert!(!uses_auto_row_height(true, true));
        assert!(!uses_auto_row_height(false, false));
    }

    // Regression: measured rows used to query every active row and cell on pure paint redraws.
    // Only changes that can affect intrinsic geometry should pay for another measurement pass.
    #[test]
    fn paint_only_frames_do_not_remeasure_rows() {
        assert!(!needs_measurement_pass(false, false));
        assert!(needs_measurement_pass(true, false));
        assert!(needs_measurement_pass(false, true));
    }

    // Regression: every pointer Over requests a redraw, but a stable projected destination does
    // not change geometry. Rewriting every pooled row and the preview on those frames dirtied
    // Taffy and made fast DataGrid drags stutter.
    #[test]
    fn stable_reorder_projection_does_not_reconfigure_layout() {
        assert!(!needs_projected_row_layout(false, false, false));
        assert!(!needs_reorder_preview_layout(false, false));
        assert!(needs_projected_row_layout(true, false, false));
        assert!(needs_projected_row_layout(false, true, false));
        assert!(needs_projected_row_layout(false, false, true));
        assert!(needs_reorder_preview_layout(true, false));
        assert!(needs_reorder_preview_layout(false, true));
    }
}
