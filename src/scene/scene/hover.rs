//! Reconcile hover against committed hit geometry without manufacturing pointer motion.
use super::{Scene, SceneEvent, collapse_events, is_descendant_of};
use crate::{
    build::Widget,
    ids::ElementId,
    interaction::{
        component_event::{Hovered, HoveredOut, MouseMove},
        flags::Interaction,
    },
    layout::LayoutTree,
    window::platform_window::PlatformWindow,
};
use fxhash::FxHashSet;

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
        self.pointer_hover_refresh_pending = true;
    }

    pub(crate) fn refresh_pointer_hover_after_input<W: Widget>(
        &mut self,
        tree: &LayoutTree,
        window: &PlatformWindow,
        root: &W,
    ) -> crate::errors::Result<SceneEvent> {
        if !self.pointer_hover_refresh_pending {
            return Ok(SceneEvent::None);
        }
        let hits = self.hit_path_ids(tree, window, root)?;
        self.pointer_hover_refresh_pending = false;
        self.pointer_hit_path.clone_from(&hits);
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
                .is_some_and(|flags| flags.accepts(Interaction::HOVERABLE))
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
                    .is_some_and(|f| f.interaction_flags.get().contains(Interaction::MOUSE_MOVE))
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
