use super::{
    DevtoolsOverrideError, DevtoolsSelection, DevtoolsSession, DevtoolsTraceKey,
    layout_snapshot::computed_style,
    session::StyleOverrideEntry,
    style_traversal::{DevtoolsStyleTraversal, refresh_style_snapshot},
    tree::{cached_tree_lookup, describe_tree, selection_in_tree},
};
use crate::{
    build::{Widget, WidgetTraceCollect},
    core::RenderCtx,
    hit_test::result::BoxHitTestResult,
    ids::ElementId,
    layout::LayoutTree,
    rendering::backend::{PaintColor, Radius, kurbo::Rect},
    var::State,
    window::platform_window::{PlatformWindow, PlatformWindowId},
};
use fxhash::FxHashMap;
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Clone, Copy)]
pub(super) enum OverlayKind {
    Hovered,
    Selected,
}

#[derive(Clone, Copy)]
pub(super) struct Overlay {
    pub(super) bounds: [f32; 4],
    pub(super) kind: OverlayKind,
}

/// Per-window adapter owned by `UI` while a devtools session is attached.
pub(crate) struct DevtoolsTargetState {
    pub(super) session: DevtoolsSession,
    pub(super) window_id: PlatformWindowId,
    pub(super) consumed_primary_press: bool,
    pub(super) tree_generation: Option<u64>,
    pub(super) trace_structure: Option<u64>,
    pub(super) style_override_work: Vec<(DevtoolsTraceKey, Rc<StyleOverrideEntry>)>,
}

impl DevtoolsTargetState {
    pub(crate) fn new(
        session: DevtoolsSession,
        window: &Arc<PlatformWindow>,
        redraw_signal: &Rc<Cell<bool>>,
    ) -> Self {
        session.register_target(window, redraw_signal);
        Self {
            session,
            window_id: window.id(),
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        }
    }

