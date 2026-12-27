use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    ids::ElementId,
    layout::{LayoutTree, Style, StyleExt},
    lib::{peniko::kurbo::Affine, taffy::Dimension},
    prelude::{absolute, pct, px},
    semantics::SemanticTarget,
    var::{DerivedCell, ListModel, RowToken, StateCell},
};

use crate::devtools::widgets::scroll_area::{ScrollAnchor, ScrollAreaController};

const DEFAULT_ITEM_HEIGHT: f32 = 32.0;
const DEFAULT_BUFF_CNT: usize = 1;

type ItemHeightResolver = Rc<dyn Fn(usize) -> anyhow::Result<f32>>;
type RowHeightMeasurer<Row> = Rc<dyn Fn(&Row, &LayoutTree) -> gfx_ui::errors::Result<f32>>;
type DragPreviewClipTransform = Rc<dyn Fn(ElementId) -> Option<Affine>>;

enum ItemHeightPolicy {
    Fixed(f32),
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "The extent resolver retains its tested source policies; inspector rows use a fixed height."
        )
    )]
    Precomputed {
        resolve: ItemHeightResolver,
        incremental: bool,
    },
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "The extent resolver retains its tested source policies; inspector rows use a fixed height."
        )
    )]
    Measured {
        estimate: f32,
    },
}

fn resolved_content_height(policy: &ItemHeightPolicy, count: usize, indexed_total: f32) -> f32 {
    match policy {
        ItemHeightPolicy::Fixed(height) => count as f32 * *height,
        ItemHeightPolicy::Precomputed { .. } | ItemHeightPolicy::Measured { .. } => indexed_total,
    }
}

fn take_dirty(dirty: &Cell<bool>) -> bool {
    dirty.replace(false)
}

fn restore_consumed_dirty(dirty: &Cell<bool>, consumed: bool) {
    if consumed {
        dirty.set(true);
    }
}

mod binding;
pub(crate) mod extent;
mod height_policy;
mod height_sync;
#[cfg(test)]
mod height_tests;
mod heights;
#[cfg(test)]
mod incremental_tests;
#[cfg(test)]
mod lifecycle_tests;
pub(crate) mod navigation;
mod reorder;
mod row_binding;
#[cfg(test)]
mod stabilization_tests;
#[cfg(test)]
mod viewport_tests;
mod widget;
mod width;
#[cfg(test)]
mod width_tests;

use binding::{ItemsWatch, ListBinding};
use extent::VirtualExtentIndex;
use heights::{HeightSource, HeightSourceFactory};
use reorder::ReorderPin;
pub use row_binding::VirtualListRowBinding;
use row_binding::bind_row_identity;
use width::WidthPolicy;

type RowMount<Row> = Box<
    dyn Fn(&mut BuildContext, &VirtualListRowBinding, &mut Box<Row>) -> gfx_ui::errors::Result<()>
        + 'static,
>;
type RowBinder<Row> =
    Box<dyn Fn(&mut BuildContext, usize, &mut Box<Row>) -> gfx_ui::errors::Result<()> + 'static>;

#[derive(Clone)]
struct BoundRow {
    id: ElementId,
    binding: VirtualListRowBinding,
}

struct PoolSlot<Row> {
    row: Box<Row>,
    binding: VirtualListRowBinding,
    token: Option<RowToken>,
}

impl<Row> gfx_ui::build::WidgetTraceField for PoolSlot<Row>
where
    Row: Widget + gfx_ui::build::WidgetTraceNode,
{
    fn collect_widget_trace_field(
        &self,
        traces: &mut Vec<gfx_ui::build::WidgetTrace>,
        current_trace: &str,
    ) {
        gfx_ui::build::WidgetTraceField::collect_widget_trace_field(
            &self.row,
            traces,
            &format!("{current_trace}.row"),
        );
    }

    fn collect_widget_trace_structure(&self, structure: &mut gfx_ui::build::WidgetTraceStructure) {
        structure.record_label("row");
        gfx_ui::build::WidgetTraceField::collect_widget_trace_structure(&self.row, structure);
    }

    fn visit_widget_trace_field_mut<V: gfx_ui::build::WidgetTraceMutVisitor>(
        &mut self,
        visitor: &mut V,
    ) {
        gfx_ui::build::WidgetTraceField::visit_widget_trace_field_mut(&mut self.row, visitor);
    }
}

impl<Row: Widget + StyleExt> StyleExt for VirtualList<Row> {
    fn style_mut(&mut self) -> &mut Style {
        self.bg.style_mut()
    }

