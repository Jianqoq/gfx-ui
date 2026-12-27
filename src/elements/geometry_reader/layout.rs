//! Transform-free layout measurements for native scroll intersections.
use super::*;
use crate::var::{StateCell, WatchHandle};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayoutGeometry {
    pub root: ElementId,
    pub bounds: Rect,
}

#[derive(Clone)]
pub(crate) struct LayoutReader {
    source: Weak<GeometrySource>,
    signal: StateCell<Option<LayoutGeometry>>,
}
impl GeometryHandle {
    pub(crate) fn layout_reader(&self, tree: &LayoutTree) -> anyhow::Result<LayoutReader> {
        let source = self
            .0
            .upgrade()
            .filter(|source| source.alive.get())
            .ok_or_else(|| anyhow::anyhow!("scroll geometry source was removed"))?;
        anyhow::ensure!(
            source.scope == *tree.scope(),
            "scroll geometry belongs to another window"
        );
        let existing = source.layout.borrow().clone();
        let signal = if let Some(signal) = existing {
            signal
        } else {
            let signal = StateCell::new(source.measure_layout(tree)?);
            *source.layout.borrow_mut() = Some(signal.clone());
            signal
        };
        Ok(LayoutReader {
            source: Rc::downgrade(&source),
            signal,
        })
    }
}
impl LayoutReader {
    pub fn get(&self) -> Option<LayoutGeometry> {
        let source = self.source.upgrade().filter(|source| source.alive.get())?;
        if !source.visibility.borrow().is_visible() {
            source.publish_layout(None);
            return None;
        }
        self.signal.get_val()
    }
    pub fn watch(&self, callback: impl Fn(bool) + 'static) -> WatchHandle {
        let source = self.source.clone();
        self.signal
            .watch(move |_| callback(source.upgrade().is_some_and(|source| source.alive.get())))
    }
}
impl Drop for GeometrySource {
    fn drop(&mut self) {
        self.publish_layout(None);
    }
}
impl GeometrySource {
    pub(super) fn publish_layout(&self, value: Option<LayoutGeometry>) {
        let signal = self.layout.borrow().clone();
        if let Some(signal) = signal {
            signal.set_if_changed(value);
        }
    }
    pub(super) fn measure_layout(
        &self,
        tree: &LayoutTree,
    ) -> anyhow::Result<Option<LayoutGeometry>> {
        if !self.alive.get()
            || !self.visibility.borrow().is_visible()
            || self.dirty.get().contains(CommonFlag::LAYOUT_DIRTY)
        {
            return Ok(None);
        }
        measure_layout(tree, self.owner)
    }
}

/// One transform-free native layout basis shared by scroll and layout projection adapters.
pub(crate) fn measure_layout(
    tree: &LayoutTree,
    owner: ElementId,
) -> anyhow::Result<Option<LayoutGeometry>> {
    let node = tree.node(owner)?;
    let (width, height) = node.size();
    let (mut x, mut y) = (0.0, 0.0);
    let mut root = owner;
    for ancestor in node.ancestors() {
        if ancestor.is_dirty() || !ancestor.is_visible() {
            return Ok(None);
        }
        let location = ancestor.location_in_parent();
        x += f64::from(location.x);
        y += f64::from(location.y);
        root = ancestor.id();
        if tree.is_window_layout_root(root) {
            break;
        }
    }
    Ok(Some(LayoutGeometry {
        root,
        bounds: Rect::new(x, y, x + f64::from(width), y + f64::from(height)),
    }))
}