    pub(crate) fn pointer_moved<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &W,
        tree: &LayoutTree,
        portal_owners_present: bool,
        position: (f32, f32),
    ) -> crate::errors::Result<bool> {
        if !self.session.is_inspecting() {
            return Ok(false);
        }
        let target = hit_target(root, portal_owners_present, position)?;
        let structure_generation = tree.structure_generation();
        // Widget traces allocate paths and computed-style snapshots for the complete hierarchy.
        // Reuse the last structural snapshot while the LayoutTree generation is unchanged. Any
        // add/remove/reparent/reorder advances that generation, so a pointer that remains over the
        // same known element still refreshes the complete hierarchy after a topology mutation.
        // Geometry stays on the frame-owned refresh path below.
        let cache = {
            let current_tree = self.session.inner.tree.get_ref();
            cached_tree_lookup(
                current_tree.as_ref(),
                self.window_id,
                target,
                self.tree_generation == Some(structure_generation),
            )
        };
        let current = self.session.inner.hovered.get_ref().clone();
        if !cache.needs_rebuild
            && current.as_ref().map(|selection| selection.element_id) == target
            && current
                .as_ref()
                .is_none_or(|selection| selection.window_id == self.window_id)
        {
            return Ok(true);
        }
        let selection = if cache.needs_rebuild {
            let snapshot = describe_tree(root, tree, self.window_id)?;
            let selection = target.and_then(|target| selection_in_tree(&snapshot, target));
            self.session.set_tree(snapshot);
            self.tree_generation = Some(structure_generation);
            self.trace_structure = Some(root.widget_trace_structure());
            selection
        } else {
            cache.selection
        };
        if self.session.set_hovered(selection) {
            self.session.wake_target(self.window_id);
        }
        Ok(true)
    }

    pub(crate) fn primary_pressed<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &W,
        tree: &LayoutTree,
        portal_owners_present: bool,
        position: (f32, f32),
    ) -> crate::errors::Result<bool> {
        if !self.begin_primary_press() {
            return Ok(false);
        }
        let target = hit_target(root, portal_owners_present, position)?;
        let hovered = self.session.inner.hovered.get_ref().clone();
        let selection = match (target, hovered) {
            (Some(target), Some(selection))
                if self.tree_generation == Some(tree.structure_generation())
                    && selection.window_id == self.window_id
                    && selection.element_id == target =>
            {
                Some(selection)
            }
            (Some(target), _) => self.resolve_selection(root, tree, Some(target))?,
            (None, _) => None,
        };
        if let Some(selection) = selection {
            self.session.select(selection);
        }
        Ok(true)
    }

    fn resolve_selection<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &W,
        tree: &LayoutTree,
        target: Option<ElementId>,
    ) -> crate::errors::Result<Option<DevtoolsSelection>> {
        let structure_generation = tree.structure_generation();
        let cache = {
            let current_tree = self.session.inner.tree.get_ref();
            cached_tree_lookup(
                current_tree.as_ref(),
                self.window_id,
                target,
                self.tree_generation == Some(structure_generation),
            )
        };
        if !cache.needs_rebuild {
            return Ok(cache.selection);
        }
        let snapshot = describe_tree(root, tree, self.window_id)?;
        let selection = target.and_then(|target| selection_in_tree(&snapshot, target));
        self.session.set_tree(snapshot);
        self.tree_generation = Some(structure_generation);
        self.trace_structure = Some(root.widget_trace_structure());
        Ok(selection)
    }

    pub(crate) fn begin_primary_press(&mut self) -> bool {
        self.consumed_primary_press = self.session.is_inspecting();
        self.consumed_primary_press
    }

    pub(crate) fn primary_released(&mut self) -> bool {
        std::mem::take(&mut self.consumed_primary_press)
    }

    pub(crate) fn cancel_primary_press(&mut self) {
        self.consumed_primary_press = false;
    }

    #[cfg(test)]
    pub(crate) fn for_pointer_routing_test(
        session: DevtoolsSession,
        window_id: PlatformWindowId,
        consumed_primary_press: bool,
    ) -> Self {
        Self {
            session,
            window_id,
            consumed_primary_press,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        }
    }

    pub(crate) fn restore_authored_layout(
        &mut self,
        tree: &mut LayoutTree,
    ) -> crate::errors::Result<()> {
        let entries = self.session.inner.overrides.borrow();
        for ((window_id, id), entry) in entries.iter() {
            if *window_id == self.window_id
                && tree.has_node(*id)
                && let Some(style) = entry.authored_style.as_ref()
                && tree.taffy_style(*id)? != style
            {
                tree.set_taffy_style(*id, style.clone())?;
            }
        }
        Ok(())
    }

    /// Remove the transient runtime layer before this target is detached.
    ///
    /// This is the cold transition cost that keeps closed Devtools out of steady-state layout,
    /// widget traversal, and rendering work. Restoration is failure-total: primitive cleanup is
    /// still attempted when a layout node reports an error.
    pub(crate) fn detach<W: Widget + WidgetTraceCollect>(
        mut self,
        root: &mut W,
        tree: &mut LayoutTree,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.restore_authored_layout(tree));
        errors.record(self.clear_style_overrides(root));
        errors.finish()
    }

    fn snapshot_style_overrides(&mut self) {
        self.style_override_work.clear();
        self.style_override_work.extend(
            self.session
                .inner
                .style_overrides
                .borrow()
                .iter()
                .filter(|(key, _)| key.element.window_id == self.window_id)
                .map(|(key, entry)| (*key, Rc::clone(entry))),
        );
    }

    fn clear_style_overrides<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &mut W,
    ) -> crate::errors::Result<()> {
        self.snapshot_style_overrides();
        let mut errors = crate::errors::TeardownErrors::default();
        for (key, _) in self.style_override_work.drain(..) {
            let mut traversal = DevtoolsStyleTraversal::clear(key);
            root.visit_widget_trace_mut(&mut traversal);
            if let Some(result) = traversal.finish() {
                errors.record(result.map_err(anyhow::Error::from));
            }
        }
        errors.finish()
    }

    pub(crate) fn apply_layout_overrides(
        &mut self,
        tree: &mut LayoutTree,
    ) -> crate::errors::Result<()> {
        let mut entries = self.session.inner.overrides.borrow_mut();
        // A removal batch is consumed by the renderer. Only the live-node set can decide whether
        // an override still has an owner after that batch has been drained.
        entries.retain(|(window_id, id), entry| {
            *window_id != self.window_id || (tree.has_node(*id) && !entry.restore_pending)
        });
        for ((window_id, id), entry) in entries.iter_mut() {
            if *window_id != self.window_id {
                continue;
            }
            // Capture the latest authored style after reactive updates, so clearing an edit
            // reveals the current application value rather than the initial edited snapshot.
            let authored = tree.taffy_style(*id)?;
            let mut style = authored.clone();
            entry.values.apply(&mut style);
            entry.authored_style = Some(authored.clone());
            if &style != authored {
                tree.set_taffy_style(*id, style)?;
            }
        }
        Ok(())
    }

    pub(crate) fn apply_style_overrides<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &mut W,
    ) -> crate::errors::Result<()> {
        // Widget adapters are user code. Own a snapshot while invoking them so reentrant edits
        // create next-frame work, without borrowing the session map or retiring those new edits.
        self.snapshot_style_overrides();
        for (key, entry) in self.style_override_work.drain(..) {
            let mut traversal =
                DevtoolsStyleTraversal::sync(key, &entry.values, entry.clear_pending);
            root.visit_widget_trace_mut(&mut traversal);
            let result = traversal.finish();
            let stale_schema = matches!(
                result,
                Some(Err(DevtoolsOverrideError::UnsupportedProperty))
            );
            if let Some(Err(error)) = result
                && error != DevtoolsOverrideError::UnsupportedProperty
            {
                return Err(anyhow::Error::from(error).into());
            }
            if stale_schema {
                let mut traversal = DevtoolsStyleTraversal::clear(key);
                root.visit_widget_trace_mut(&mut traversal);
            }
            let mut entries = self.session.inner.style_overrides.borrow_mut();
            if let std::collections::hash_map::Entry::Occupied(mut current) = entries.entry(key)
                && Rc::ptr_eq(current.get(), &entry)
            {
                if stale_schema || result.is_none() || entry.values.is_empty() {
                    current.remove();
                } else if entry.clear_pending {
                    Rc::make_mut(current.get_mut()).clear_pending = false;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn refresh_inspection_geometry(
        &mut self,
        tree: &LayoutTree,
        global_pos: &FxHashMap<ElementId, (f32, f32)>,
    ) -> crate::errors::Result<()> {
        if !self.session.is_inspecting() {
            return Ok(());
        }
        refresh_geometry(
            &self.session.inner.selected,
            self.window_id,
            tree,
            global_pos,
        )?;
        refresh_geometry(
            &self.session.inner.hovered,
            self.window_id,
            tree,
            global_pos,
        )
    }

    pub(crate) fn refresh_inspection_tree<W: Widget + WidgetTraceCollect>(
        &mut self,
        root: &mut W,
        tree: &LayoutTree,
    ) -> crate::errors::Result<()> {
        if !self.session.is_inspecting() {
            return Ok(());
        }
        let refreshed_styles = [
            refresh_style_snapshot(&self.session.inner.selected, self.window_id, root),
            refresh_style_snapshot(&self.session.inner.hovered, self.window_id, root),
        ];
        self.session.refresh_cached_styles(&refreshed_styles);
        let current_tree = self.session.inner.tree.get_ref();
        let projects_this_window = current_tree
            .as_ref()
            .is_some_and(|snapshot| snapshot.window_id == self.window_id);
        if current_tree.is_some() && !projects_this_window {
            return Ok(());
        }
        let structure_generation = tree.structure_generation();
        let trace_structure = root.widget_trace_structure();
        let layout_structure_is_current = self.tree_generation == Some(structure_generation);
        let visibility_is_current =
            match current_tree.as_ref() {
                Some(snapshot) if layout_structure_is_current => snapshot
                    .elements
                    .iter()
                    .try_fold(true, |unchanged, element| {
                        Ok::<_, anyhow::Error>(
                            unchanged
                                && element.hidden
                                    == !tree.get_visible(element.selection.element_id)?,
                        )
                    })?,
                _ => false,
            };
        if projects_this_window
            && layout_structure_is_current
            && self.trace_structure == Some(trace_structure)
            && visibility_is_current
        {
            return Ok(());
        }
        drop(current_tree);

        self.session
            .set_tree(describe_tree(root, tree, self.window_id)?);
        self.tree_generation = Some(structure_generation);
        self.trace_structure = Some(trace_structure);
        Ok(())
    }

    pub(crate) fn paint_overlay(&self, ctx: &mut RenderCtx<'_>) -> Option<Rect> {
        let mut painted: Option<Rect> = None;
        for overlay in self.session.overlays_for(self.window_id) {
            let [x, y, width, height] = overlay.bounds;
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !height.is_finite()
                || width <= 0.0
                || height <= 0.0
            {
                continue;
            }
            let bounds = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + width),
                f64::from(y + height),
            );
            let (fill, stroke) = match overlay.kind {
                OverlayKind::Hovered => (
                    PaintColor::from_rgba8(37, 104, 245, 20),
                    PaintColor::from_rgba8(37, 104, 245, 190),
                ),
                OverlayKind::Selected => (
                    PaintColor::from_rgba8(37, 104, 245, 36),
                    PaintColor::from_rgba8(37, 104, 245, 245),
                ),
            };
            ctx.target_canvas.push_rect(bounds, Radius::all(2.0), fill);
            paint_border(ctx, bounds, stroke);
            let damage = bounds.inflate(2.0, 2.0);
            painted = Some(painted.map_or(damage, |current| current.union(damage)));
        }
        painted
    }
}

impl Drop for DevtoolsTargetState {
    fn drop(&mut self) {
        self.session.unregister_target(self.window_id);
    }
}

fn paint_border(ctx: &mut RenderCtx<'_>, bounds: Rect, color: PaintColor) {
    const STROKE: f64 = 1.5;
    ctx.target_canvas.push_rect(
        Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y0 + STROKE),
        Radius::all(0.0),
        color,
    );
    ctx.target_canvas.push_rect(
        Rect::new(bounds.x0, bounds.y1 - STROKE, bounds.x1, bounds.y1),
        Radius::all(0.0),
        color,
    );
    ctx.target_canvas.push_rect(
        Rect::new(bounds.x0, bounds.y0, bounds.x0 + STROKE, bounds.y1),
        Radius::all(0.0),
        color,
    );
    ctx.target_canvas.push_rect(
        Rect::new(bounds.x1 - STROKE, bounds.y0, bounds.x1, bounds.y1),
        Radius::all(0.0),
        color,
    );
}

