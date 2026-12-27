//! Virtualized hierarchical rows with retained expansion state.
//!
//! `VirtualTreeView` keeps the tree model and accessibility semantics of [`TreeView`] while
//! delegating viewport projection and row recycling to [`VirtualList`]. Only rows intersecting the
//! owning [`ScrollArea`](crate::devtools::widgets::scroll_area::ScrollArea) are materialized.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::{
    Brush,
    build::{BuildContext, ElementSetup, Widget},
    input::{CursorIcon, ElementState, MouseButton},
    interaction::component_event::ActivationSource,
    layout::StyleExt,
    macros::component,
    message::MessageSender,
    semantics::SemanticRole,
    var::{DerivedCell, State, StateCell, VarArg, WatchHandle},
};

use crate::devtools::widgets::{
    scroll_area::ScrollAreaController, tree_view::flatten::node_by_path, virtual_list::VirtualList,
};

pub use crate::devtools::widgets::tree_view::{TreeNode, TreeRowMeta};

mod controller;
mod interaction;
mod projection;

pub use controller::{VirtualTreeRevealAlignment, VirtualTreeViewController};

use interaction::{
    TreeKeyCommand, activation_index, ensure_index_visible, is_tree_activation_key,
    tree_key_command,
};
use projection::{FlatRows, TreeProjection, TreeSource, bound_node_state};

const DEFAULT_ROW_HEIGHT: f32 = 26.0;

type RowActivation =
    Box<dyn Fn(&MessageSender, &str, ActivationSource) -> anyhow::Result<()> + 'static>;

#[component(initialize: initialize_projection, hierarchy: list)]
/// A hierarchical view backed by a recycled, viewport-sized row pool.
///
/// Wrap this component in a [`ScrollArea`](crate::devtools::widgets::scroll_area::ScrollArea), pass its controller to
/// [`attach_scroll_area`](Self::attach_scroll_area), then bind a `State<Vec<TreeNode<T>>>` through
/// [`items`](Self::items). Branch expansion, semantic tree state, source invalidation, and virtual
/// row identity are owned by this module.
pub struct VirtualTreeView<Row, T>
where
    Row: Widget + StyleExt + 'static,
    T: 'static,
{
    #[default(TreeProjection::new(build_ctx.error_reporter(), DEFAULT_ROW_HEIGHT))]
    projection: Rc<TreeProjection<T>>,
    #[child]
    list: VirtualList<Row>,

    #[default(Rc::new(RefCell::new(None)))]
    row_activation: Rc<RefCell<Option<RowActivation>>>,
    #[default(StateCell::new(false))]
    focused: StateCell<bool>,
    #[default(Rc::new(RefCell::new(None)))]
    scroll: Rc<RefCell<Option<ScrollAreaController>>>,
    #[default(WatchHandle::default())]
    highlight_watch: WatchHandle,
}

pub struct VirtualTreeViewItems<'a, Row, T>
where
    Row: Widget + StyleExt + 'static,
    T: 'static,
{
    tree: &'a mut VirtualTreeView<Row, T>,
}

