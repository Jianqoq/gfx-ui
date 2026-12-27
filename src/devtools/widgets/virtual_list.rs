//! Fixed-height row pool for the inspector tree. The owning ScrollArea supplies the viewport.
//! Layout and accessibility both use the last committed row geometry.

use std::{cell::Cell, rc::Rc};

use gfx_ui::{
    build::{BuildContext, Widget},
    elements::Rect,
    ids::ElementId,
    layout::{Style, StyleExt},
    lib::peniko::kurbo::Affine,
    prelude::absolute,
    semantics::SemanticTarget,
    var::{DerivedCell, ListModel, RowToken, StateCell},
};

use crate::devtools::widgets::scroll_area::{ScrollAnchor, ScrollAreaController};

const DEFAULT_ITEM_HEIGHT: f32 = 32.0;
mod binding;
mod extent;
mod row_binding;
mod widget;

#[cfg(test)]
mod construction_tests;
#[cfg(test)]
mod incremental_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod stabilization_tests;

use binding::{ItemsWatch, ListBinding};
use extent::RowExtents;
pub use row_binding::VirtualListRowBinding;
use row_binding::bind_row_identity;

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
    scroll_extent: Box<Rect>,
    scroll: Option<ScrollAreaController>,
    active_row_count: usize,
    layout_visible: bool,
    prepared_range: (usize, usize),
    prepared_width: Option<f32>,

    item_count: Rc<Cell<usize>>,
    items_dirty: Rc<Cell<bool>>,
    force_bind: Rc<Cell<bool>>,
    item_token: Option<Rc<dyn Fn(usize) -> Option<RowToken>>>,
    rows_dirty: Cell<bool>,

    item_height: f32,
    extents: Rc<Cell<RowExtents>>,
    binding: Rc<ListBinding>,
    pending_scroll_offset: Option<f32>,
    // Programmatic logical navigation wins over source-change anchoring in the same layout pass.
    // Otherwise expanding a tree restores the old leading row after its target asks to scroll.
    requested_scroll_offset: Rc<Cell<Option<f32>>>,
    #[widget_trace]
    slots: Vec<PoolSlot<Row>>,
    reset_pool: bool,
    interaction_transform: Option<StateCell<Affine>>,
    mount_row: Option<RowMount<Row>>,
    bind_row: Option<RowBinder<Row>>,
    index_scroll_installed: bool,
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    fn item_count(&self) -> usize {
        self.item_count.get()
    }

    pub fn item_height(&mut self, height: f32) -> anyhow::Result<&mut Self> {
        anyhow::ensure!(
            height.is_finite() && height >= 1.0,
            "VirtualList item height must be finite and at least one logical pixel, got {height}"
        );
        self.binding.ensure_live()?;
        self.item_height = height;
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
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
        // restores its logical scroll anchor when the row height changes.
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
        self.force_bind.set(true);
        self.rows_dirty.set(true);
        self.items_dirty.set(true);
        self.bg.get_base().request_redraw();
        self
    }

    /// Rebind resident rows when external presentation inputs change.
    pub fn invalidate_rows(&mut self) -> &mut Self {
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
        let redraw_signal = self.bg.get_base().get_redraw_signal();
        self.binding
            .invalidation
            .borrow_mut()
            .push(source.watch(move |_| {
                if !owner.upgrade().is_some_and(|owner| owner.is_live()) {
                    return;
                }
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

    pub(crate) fn requested_scroll_offset(&self) -> Rc<Cell<Option<f32>>> {
        Rc::clone(&self.requested_scroll_offset)
    }
}
