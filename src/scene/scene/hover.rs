//! Reconcile hover against committed hit geometry without manufacturing pointer motion.
use super::{Scene, SceneEvent, collapse_events, is_descendant_of};
use crate::{
    build::Widget,
    ids::ElementId,
    interaction::{
        component_event::{Hovered, HoveredOut, MouseMove},
        flags::Interaction,
        mouse_handler::MouseButton,
        observer::PointerHoverRefresh,
    },
    layout::LayoutTree,
    window::platform_window::PlatformWindow,
};
use peniko::kurbo::{Point, Rect};
use rustc_hash::FxHashSet;

pub(crate) mod motion;

#[cfg(test)]
mod tests;

impl Scene {
    pub(super) fn handle_pointer_motion(
        &mut self,
        tree: &LayoutTree,
        hits: &[crate::ids::ElementId],
    ) -> SceneEvent {
        // Track actual motion before capture dispatch as well. Hover reconciliation caused
        // by geometry/visibility changes must not consume or manufacture a pointer delta.
        let current = self.mouse_position;
        let movement = self
            .last_mouse_move_position
            .replace(current)
            .map_or((0., 0.), |previous| {
                (current.0 - previous.0, current.1 - previous.1)
            });
        if let Some(event) = self.handle_captured_pointer_move(tree) {
            return event;
        }
        self.reconcile_hover(tree, hits, Some(movement))
    }

    pub(crate) fn request_pointer_hover_refresh(&mut self) {
        self.pointer_hover_refresh_pending
            .get_or_insert(PointerHoverRefresh::HitTest);
    }

    pub(crate) fn request_pointer_boundary_refresh(&mut self) {
        self.pointer_hover_refresh_pending = Some(PointerHoverRefresh::Boundary);
    }

    pub(crate) fn pending_pointer_hover_refresh(&self) -> Option<PointerHoverRefresh> {
        self.pointer_hover_refresh_pending
    }

    pub(crate) fn track_pointer_layout(&mut self, tree: &LayoutTree, viewport: (f32, f32)) {
        let stamp = (tree.hit_layout_revision(), viewport);
        let changed = self.pointer_layout_stamp.replace(stamp) != Some(stamp);
        // Any committed layout can deliver a previously deferred boundary transition.
        // A settled hit and boundary target need no extra hit test for unrelated layout.
        if changed
            && self.pointer_position_known
            && (self.pointer_hover_refresh_pending.is_some()
                || self.pointer_boundary_target != self.pointer_target()
                || self.pointer_target().is_some_and(|id| {
                    !self
                        .flags
                        .get(&id)
                        .is_some_and(|flags| flags.visible.is_visible())
                }))
            && !self.primary_drag_has_pointer_capture(tree)
        {
            self.request_pointer_boundary_refresh();
        }
    }

    pub(crate) fn notify_pointer_hits(
        &self,
        tree: &LayoutTree,
        hover_refresh: Option<PointerHoverRefresh>,
    ) -> crate::errors::Result<()> {
        let Some(observers) = &self.pointer_hit_observers else {
            return Ok(());
        };
        if !self.pointer_position_known || observers.is_empty() {
            return Ok(());
        }
        observers.notify(
            self.current_pointer(tree).with_hover_refresh(hover_refresh),
            |owner| tree.has_node(owner),
        )
    }

    pub(super) fn primary_drag_has_pointer_capture(&self, tree: &LayoutTree) -> bool {
        self.mouse_down_state(MouseButton::Left)
            .and_then(|press| press.component_id)
            .is_some_and(|owner| self.accepts_interaction(tree, owner, Interaction::DRAGGABLE))
    }

    /// A moved target can leave the last hit path or enter it through the new bounds. Use this
    /// only to schedule the real hit test so clips, portals and occlusion keep their normal rules.
    pub(crate) fn request_hover_for_geometry_change(
        &mut self,
        tree: &LayoutTree,
        owner: ElementId,
        bounds: impl FnOnce() -> Rect,
        boundary: bool,
    ) {
        if !self.pointer_position_known
            || self.pointer_hover_refresh_pending == Some(PointerHoverRefresh::Boundary)
            || (!boundary && self.pointer_hover_refresh_pending.is_some())
        {
            return;
        }
        let (x, y) = self.mouse_position;
        if (self.pointer_hit_path.contains(&owner)
            || bounds().contains(Point::new(x.into(), y.into()))
            || (boundary && self.pointer_boundary_target != self.pointer_target()))
            && !self.primary_drag_has_pointer_capture(tree)
        {
            if boundary {
                self.request_pointer_boundary_refresh();
            } else {
                self.request_pointer_hover_refresh();
            }
        }
    }

    pub(crate) fn refresh_pointer_hover<W: Widget>(
        &mut self,
        tree: &LayoutTree,
        window: &PlatformWindow,
        root: &W,
    ) -> crate::errors::Result<SceneEvent> {
        let Some(refresh) = self.pointer_hover_refresh_pending else {
            return Ok(SceneEvent::None);
        };
        let hits = self.hit_path_ids(tree, window, root)?;
        self.pointer_hover_refresh_pending = None;
        self.pointer_hit_path.clone_from(&hits);
        if refresh == PointerHoverRefresh::Boundary {
            self.pointer_boundary_target = self.pointer_target();
        }
        self.reconcile_motion_hover(tree);
        Ok(self.reconcile_hover(tree, &hits, None))
    }

    pub(super) fn reconcile_hover(
        &mut self,
        tree: &LayoutTree,
        hits: &[ElementId],
        movement: Option<(f32, f32)>,
    ) -> SceneEvent {
        let hoverable = hits.iter().copied().filter(|id| {
            self.flags
                .get(id)
                .is_some_and(|flags| flags.accepts_hover())
        });
        let top = hoverable.clone().next();
        let next = hoverable.collect::<FxHashSet<_>>();
        let mut events = Vec::new();
        for &id in self.hovered_components.difference(&next) {
            let descendant_still_hovered = self
                .hovered_components
                .iter()
                .filter(|&&c| c != id && next.contains(&c))
                .any(|&c| is_descendant_of(c, id, tree));
            if !descendant_still_hovered {
                events.push(SceneEvent::HoveredOut(HoveredOut {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                }));
            }
        }
        if let Some(id) = top {
            if !self.hovered_components.contains(&id) {
                events.push(SceneEvent::Hovered(Hovered {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                }));
            }
            if let Some((movement_x, movement_y)) = movement
                && self
                    .flags
                    .get(&id)
                    .is_some_and(|flags| flags.accepts(Interaction::MOUSE_MOVE))
            {
                events.push(SceneEvent::MouseMove(MouseMove {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    movement_x,
                    movement_y,
                }));
            }
        }
        self.hovered_components = next;
        if movement.is_some() && !events.is_empty() {
            SceneEvent::MultiEvent(events)
        } else {
            collapse_events(events)
        }
    }
}