    fn style(&self) -> &Style {
        self.bg.style()
    }
}

#[derive(gfx_ui::macros::WidgetTrace)]
pub struct VirtualList<Row: Widget + StyleExt> {
    #[widget_trace]
    pub bg: Box<Rect>,
    #[widget_trace]
    viewport_proxy: Box<Rect>,
    #[widget_trace]
    scroll_extent: Box<Rect>,
    scroll: Option<ScrollAreaController>,
    #[widget_trace]
    reorder_preview: Box<Rect>,
    #[widget_trace]
    drag_preview_clip: Option<Box<Rect>>,
    drag_preview_clip_transform: Option<DragPreviewClipTransform>,
    active_row_count: usize,
    layout_visible: bool,
    prepared_range: (usize, usize),
    prepared_width: Option<width::ResolvedWidth>,

    item_count: Rc<Cell<usize>>,
    items_dirty: Rc<Cell<bool>>,
    force_bind: Rc<Cell<bool>>,
    item_token: Option<Rc<dyn Fn(usize) -> Option<RowToken>>>,
    rows_dirty: Rc<Cell<bool>>,

    item_height: ItemHeightPolicy,
    height_source_factory: Option<HeightSourceFactory>,
    // Source subscriptions and non-fixed caches retire with the owning node.
    binding: Rc<ListBinding>,
    row_height_measurer: Option<RowHeightMeasurer<Row>>,
    extent_index: VirtualExtentIndex,
    preferred_anchor: Option<Rc<dyn Fn() -> Option<usize>>>,
    height_dirty: Rc<Cell<bool>>,
    content_height_binding: Option<StateCell<f32>>,
    last_measurement_width: Option<f32>,
    measurement_dirty: bool,
    pending_scroll_offset: Option<f32>,
    // Programmatic logical navigation wins over source-change anchoring in the same layout pass.
    // Otherwise expanding a tree restores the old leading row after its target asks to scroll.
    requested_scroll_offset: Rc<Cell<Option<f32>>>,
    width: WidthPolicy,
    buff_cnt: usize,

    #[widget_trace]
    slots: Vec<PoolSlot<Row>>,
    reset_pool: bool,
    interaction_transform: Option<StateCell<Affine>>,
    reorder_pin: RefCell<Option<Rc<ReorderPin>>>,
    last_reorder_projection: Option<reorder::ReorderProjection>,
    mount_row: Option<RowMount<Row>>,
    bind_row: Option<RowBinder<Row>>,
    index_scroll_installed: bool,
}

#[cfg(test)]
pub struct VirtualListItems<'a, Row: Widget + StyleExt, T: 'static> {
    list: &'a mut VirtualList<Row>,
    items: ListModel<T>,
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    fn item_count(&self) -> usize {
        self.item_count.get()
    }

    fn total_height(&self) -> f32 {
        // Preserve the fixed path's immediate content-height semantics between a State write and
        // the next layout transaction; indexed height policies are intentionally transactional.
        resolved_content_height(
            &self.item_height,
            self.item_count(),
            self.extent_index.total(),
        )
    }

