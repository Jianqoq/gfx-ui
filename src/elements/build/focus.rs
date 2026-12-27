//! Native transient scopes also retire from prepare/unmount, outside input callbacks.
use super::BuildContext;
use crate::{
    ids::ElementId,
    scene::focus_scope::{FocusScopeOptions, FocusScopeReturnFocus},
};

impl BuildContext<'_> {
    /// The committed owner, before any pending focus request is dispatched.
    pub fn focused_element(&self) -> Option<ElementId> {
        self.scene.focused_component
    }

    /// The committed focus owner when its focus-visible affordance is active.
    /// Useful for ancestor paint that depends on descendant focus, including when
    /// the owner stays the same and only focus visibility changes.
    pub fn focus_visible_element(&self) -> Option<ElementId> {
        self.scene.focus_visible_element()
    }

    /// Activate/update a committed native scope. Missing, hidden or unregistered owners are rejected.
    /// First entry belongs in a Mounted callback, once the new subtree has registered its targets.
    pub fn activate_focus_scope_with_options(
        &mut self,
        root: ElementId,
        options: FocusScopeOptions,
    ) -> bool {
        self.scene
            .activate_focus_scope_with_options(self.tree, root, options)
    }

    /// Release exit-start boundaries while keeping focus and its return chain until removal.
    /// This is also available during preparation, so application-owned open-state changes do not
    /// need to manufacture an input event to follow the same lifecycle as a pointer/keyboard close.
    pub fn suspend_focus_scope(
        &mut self,
        root: ElementId,
        return_focus: FocusScopeReturnFocus,
    ) -> bool {
        self.scene
            .suspend_focus_scope(self.tree, root, return_focus)
    }

    /// Finish this scope and apply its retained return policy, as actual node removal does.
    pub fn deactivate_focus_scope(&mut self, root: ElementId) -> bool {
        self.scene.deactivate_focus_scope(root)
    }
}

impl BuildContext<'_> {
    /// Activate/update an already committed transient owner without manufacturing an input event.
    /// Use Mounted for initial entry. Prepare may update dismissal policy while it remains open.
    pub fn activate_dismiss_scope(
        &mut self,
        root: ElementId,
        options: crate::scene::event_ctx::DismissScopeOptions,
    ) -> bool {
        self.scene.activate_dismiss_scope(self.tree, root, options)
    }
    /// Retire dismissal at exit-start; retained presentation must no longer intercept presses.
    pub fn deactivate_dismiss_scope(&mut self, root: ElementId) -> bool {
        self.scene.deactivate_dismiss_scope(root)
    }
    /// Replace the peer controls excluded from outside dismissal. Replacement avoids stale IDs
    /// when a live transient changes its trigger or a peer retires.
    pub fn set_dismiss_scope_pointer_targets(
        &mut self,
        root: ElementId,
        targets: impl IntoIterator<Item = ElementId>,
    ) -> bool {
        self.scene.set_dismiss_scope_pointer_targets(root, targets)
    }
}

#[cfg(test)]
mod tests {
    use crate::{build::Widget, elements::Rect, testing::with_build_context};

    #[test]
    fn focus_visible_query_tracks_committed_owner_and_same_owner_modality() {
        with_build_context(|ctx| {
            let root = Rect::build(ctx).unwrap();
            let id = root.id();
            assert_eq!(ctx.focus_visible_element(), None);
            ctx.scene.set_focused_state(id, false);
            assert_eq!(ctx.focused_element(), Some(id));
            assert_eq!(ctx.focus_visible_element(), None);
            ctx.scene.set_focused_state(id, true);
            assert_eq!(ctx.focus_visible_element(), Some(id));
            ctx.scene.set_focused_state(id, false);
            assert_eq!(ctx.focus_visible_element(), None);
            ctx.scene.set_focused_state(id, true);
            ctx.scene.acknowledge_blurred(id);
            assert_eq!(ctx.focus_visible_element(), None);
        });
    }
}