fn hit_target<W: Widget>(
    root: &W,
    portal_owners_present: bool,
    position: (f32, f32),
) -> crate::errors::Result<Option<ElementId>> {
    let mut result = BoxHitTestResult::new();
    root.hit_test_tree_with_portal_pass(&mut result, position, None, portal_owners_present)?;
    Ok(result.entries().first().map(|hit| hit.target))
}

pub(super) fn refresh_geometry(
    state: &State<Option<DevtoolsSelection>>,
    window_id: PlatformWindowId,
    tree: &LayoutTree,
    global_pos: &FxHashMap<ElementId, (f32, f32)>,
) -> crate::errors::Result<()> {
    let Some(mut selection) = state.get_ref().clone() else {
        return Ok(());
    };
    if selection.window_id != window_id {
        return Ok(());
    }
    if !tree.has_node(selection.element_id) {
        state.set(None);
        return Ok(());
    }
    // Style belongs to the live layout node, even when a hidden or structural trace has no
    // paint position. Refresh it independently so inspector values cannot remain stale.
    selection.computed = computed_style(tree, selection.element_id)?;
    selection.bounds = match global_pos.get(&selection.element_id) {
        Some(position) if tree.get_visible(selection.element_id)? => {
            let size = tree.layout(selection.element_id)?.size;
            [position.0, position.1, size.width, size.height]
        }
        _ => [0.0; 4],
    };
    state.set_if_changed(Some(selection));
    Ok(())
}