impl<Row, T> VirtualTreeView<Row, T>
where
    Row: Widget + StyleExt + 'static,
    T: 'static,
{
    fn initialize_projection(&mut self, ctx: &mut BuildContext) -> anyhow::Result<()> {
        let projection = Rc::downgrade(&self.projection);
        ctx.on_unmount(self.id(), move |_| {
            if let Some(projection) = projection.upgrade() {
                projection.retire();
            }
            Ok(())
        })
    }

    /// Attach the viewport and scroll offsets that drive virtual row projection.
    pub fn attach_scroll_area(
        &mut self,
        controller: ScrollAreaController,
    ) -> anyhow::Result<&mut Self> {
        self.list.attach_scroll_area(controller.clone())?;
        self.scroll.replace(Some(controller));
        Ok(self)
    }

    /// Return a cloneable controller for revealing nodes selected outside the tree.
    ///
    /// Call this after attaching the owning [`ScrollArea`](crate::devtools::widgets::scroll_area::ScrollArea) and
    /// after its viewport has completed an initial layout.
    pub fn controller(&self) -> VirtualTreeViewController<T> {
        VirtualTreeViewController::new(
            &self.projection,
            Rc::clone(&self.scroll),
            self.list.requested_scroll_offset(),
        )
    }

    /// Set the fixed logical height of every tree row.
    pub fn row_height(&mut self, height: f32) -> anyhow::Result<&mut Self> {
        self.projection.set_row_height(height)?;
        self.list.item_height(height)?;
        self.list.invalidate_rows();
        Ok(self)
    }

    /// Set or reactively bind the tree surface without exposing its virtual-list implementation.
    pub fn surface_color<'a>(&mut self, color: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        self.list.bg.color(color);
        self
    }

    /// Initialize each pooled row once. Row instances are rebound as the viewport moves.
    pub fn mount_row(
        &mut self,
        mount: impl Fn(&mut BuildContext, &mut Box<Row>) -> gfx_ui::errors::Result<()> + 'static,
    ) -> &mut Self {
        let flat_rows = self.projection.flat_rows.clone();
        let items_source = Rc::clone(&self.projection.items_source);
        let row_activation = Rc::clone(&self.row_activation);
        let highlighted = self.projection.highlighted.clone();
        let focus_root = self.list.id();
        let projection = self.projection.clone();
        self.list.mount_bound_row(move |ctx, binding, row| {
            mount(ctx, row)?;
            row.root_mut()
                .semantic_role(SemanticRole::TreeItem)
                .cursor_icon(CursorIcon::Pointer);

            let pressed_index = Rc::new(Cell::new(None));
            let press_binding = binding.clone();
            let pressed = Rc::clone(&pressed_index);
            let press_highlighted = highlighted.clone();
            let press_projection = projection.clone();
            row.on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
                press_projection.errors.check()?;
                let index = press_binding.index();
                pressed.set(index);
                press_highlighted.set_if_changed(index);
                event_ctx.request_focus(focus_root);
                Ok(())
            });

            let activate_binding = binding.clone();
            let flat_rows = flat_rows.clone();
            let items_source = Rc::clone(&items_source);
            let row_activation = Rc::clone(&row_activation);
            let activate_highlighted = highlighted.clone();
            let activate_projection = projection.clone();
            row.on_activated_preserving_focus(ctx, move |event_ctx| {
                activate_projection.errors.check()?;
                let current = activate_binding.index();
                let index = activation_index(event_ctx.event.source, pressed_index.get(), current);
                pressed_index.set(None);
                if let Some(index) = index {
                    activate_highlighted.set_if_changed(Some(index));
                    activate_node(
                        event_ctx.sender(),
                        event_ctx.event.source,
                        index,
                        &flat_rows,
                        &items_source,
                        &row_activation,
                    )?;
                }
                Ok(())
            });
            Ok(())
        });
        self
    }

    /// Handle row activation before the built-in branch toggle runs.
    pub fn on_row_activated(
        &mut self,
        callback: impl Fn(&MessageSender, &str, ActivationSource) -> anyhow::Result<()> + 'static,
    ) -> &mut Self {
        self.row_activation.replace(Some(Box::new(callback)));
        self
    }

    /// Rebind visible rows when a small copyable presentation state changes.
    pub fn watch_invalidate<V: Copy + 'static>(
        &mut self,
        source: &DerivedCell<V>,
    ) -> anyhow::Result<&mut Self> {
        self.list.watch_invalidate(source)?;
        Ok(self)
    }

    /// Bind the retained hierarchical source. IDs must be unique across the complete tree.
    ///
    /// Invalid initial IDs return an error. Later failures stop frame preparation until a valid
    /// source recovers; retained accepted rows are never painted as a successful replacement.
    pub fn items<'a>(
        &'a mut self,
        items: &State<Vec<TreeNode<T>>>,
    ) -> anyhow::Result<VirtualTreeViewItems<'a, Row, T>> {
        self.projection.bind_source(items)?;
        self.list.bind_items(&self.projection.flat_rows)?;
        Ok(VirtualTreeViewItems { tree: self })
    }
}

impl<'a, Row, T> VirtualTreeViewItems<'a, Row, T>
where
    Row: Widget + StyleExt + 'static,
    T: 'static,
{
    /// Bind one logical node and its current flattened metadata into a pooled row.
    pub fn bind_row(
        self,
        bind: impl Fn(
            &mut BuildContext,
            usize,
            &TreeNode<T>,
            &TreeRowMeta,
            &mut Box<Row>,
        ) -> gfx_ui::errors::Result<()>
        + 'static,
    ) -> &'a mut VirtualTreeView<Row, T> {
        let items_source = Rc::clone(&self.tree.projection.items_source);
        let row_height = Rc::clone(&self.tree.projection.row_height);
        let projection = self.tree.projection.clone();
        self.tree.list.bind_row_indexed(move |ctx, index, row| {
            projection.errors.check()?;
            let rows = projection.flat_rows.get_ref();
            let flat = rows
                .get(index)
                .ok_or_else(|| anyhow::anyhow!("missing virtual tree row {index}"))?;
            let items = items_source
                .borrow()
                .clone()
                .ok_or_else(|| anyhow::anyhow!("VirtualTreeView has no item source"))?;
            let items = items.get_ref();
            let node = node_by_path(items.as_slice(), &flat.path)
                .ok_or_else(|| anyhow::anyhow!("virtual tree row {index} has a stale node path"))?;
            let semantics = row.semantics_handle();
            if node.is_branch() {
                semantics.set_expanded(&node.expanded);
                semantics.set_expansion_action(true);
            } else {
                semantics.clear_expanded();
            }
            let mut meta = flat.meta.clone();
            meta.top = index as f32 * row_height.get();
            meta.row_height = row_height.get();
            bind(ctx, index, node, &meta, row)
        });
        self.tree
    }
}

