//! Opt-in, weak reads of committed native geometry; glyph/layout ownership stays at the source.
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    layout::{LayoutTree, LayoutTreeScope, StyleExt, visibility::Visibility},
    utils::flags::common::CommonFlag,
};
use peniko::kurbo::{Affine, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
mod layout;
pub(crate) use layout::LayoutReader;
pub(crate) use layout::measure_layout;
/// Local border/padding boxes and their complete, unfitted native world transform.
/// A snapshot describes the last committed source scene, before ancestor clipping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementGeometry {
    pub transform: Affine,
    pub border_box: Rect,
    pub padding_box: Rect,
    pub clips_children: bool,
}
/// Window-local geometry reader. It never retains the widget or allocates a reactive watcher.
#[derive(Clone)]
pub struct GeometryHandle(Weak<GeometrySource>);
impl PartialEq for GeometryHandle {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for GeometryHandle {}
impl std::fmt::Debug for GeometryHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("GeometryHandle")
            .field(&self.0.as_ptr())
            .finish()
    }
}
pub(super) struct GeometrySource {
    owner: ElementId,
    scope: LayoutTreeScope,
    alive: Cell<bool>,
    snapshot: Cell<Option<ElementGeometry>>,
    visibility: RefCell<Visibility>,
    dirty: Rc<Cell<CommonFlag>>,
    layout: RefCell<Option<crate::var::StateCell<Option<layout::LayoutGeometry>>>>,
}
impl GeometrySource {
    pub(super) fn invalidate(&self) {
        self.snapshot.set(None);
    }
}
impl GeometryHandle {
    /// Read committed geometry from the owning layout tree. Pending local geometry, pending
    /// ancestor layout, hidden/retired sources and singular transforms return None. A foreign
    /// live tree is an error, even when its numeric IDs coincide. No layout or shaping is run.
    pub fn snapshot(&self, tree: &LayoutTree) -> anyhow::Result<Option<ElementGeometry>> {
        let Some(source) = self.0.upgrade().filter(|source| source.alive.get()) else {
            return Ok(None);
        };
        anyhow::ensure!(
            source.scope == *tree.scope(),
            "Geometry reader belongs to another window"
        );
        if !source.visibility.borrow().is_visible()
            || source
                .dirty
                .get()
                .contains(CommonFlag::LAYOUT_DIRTY | CommonFlag::POSITION_DIRTY)
            || !tree.has_node(source.owner)
        {
            return Ok(None);
        }
        if tree
            .node(source.owner)?
            .ancestors()
            .any(|node| node.is_dirty() || !node.is_visible())
        {
            return Ok(None);
        }
        Ok(source.snapshot.get())
    }
}
struct Retirement(Weak<GeometrySource>);
impl Drop for Retirement {
    fn drop(&mut self) {
        if let Some(source) = self.0.upgrade() {
            source.alive.set(false);
            source.snapshot.set(None);
            source.publish_layout(None);
        }
    }
}
pub(crate) fn register<W: Widget + StyleExt + ?Sized>(
    widget: &mut W,
    ctx: &mut BuildContext,
) -> anyhow::Result<GeometryHandle> {
    anyhow::ensure!(
        Rc::ptr_eq(&widget.get_base().get_redraw_signal(), ctx.redraw_signal),
        "Geometry source belongs to another window"
    );
    let owner = widget.id();
    ctx.validate_owner(owner)?;
    if let Some(source) = &widget.get_base().geometry {
        anyhow::ensure!(source.alive.get(), "Geometry source has retired");
        return Ok(GeometryHandle(Rc::downgrade(source)));
    }
    let source = Rc::new(GeometrySource {
        owner,
        scope: ctx.tree.scope().clone(),
        alive: Cell::new(true),
        snapshot: Cell::new(None),
        visibility: RefCell::new(widget.get_visible()),
        dirty: widget.get_base().get_common_dirty(),
        layout: RefCell::default(),
    });
    let retirement = Retirement(Rc::downgrade(&source));
    ctx.on_unmount(owner, move |_| {
        drop(retirement);
        Ok(())
    })?;
    let handle = GeometryHandle(Rc::downgrade(&source));
    widget.get_base_mut().geometry = Some(source);
    // UNINITIALIZED is a paint-cache flag, not a geometry barrier. A late reader can observe
    // a completed semantic-only layout without forcing paint or an extra frame.
    if ctx.scene.flags.contains_key(&owner) {
        publish(widget, ctx.tree)?;
    }
    widget.get_base().request_redraw();
    Ok(handle)
}
pub(crate) fn refresh_visibility<W: Widget + StyleExt + ?Sized>(widget: &W) {
    if let Some(source) = &widget.get_base().geometry {
        *source.visibility.borrow_mut() = widget.get_visible();
        if !widget.is_visible() {
            source.publish_layout(None);
        }
    }
}
pub(crate) fn publish<W: Widget + StyleExt + ?Sized>(
    widget: &W,
    tree: &LayoutTree,
) -> anyhow::Result<()> {
    let base = widget.get_base();
    let Some(source) = &base.geometry else {
        return Ok(());
    };
    let observes_layout = source.layout.borrow().is_some();
    if observes_layout {
        source.publish_layout(source.measure_layout(tree)?);
    }
    source.snapshot.set(if widget.is_visible() {
        geometry_from_base(base, tree.layout(widget.id())?.border)
    } else {
        None
    });
    Ok(())
}

pub(crate) fn geometry_from_base(
    base: &super::base::ElementBase,
    border: taffy::Rect<f32>,
) -> Option<ElementGeometry> {
    base.inverse_world_transform()?;
    let (width, height) = base.get_size();
    Some(ElementGeometry {
        transform: base.world_transform(),
        border_box: Rect::new(0., 0., width.into(), height.into()),
        padding_box: Rect::new(
            border.left.into(),
            border.top.into(),
            (width - border.right).max(border.left).into(),
            (height - border.bottom).max(border.top).into(),
        ),
        clips_children: base.clips_children(),
    })
}
