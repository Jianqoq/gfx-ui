//! Data subscriptions and pooled identities belong to the node, not its installed input events.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::var::WatchHandle;

use super::BoundRow;

pub(super) struct ListBinding {
    live: Cell<bool>,
    pub(super) items: RefCell<Option<ItemsWatch>>,
    pub(super) invalidation: RefCell<Vec<WatchHandle>>,
    pub(super) rows: Rc<RefCell<Vec<BoundRow>>>,
}

impl ListBinding {
    pub(super) fn new() -> Self {
        Self {
            live: Cell::new(true),
            items: RefCell::new(None),
            invalidation: RefCell::new(Vec::new()),
            rows: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(super) fn is_live(&self) -> bool {
        self.live.get()
    }

    pub(super) fn ensure_live(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.is_live(), "VirtualList node has been removed");
        Ok(())
    }

    pub(super) fn retire(&self) {
        if !self.live.replace(false) {
            return;
        }
        // Ordinary notification snapshots may outlive their handles. Every callback also checks
        // this owner, so removal cancels already queued work without changing watcher semantics.
        drop(self.items.take());
        drop(self.invalidation.take());
        let rows = self.rows.take();
        for row in rows {
            row.binding.retire();
        }
    }
}

pub(super) struct ItemsWatch {
    pub(super) active: Rc<Cell<bool>>,
    pub(super) _watch: WatchHandle,
}

impl Drop for ItemsWatch {
    fn drop(&mut self) {
        self.active.set(false);
    }
}

impl<Row: gfx_ui::build::Widget + gfx_ui::layout::StyleExt> Drop for super::VirtualList<Row> {
    fn drop(&mut self) {
        self.binding.retire();
    }
}