impl<Row, T> ElementSetup for VirtualTreeView<Row, T>
where
    Row: Widget + StyleExt + 'static,
    T: 'static,
{
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = ();

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.list.bg.semantic_role(SemanticRole::Tree);
        self.list.item_height(self.projection.row_height.get())?;
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: (),
    ) -> gfx_ui::errors::Result<()> {
        self.list.setup_events(ctx, ())?;
        let redraw = self.list.bg.get_base().get_redraw_signal();
        self.highlight_watch = self.projection.highlighted.watch(move |_| redraw.set(true));
        self.list
            .bg
            .semantic_active_descendant(self.list.active_row_target(
                &self.focused,
                &self.projection.highlighted,
                None,
                Rc::new(|_| true),
            ));

        let focus_root = self.list.id();
        self.list
            .bg
            .on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
                event_ctx.request_focus(focus_root);
                Ok(())
            });

        let focused = self.focused.clone();
        let highlighted = self.projection.highlighted.clone();
        let flat_rows = self.projection.flat_rows.clone();
        let projection = self.projection.clone();
        self.list.bg.on_focused(ctx, move |_| {
            projection.errors.check()?;
            focused.set_if_changed(true);
            if highlighted.get_val().is_none() && !flat_rows.get_ref().is_empty() {
                highlighted.set(Some(0));
            }
            Ok(())
        });
        let focused = self.focused.clone();
        self.list.bg.on_blurred(ctx, move |_| {
            focused.set_if_changed(false);
            Ok(())
        });

        let highlighted = self.projection.highlighted.clone();
        let flat_rows = self.projection.flat_rows.clone();
        let items_source = Rc::clone(&self.projection.items_source);
        let scroll = Rc::clone(&self.scroll);
        let row_height = Rc::clone(&self.projection.row_height);
        let row_activation = Rc::clone(&self.row_activation);
        let projection = self.projection.clone();
        self.list
            .bg
            .on_keyboard_input(ctx, move |event_ctx, modifiers| {
                if event_ctx.event.state != ElementState::Pressed {
                    return Ok(());
                }
                projection.errors.check()?;
                let items = items_source.borrow().clone();
                let Some(items) = items else {
                    return Ok(());
                };
                if is_tree_activation_key(&event_ctx.event, modifiers) {
                    if let Some(index) = highlighted.get_val() {
                        activate_node(
                            event_ctx.sender(),
                            ActivationSource::Keyboard,
                            index,
                            &flat_rows,
                            &items_source,
                            &row_activation,
                        )?;
                        event_ctx.request_redraw();
                    }
                    return Ok(());
                }
                if !modifiers.is_empty() {
                    return Ok(());
                }
                let command = tree_key_command(
                    &event_ctx.event.logical_key,
                    highlighted.get_val(),
                    flat_rows.get_ref().as_slice(),
                    items.get_ref().as_slice(),
                );
                // Expansion publishes the projection synchronously. Holding either projection
                // borrow across this match caused keyboard collapse/Enter to panic (root fix).
                match command {
                    Some(TreeKeyCommand::Move(index)) => {
                        highlighted.set_if_changed(Some(index));
                        if let Some(scroll) = scroll.borrow().as_ref() {
                            ensure_index_visible(scroll, index, row_height.get())?;
                        }
                        event_ctx.request_redraw();
                    }
                    Some(TreeKeyCommand::SetExpanded(expanded, value)) => {
                        expanded.set_if_changed(value);
                        event_ctx.request_redraw();
                    }
                    None => {}
                }
                Ok(())
            });
        Ok(())
    }
}

fn activate_node<T: 'static>(
    sender: &MessageSender,
    source: ActivationSource,
    index: usize,
    flat_rows: &FlatRows,
    items_source: &TreeSource<T>,
    row_activation: &Rc<RefCell<Option<RowActivation>>>,
) -> anyhow::Result<()> {
    let Some((node_id, is_branch, expanded)) =
        bound_node_state(Some(index), flat_rows, items_source)
    else {
        return Ok(());
    };
    if let Some(callback) = row_activation.borrow().as_ref() {
        callback(sender, &node_id, source)?;
    }
    if is_branch {
        expanded.set(!expanded.get_val());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