    fn install_items_watch<T: 'static>(
        items: impl Into<ListModel<T>>,
        item_count: Rc<Cell<usize>>,
        items_dirty: Rc<Cell<bool>>,
        redraw_signal: Rc<Cell<bool>>,
        owner: std::rc::Weak<ListBinding>,
    ) -> ItemsWatch {
        let items = items.into();
        item_count.set(items.get_ref().len());
        items_dirty.set(true);

        let watch_source = items.clone();
        let value_source = items.clone();
        let active = Rc::new(Cell::new(true));
        let generation = active.clone();
        let watch = watch_source.watch(move || {
            if !generation.get() || !owner.upgrade().is_some_and(|owner| owner.is_live()) {
                return;
            }
            item_count.set(value_source.get_ref().len());
            items_dirty.set(true);
            redraw_signal.set(true);
        });
        ItemsWatch {
            active,
            _watch: watch,
        }
    }

    fn ensure_row_pool(
        &mut self,
        ctx: &mut BuildContext,
        required: usize,
    ) -> gfx_ui::errors::Result<()> {
        if self.slots.len() >= required {
            return Ok(());
        }
        let missing = required - self.slots.len();
        let created = ctx.construct(|ctx| {
            let mut created = Vec::with_capacity(missing);
            for _ in 0..missing {
                let mut row = Row::build(ctx)?;
                if let Some(transform) = &self.interaction_transform {
                    row.bind_interaction_transform(transform);
                }
                let binding = VirtualListRowBinding::new();
                let identity = binding.clone();
                // Register before application cleanup so even a failing cleanup retires identity.
                ctx.on_unmount(row.id(), move |_| {
                    identity.retire();
                    Ok(())
                })?;
                if let Some(mount_row) = &self.mount_row {
                    mount_row(ctx, &binding, &mut row)?;
                }
                row.position(absolute());
                row.visible(false);
                ctx.add_child(self.bg.id(), row.id())?;
                created.push(PoolSlot {
                    row,
                    binding,
                    token: None,
                });
            }
            Ok(created)
        })?;
        self.binding
            .rows
            .borrow_mut()
            .extend(created.iter().map(|slot| BoundRow {
                id: slot.row.id(),
                binding: slot.binding.clone(),
            }));
        self.slots.extend(created);
        Ok(())
    }

    fn configure_row_layout(
        row: &mut Box<Row>,
        top: f32,
        item_height: f32,
        item_width: Option<f32>,
        measured: bool,
    ) {
        row.position(absolute());
        row.visible(true);
        row.height(if measured {
            Dimension::auto()
        } else {
            Dimension::length(item_height)
        });
        if let Some(width) = item_width {
            row.width(px(width));
        } else {
            row.width(pct(100.0));
        }
        row.inset_top(px(top));
        row.inset_left(px(0.0));
    }

    fn configure_reorder_preview(
        preview: &mut Rect,
        extents: &VirtualExtentIndex,
        projection: Option<reorder::ReorderProjection>,
        item_width: Option<f32>,
    ) -> gfx_ui::errors::Result<()> {
        let Some(projection) = projection.filter(|projection| projection.destination.is_some())
        else {
            preview.visible(false);
            return Ok(());
        };
        let source_height = extents
            .item(projection.source)
            .ok_or_else(|| anyhow::anyhow!("missing virtual extent for reorder source"))?
            .1;
        let top = reorder::projected_placeholder_top(extents, projection)
            .ok_or_else(|| anyhow::anyhow!("missing virtual extent for reorder destination"))?;
        preview
            .visible(true)
            .height(px(source_height))
            .inset_top(px(top))
            .inset_left(px(0.0));
        if let Some(width) = item_width {
            preview.width(px(width));
        } else {
            preview.width(pct(100.0));
        }
        Ok(())
    }

    /// Return the fixed content height immediately, or the last committed indexed content height.
    #[cfg(test)]
    pub fn content_height(&self) -> f32 {
        self.total_height()
    }

    /// Publish the authoritative indexed content extent during layout. Consumers can bind a
    /// compact viewport to this state; measured corrections settle before frame presentation.
    #[cfg(test)]
    pub fn bind_content_height(&mut self, height: &StateCell<f32>) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        self.content_height_binding = Some(height.clone());
        height.set_if_changed(self.total_height());
        self.binding.ensure_live()?;
        self.bg.get_base().request_redraw();
        Ok(self)
    }

    /// Bind this virtual content to the ScrollArea that owns its viewport and offsets.
    pub fn attach_scroll_area(
        &mut self,
        controller: ScrollAreaController,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        anyhow::ensure!(
            controller.owns_content(self.id()),
            "VirtualList must attach its owning ScrollArea"
        );
        // Pool slots change logical identity while retaining their layout node IDs, so ordinary
        // node-based anchoring would preserve the wrong item after recycling. VirtualList already
        // restores its logical extent anchor when row heights or the source change.
        controller.set_anchor(ScrollAnchor::Disabled);
        self.scroll = Some(controller);
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
    }

    fn scroll_controller(&self) -> anyhow::Result<&ScrollAreaController> {
        self.binding.ensure_live()?;
        self.scroll
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("VirtualList must be attached to its owning ScrollArea"))
    }

    fn scroll_offset(&self) -> anyhow::Result<(f32, f32)> {
        Ok(self.scroll_controller()?.offset())
    }

    #[cfg(test)]
    pub fn mount_row(
        &mut self,
        f: impl Fn(&mut BuildContext, &mut Box<Row>) -> gfx_ui::errors::Result<()> + 'static,
    ) -> &mut Self {
        self.mount_bound_row(move |ctx, _, row| f(ctx, row))
    }

    /// Publish this list's logical index-scrolling contract on an owning composite semantic node.
    ///
    /// A composite such as a table can own the user-facing Grid role while `VirtualList` remains
    /// its pooled body. Forwarding keeps that wrapper on the same extent index used by layout
    /// instead of reconstructing offsets from an assumed row height.
    #[cfg(test)]
    pub fn forward_index_scroll_semantics(
        &self,
        ctx: &mut BuildContext,
        target: &mut impl Widget,
    ) -> anyhow::Result<()> {
        let scroll = self.scroll_controller()?.vertical_controller();
        let count = Rc::clone(&self.item_count);
        target.semantic_item_count(gfx_ui::semantics::SemanticCount::computed(move || {
            count.get()
        }));
        install_index_scroll_handler(
            target,
            ctx,
            Rc::clone(&self.item_count),
            self.extent_index(),
            scroll,
        );
        Ok(())
    }

    /// Initialize each pooled row once and retain a handle to its changing logical index.
    pub fn mount_bound_row(
        &mut self,
        f: impl Fn(
            &mut BuildContext,
            &VirtualListRowBinding,
            &mut Box<Row>,
        ) -> gfx_ui::errors::Result<()>
        + 'static,
    ) -> &mut Self {
        // A mounted row retains native callbacks and layout policy. Replacing only the future
        // constructor would leave existing slots attached to obsolete source/model captures.
        if self.mount_row.is_some() {
            self.reset_pool = true;
            for slot in &self.slots {
                slot.binding.set_index(None);
            }
        }
        self.mount_row = Some(Box::new(f));
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        self
    }

    fn reset_row_pool(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        if !self.reset_pool {
            return Ok(());
        }
        self.reset_pool = false;
        let slots = std::mem::take(&mut self.slots);
        self.binding.rows.borrow_mut().clear();
        self.active_row_count = 0;
        self.last_reorder_projection = None;
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for mut slot in slots {
            errors.record(slot.row.drop_widget(ctx));
        }
        errors.finish()
    }

    pub fn bind_row_indexed(
        &mut self,
        f: impl Fn(&mut BuildContext, usize, &mut Box<Row>) -> gfx_ui::errors::Result<()> + 'static,
    ) -> &mut Self {
        self.bind_row = Some(Box::new(f));
        self.height_dirty.set(true);
        self.force_bind.set(true);
        self.rows_dirty.set(true);
        self.items_dirty.set(true);
        self.bg.get_base().request_redraw();
        self
    }

    /// Rebind resident rows and invalidate all cached heights after external presentation inputs change.
    pub fn invalidate_rows(&mut self) -> &mut Self {
        self.height_dirty.set(true);
        self.force_bind.set(true);
        self.items_dirty.set(true);
        self.bg.get_base().request_redraw();
        self
    }

    pub fn watch_invalidate<V: Copy + 'static>(
        &mut self,
        source: &DerivedCell<V>,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        let owner = Rc::downgrade(&self.binding);
        let items_dirty = Rc::clone(&self.items_dirty);
        let force_bind = Rc::clone(&self.force_bind);
        let height_dirty = Rc::clone(&self.height_dirty);
        let redraw_signal = self.bg.get_base().get_redraw_signal();
        self.binding
            .invalidation
            .borrow_mut()
            .push(source.watch(move |_| {
                if !owner.upgrade().is_some_and(|owner| owner.is_live()) {
                    return;
                }
                height_dirty.set(true);
                force_bind.set(true);
                items_dirty.set(true);
                redraw_signal.set(true);
            }));
        Ok(self)
    }

    pub fn bind_items<T: 'static>(
        &mut self,
        items: impl Into<ListModel<T>>,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        let items = items.into();
        self.height_source_factory = items
            .has_stable_keys()
            .then(|| HeightSource::factory(&items));
        self.refresh_height_source();
        self.height_dirty.set(true);
        self.force_bind.set(true);
        self.item_token = if items.has_stable_keys() {
            let source = items.clone();
            Some(Rc::new(move |index| source.row_token(index))
                as Rc<dyn Fn(usize) -> Option<RowToken>>)
        } else {
            None
        };
        drop(self.binding.items.replace(Some(Self::install_items_watch(
            &items,
            Rc::clone(&self.item_count),
            Rc::clone(&self.items_dirty),
            self.bg.get_base().get_redraw_signal(),
            Rc::downgrade(&self.binding),
        ))));
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
    }

    // Tests exercise typed item callbacks; the inspector needs only source binding.
    #[cfg(test)]
    pub fn items<'a, T: 'static>(
        &'a mut self,
        items: impl Into<ListModel<T>>,
    ) -> anyhow::Result<VirtualListItems<'a, Row, T>> {
        let items = items.into();
        self.bind_items(items.clone())?;
        Ok(VirtualListItems { list: self, items })
    }

    pub(crate) fn active_row_target(
        &self,
        active: &StateCell<bool>,
        index: &StateCell<Option<usize>>,
        fallback: Option<Rc<dyn Fn() -> Option<usize>>>,
        is_available: Rc<dyn Fn(usize) -> bool>,
    ) -> SemanticTarget {
        let active = active.clone();
        let index = index.clone();
        let rows = Rc::clone(&self.binding.rows);
        SemanticTarget::computed(move || {
            if !active.get_val() {
                return None;
            }
            let index = index
                .get_val()
                .or_else(|| fallback.as_ref().and_then(|read| read()))?;
            if !is_available(index) {
                return None;
            }
            rows.borrow()
                .iter()
                .find(|row| row.binding.index() == Some(index))
                .map(|row| row.id)
        })
    }

    fn scroll_anchor(&self, offset: f32) -> Option<extent::ExtentAnchor> {
        self.preferred_anchor
            .as_ref()
            .and_then(|anchor| anchor())
            .and_then(|index| self.extent_index.anchor_at(index, offset))
            .or_else(|| self.extent_index.anchor(offset))
    }

    fn restore_scroll_anchor(&self, anchor: extent::ExtentAnchor) -> f32 {
        let offset = self.extent_index.restore_anchor(anchor);
        // Refinement can grow the focused row itself, including a row just reached by keyboard
        // navigation. Preserve its position when possible, then reveal its corrected bounds.
        self.scroll
            .as_ref()
            .and_then(|scroll| scroll.viewport())
            .and_then(|viewport| {
                self.preferred_anchor
                    .as_ref()
                    .and_then(|anchor| anchor())
                    .and_then(|index| {
                        self.extent_index
                            .ensure_visible(index, offset, viewport.height)
                    })
            })
            .unwrap_or(offset)
    }

    pub(crate) fn extent_index(&self) -> VirtualExtentIndex {
        self.extent_index.clone()
    }

    pub(crate) fn requested_scroll_offset(&self) -> Rc<Cell<Option<f32>>> {
        Rc::clone(&self.requested_scroll_offset)
    }
}

