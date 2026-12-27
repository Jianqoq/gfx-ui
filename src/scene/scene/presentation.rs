//! Visual retention is independent of authored visibility, enabled state and actual lifetime.
use super::{Scene, SceneEvent, focus_scope::is_descendant_or_self};
use crate::{
    ids::ElementId,
    interaction::component_event::{Blurred, HoveredOut},
    layout::LayoutTree,
};

impl Scene {
    pub(crate) fn is_presentation_only(&self, tree: &LayoutTree, id: ElementId) -> bool {
        !self.presentation_only.is_empty()
            && tree.node(id).is_ok_and(|node| {
                node.ancestors()
                    .any(|node| self.presentation_only.contains(&node.id()))
            })
    }
    pub(crate) fn set_presentation_only(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        retained: bool,
    ) {
        let changed = if retained {
            self.presentation_only.insert(root)
        } else {
            self.presentation_only.remove(&root)
        };
        if !changed {
            return;
        }
        // Retention is an overlay on the declared scopes, never a destructive rewrite.
        // Reopening must restore the same modal/scroll policies without another mount.
        if self.presentation_pointer_boundary_changes(tree, root) {
            self.advance_pointer_scope_generation();
        }
        self.pointer_hover_refresh_pending = true;
        if !retained {
            return;
        }
        self.motion_hover
            .reset_where(|owner| is_descendant_or_self(tree, owner, root));
        if matches!(self.pending_focus_request, Some(super::focus::FocusRequest::ScopeEntry { root: owner, .. }) if is_descendant_or_self(tree, owner, root))
        {
            self.pending_focus_request = None;
        }
        if self
            .outside_click_scope
            .is_some_and(|id| is_descendant_or_self(tree, id, root))
        {
            self.outside_click_scope = None;
        }
        let hovered: Vec<_> = self
            .hovered_components
            .iter()
            .copied()
            .filter(|id| is_descendant_or_self(tree, *id, root))
            .collect();
        for id in hovered {
            self.hovered_components.remove(&id);
            self.pending_focus_cleanup_events
                .push(SceneEvent::HoveredOut(HoveredOut {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                }));
        }
        if let Some(id) = self
            .focused_component
            .filter(|id| is_descendant_or_self(tree, *id, root))
        {
            self.replace_focused_component(None);
            self.pending_focus_cleanup_events
                .push(SceneEvent::Blurred(Blurred {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                }));
        }
        let buttons: Vec<_> = self
            .mouse_down_scope_generations
            .keys()
            .copied()
            .filter(|button| {
                self.mouse_down_state(*button)
                    .and_then(|state| state.component_id)
                    .is_some_and(|id| is_descendant_or_self(tree, id, root))
            })
            .collect();
        for button in buttons {
            let event = self.cancel_mouse_press(button);
            self.pending_focus_cleanup_events.push(event);
        }
    }
}