fn install_index_scroll_handler(
    target: &mut impl Widget,
    ctx: &mut BuildContext,
    item_count: Rc<Cell<usize>>,
    extents: VirtualExtentIndex,
    scroll: gfx_ui::elements::ScrollControllerY,
) {
    target.on_scroll_to_index(ctx, move |event_ctx| {
        let offset = semantic_index_offset(&extents, item_count.get(), event_ctx.event.index)?;
        if scroll.set_offset(offset)? {
            event_ctx.request_redraw();
        }
        Ok(())
    });
}

fn semantic_index_offset(
    extents: &VirtualExtentIndex,
    count: usize,
    index: usize,
) -> gfx_ui::errors::Result<f32> {
    if index >= count {
        return Err(anyhow::anyhow!("virtual list index {index} is outside {count} items").into());
    }
    Ok(extents
        .offset_of(index)
        .ok_or_else(|| anyhow::anyhow!("virtual list index {index} is outside {count} items"))?)
}

#[cfg(test)]
impl<'a, Row: Widget + StyleExt, T: 'static> VirtualListItems<'a, Row, T> {
    /// Use intrinsic Taffy row height with one estimate for rows not measured at the current width.
    #[cfg(test)]
    pub fn measured_item_height(
        self,
        estimate: f32,
    ) -> anyhow::Result<VirtualListItems<'a, Row, T>> {
        self.list.measured_item_height(estimate)?;
        Ok(self)
    }

    /// Cache row heights derived from this row's index and value. Keyed sources resolve only
    /// replaced or newly indexed rows; ordinary vector states retain full invalidation.
    ///
    /// The resolver must be pure. Captured external dependencies require `watch_invalidate` or
    /// `invalidate_rows`; changes to another row do not implicitly invalidate this row's height.
    #[cfg(test)]
    pub fn item_height_by(
        self,
        height: impl Fn(usize, &T) -> f32 + 'static,
    ) -> anyhow::Result<VirtualListItems<'a, Row, T>> {
        let items = self.items.clone();
        self.list.item_height_by_rows(move |index| {
            let items = items.get_ref();
            let item = items
                .get(index)
                .ok_or_else(|| anyhow::anyhow!("missing virtual list source row {index}"))?;
            Ok(height(index, item))
        })?;
        Ok(self)
    }

    #[cfg(test)]
    pub fn bind_row(
        self,
        f: impl Fn(&mut BuildContext, usize, &T, &mut Box<Row>) -> gfx_ui::errors::Result<()> + 'static,
    ) -> &'a mut VirtualList<Row> {
        let items = self.items;
        self.list.bind_row_indexed(move |ctx, index, row| {
            let items_ref = items.get_ref();
            let item = items_ref
                .get(index)
                .ok_or_else(|| anyhow::anyhow!("virtual list row index {index} out of bounds"))?;
            f(ctx, index, item, row)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gfx_ui::{
        Color,
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        prelude::px,
        semantics::SemanticRole,
        testing::{semantic_snapshot, with_build_context},
        var::State,
    };

    use super::{
        ItemHeightPolicy, VirtualExtentIndex, VirtualList, resolved_content_height,
        restore_consumed_dirty, semantic_index_offset, take_dirty,
    };
    use crate::devtools::widgets::scroll_area::ScrollArea;

    #[test]
    fn invalidation_raised_during_a_layout_pass_survives_for_the_next_pass() {
        let dirty = Cell::new(true);

        assert!(take_dirty(&dirty));
        dirty.set(true);

        assert!(take_dirty(&dirty));
        assert!(!take_dirty(&dirty));
    }

    #[test]
    fn a_failed_layout_pass_restores_the_invalidation_it_consumed() {
        let dirty = Cell::new(true);
        let consumed = take_dirty(&dirty);

        restore_consumed_dirty(&dirty, consumed);

        assert!(take_dirty(&dirty));
    }

    #[test]
    fn fixed_content_height_observes_a_new_item_count_before_the_next_layout() {
        assert_eq!(
            resolved_content_height(&ItemHeightPolicy::Fixed(20.0), 4, 40.0),
            80.0
        );
        assert_eq!(
            resolved_content_height(&ItemHeightPolicy::Measured { estimate: 20.0 }, 4, 75.0),
            75.0
        );
    }

    #[test]
    fn forwarded_index_scrolling_uses_the_authoritative_extent_index() {
        let extents = VirtualExtentIndex::new(48.0);
        extents
            .rebuild_precomputed(3, |index| Ok([20.0, 35.0, 60.0][index]))
            .unwrap();

        assert_eq!(semantic_index_offset(&extents, 3, 2).unwrap(), 55.0);
        assert_eq!(
            semantic_index_offset(&extents, 2, 2)
                .unwrap_err()
                .to_string(),
            "virtual list index 2 is outside 2 items"
        );
        assert_eq!(
            semantic_index_offset(&extents, 3, 3)
                .unwrap_err()
                .to_string(),
            "virtual list index 3 is outside 3 items"
        );
    }

    #[test]
    fn forwarded_index_scrolling_marks_the_composite_semantic_target() {
        with_build_context(|ctx| {
            let mut scroll = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
            let controller = scroll.controller();
            scroll.content.attach_scroll_area(controller).unwrap();
            let items = State::new(vec![0; 3]);
            scroll.content.items(&items).unwrap();
            let mut target = Rect::build(ctx).unwrap();
            target
                .automation_id("index-owner")
                .width(px(100.0))
                .height(px(100.0))
                .color(Color::WHITE)
                .semantic_role(SemanticRole::Grid);

            scroll
                .content
                .forward_index_scroll_semantics(ctx, target.as_mut())
                .unwrap();

            let snapshot = semantic_snapshot(target.as_mut(), ctx, (100.0, 100.0)).unwrap();
            let scrollable_nodes = snapshot
                .nodes
                .iter()
                .filter(|node| node.index_scrollable)
                .count();
            assert_eq!(scrollable_nodes, 1, "{snapshot:#?}");
            assert_eq!(
                snapshot
                    .unique_node_by_automation_id("index-owner")
                    .unwrap()
                    .item_count,
                Some(3)
            );
            for count in [1, 0, 8] {
                items.set(vec![0; count]);
                let snapshot = semantic_snapshot(target.as_mut(), ctx, (100.0, 100.0)).unwrap();
                assert_eq!(
                    snapshot
                        .unique_node_by_automation_id("index-owner")
                        .unwrap()
                        .item_count,
                    Some(count)
                );
            }
        });
    }
}

#[cfg(test)]
mod construction_tests;
