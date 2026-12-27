use crate::{
    core::id::ElementId,
    interaction::{
        component_event::{DismissRequested, DismissSource, FocusOrigin},
        flags::Interaction,
    },
    layout::LayoutTree,
    scene::focus_scope::{FocusScopeInitialFocus, FocusScopeOptions, FocusScopeReturnFocus},
};

use super::{Scene, SceneEvent, focus::FocusRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Restoration {
    target: Option<ElementId>,
    owner: Option<ElementId>,
    focus_visible: bool,
    enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FocusScope {
    root: ElementId,
    options: FocusScopeOptions,
    suspended: bool,
    previous: Restoration,
    return_target_owner: Option<ElementId>,
    preserved_focus: Option<ElementId>,
}

impl FocusScope {
    fn restoration(self) -> Restoration {
        match self.options.return_focus {
            FocusScopeReturnFocus::Previous => self.previous,
            FocusScopeReturnFocus::Target(id) => Restoration {
                target: Some(id),
                owner: self.return_target_owner,
                focus_visible: self.previous.focus_visible,
                enabled: true,
            },
            FocusScopeReturnFocus::None => Restoration {
                target: None,
                owner: None,
                focus_visible: false,
                enabled: false,
            },
        }
    }
}

impl Scene {
    pub(super) fn presentation_pointer_boundary_changes(
        &self,
        tree: &LayoutTree,
        root: ElementId,
    ) -> bool {
        self.focus_scopes.iter().any(|scope| {
            !scope.suspended
                && scope.options.block_background_pointer
                && is_descendant_or_self(tree, scope.root, root)
        })
    }
    /// The original convenience API includes programmatic-only targets in its fallback.
    pub(crate) fn activate_focus_scope(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        initial_focus: Option<ElementId>,
        dismiss_on_escape: bool,
    ) -> bool {
        let initial_focus = initial_focus
            .filter(|id| {
                is_descendant_or_self(tree, *id, root) && self.live_focus_target(tree, *id)
            })
            .map(FocusScopeInitialFocus::Target)
            .unwrap_or(FocusScopeInitialFocus::FirstFocusable);
        self.activate_focus_scope_with_options(
            tree,
            root,
            FocusScopeOptions {
                initial_focus,
                dismiss_on_escape,
                ..Default::default()
            },
        )
    }

    pub(crate) fn activate_focus_scope_with_options(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        options: FocusScopeOptions,
    ) -> bool {
        if !self.node_is_live_available(tree, root) {
            return false;
        }
        let previous_pointer = self.registered_pointer_boundary();
        let previous_trap = self.active_focus_scope_root(tree);
        let previous_requests = self.active_focus_request_scope_root(tree);
        let previous_focus_valid = self
            .focused_component
            .is_some_and(|id| self.retained_focus_target_is_available(tree, id));
        let target_owner = match options.return_focus {
            FocusScopeReturnFocus::Target(id) => self.focus_scope_containing(tree, id),
            _ => None,
        };
        let existing = self
            .focus_scopes
            .iter()
            .position(|scope| scope.root == root);
        let was_suspended = existing.is_some_and(|index| self.focus_scopes[index].suspended);
        if let Some(index) = existing {
            let scope = &mut self.focus_scopes[index];
            scope.suspended = false;
            // Preserving entry grants the existing owner one lifetime, not a reusable exception.
            if options.initial_focus == FocusScopeInitialFocus::Preserve
                && (was_suspended
                    || scope.options.initial_focus != options.initial_focus
                    || (!scope.options.trap_focus && options.trap_focus)
                    || (!scope.options.restrict_focus_requests && options.restrict_focus_requests))
            {
                scope.preserved_focus = self.focused_component.filter(|_| previous_focus_valid);
            }
            scope.options = options;
            scope.return_target_owner = target_owner;
        } else {
            let scope = FocusScope {
                root,
                options,
                suspended: false,
                previous: Restoration {
                    target: self.focused_component,
                    owner: self
                        .focused_component
                        .and_then(|id| self.focus_scope_containing(tree, id)),
                    focus_visible: self.focus_visible,
                    enabled: true,
                },
                return_target_owner: target_owner,
                preserved_focus: if options.initial_focus == FocusScopeInitialFocus::Preserve {
                    self.focused_component.filter(|_| previous_focus_valid)
                } else {
                    None
                },
            };
            // Mount/visibility hooks have no stable callback order. Tree ancestry, rather than
            // hash iteration, establishes nesting; unrelated surfaces keep activation order.
            let index = self
                .focus_scopes
                .iter()
                .position(|existing| is_descendant_or_self(tree, existing.root, root))
                .unwrap_or(self.focus_scopes.len());
            self.focus_scopes.insert(index, scope);
        }
        if self.registered_pointer_boundary() != previous_pointer {
            let previous_generation = self.pointer_scope_generation;
            self.advance_pointer_scope_generation();
            if self.registered_pointer_boundary() == Some((root, options.pointer_passthrough))
                && let Some(target) = options.pointer_passthrough
            {
                self.preserve_pointer_passthrough_presses(tree, target, previous_generation);
            }
        }
        if self.top_focus_scope_root(tree) != Some(root) {
            return true;
        }
        let focused_inside = self.focused_component.filter(|id| {
            is_descendant_or_self(tree, *id, root) && self.focus_target_is_available(tree, *id)
        });
        let trap_changed = self.active_focus_scope_root(tree) != previous_trap;
        let requests_changed = self.active_focus_request_scope_root(tree) != previous_requests;
        let needs_entry = existing.is_none()
            || was_suspended
            || (((trap_changed && options.trap_focus)
                || (requests_changed && options.restrict_focus_requests))
                && focused_inside.is_none());
        if !needs_entry || options.initial_focus == FocusScopeInitialFocus::Preserve {
            return true;
        }
        let entry_focus_visible = self.focused_component.is_none() || self.focus_visible;
        let target = focused_inside
            .map(|id| (id, self.focus_visible))
            .or_else(|| {
                self.focus_scope_entry_target(tree, root, options.initial_focus)
                    .map(|id| (id, entry_focus_visible))
            });
        self.pending_focus_request = Some(FocusRequest::ScopeEntry {
            root,
            target: target.map(|(id, _)| id),
            focus_visible: target.map_or(entry_focus_visible, |(_, visible)| visible),
        });
        true
    }

    /// Release interaction/isolation immediately while retaining the return chain until removal.
    /// An exiting inner surface must stop owning Escape before its still-focused content unmounts.
    pub(crate) fn suspend_focus_scope(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        return_focus: FocusScopeReturnFocus,
    ) -> bool {
        let Some(index) = self
            .focus_scopes
            .iter()
            .position(|scope| scope.root == root)
        else {
            return false;
        };
        let previous_pointer = self.registered_pointer_boundary();
        let target_owner = match return_focus {
            FocusScopeReturnFocus::Target(id) => self.focus_scope_containing(tree, id),
            _ => None,
        };
        let scope = &mut self.focus_scopes[index];
        scope.suspended = true;
        scope.preserved_focus = None;
        scope.options.return_focus = return_focus;
        scope.return_target_owner = target_owner;
        if self.registered_pointer_boundary() != previous_pointer {
            self.advance_pointer_scope_generation();
        }
        true
    }

    pub(crate) fn deactivate_focus_scope(&mut self, root: ElementId) -> bool {
        let Some(index) = self
            .focus_scopes
            .iter()
            .position(|scope| scope.root == root)
        else {
            return false;
        };
        let previous_pointer = self.registered_pointer_boundary();
        let (scope, was_top) = self.remove_focus_scope_at(index);
        // Use registered ownership here: visibility can change before its deactivation hook, but
        // the old modal's hover/press generation must still be retired.
        if self.registered_pointer_boundary() != previous_pointer {
            self.advance_pointer_scope_generation();
        }
        if was_top {
            self.queue_focus_scope_restoration(scope);
        }
        true
    }

    fn focus_scope_matching(
        &self,
        tree: &LayoutTree,
        predicate: impl Fn(&FocusScope) -> bool,
    ) -> Option<FocusScope> {
        self.focus_scopes
            .iter()
            .rev()
            .find(|scope| {
                !scope.suspended
                    && predicate(scope)
                    && self.node_is_live_available(tree, scope.root)
            })
            .copied()
    }

    pub(crate) fn active_focus_scope_root(&self, tree: &LayoutTree) -> Option<ElementId> {
        self.focus_scope_matching(tree, |scope| scope.options.trap_focus)
            .map(|scope| scope.root)
    }

    pub(super) fn active_focus_request_scope_root(&self, tree: &LayoutTree) -> Option<ElementId> {
        self.focus_scope_matching(tree, |scope| scope.options.restrict_focus_requests)
            .map(|scope| scope.root)
    }

    pub(super) fn active_tab_scope_root(&self, tree: &LayoutTree) -> Option<ElementId> {
        self.focus_scope_matching(tree, |scope| {
            scope.options.trap_focus
                && !self.focused_component.is_some_and(|id| {
                    !is_descendant_or_self(tree, id, scope.root)
                        && (!scope.options.restrict_focus_requests
                            || scope.preserved_focus == Some(id))
                })
        })
        .map(|scope| scope.root)
    }

    /// Carry only an already-deferred entry through sequential external targets. Entering the
    /// popup retires this exception, as does any unrelated focus transaction.
    pub(super) fn tab_focus_events(
        &mut self,
        tree: &LayoutTree,
        target: ElementId,
        reverse: bool,
    ) -> Vec<SceneEvent> {
        let deferred: Vec<_> = self
            .focus_scopes
            .iter()
            .filter(|scope| {
                !scope.suspended
                    && scope.preserved_focus.is_some()
                    && scope.preserved_focus == self.focused_component
                    && !is_descendant_or_self(tree, target, scope.root)
            })
            .map(|scope| scope.root)
            .collect();
        let events = self.focus_events(
            tree,
            target,
            true,
            FocusOrigin::KeyboardNavigation { reverse },
        );
        for scope in &mut self.focus_scopes {
            if deferred.contains(&scope.root) {
                scope.preserved_focus = Some(target);
            }
        }
        events
    }

    pub(super) fn active_semantic_scope_root(&self, tree: &LayoutTree) -> Option<ElementId> {
        self.focus_scope_matching(tree, |scope| scope.options.isolate_semantics)
            .map(|scope| scope.root)
    }

    fn registered_pointer_boundary(&self) -> Option<(ElementId, Option<ElementId>)> {
        self.focus_scopes
            .iter()
            .rev()
            .find(|scope| !scope.suspended && scope.options.block_background_pointer)
            .map(|scope| (scope.root, scope.options.pointer_passthrough))
    }

    pub(super) fn top_focus_scope_root(&self, tree: &LayoutTree) -> Option<ElementId> {
        self.focus_scope_matching(tree, |_| true)
            .map(|scope| scope.root)
    }

    fn focus_scope_containing(&self, tree: &LayoutTree, id: ElementId) -> Option<ElementId> {
        self.focus_scopes
            .iter()
            .rev()
            .find(|scope| is_descendant_or_self(tree, id, scope.root))
            .map(|scope| scope.root)
    }

    /// Publish a request, not an automatic close. A top scope that opts out shields its parent,
    /// and the recipient still owns veto/lifetime. No scope/tree walk is added to ordinary frames.
    pub(super) fn focus_out_dismiss_event(
        &self,
        tree: &LayoutTree,
        previous: Option<ElementId>,
        next: ElementId,
        origin: FocusOrigin,
    ) -> Option<SceneEvent> {
        let previous = previous?;
        if previous == next
            || !self
                .focus_scopes
                .iter()
                .any(|s| !s.suspended && s.options.dismiss_on_focus_out)
        {
            return None;
        }
        let scope = self.focus_scope_matching(tree, |_| true)?;
        (scope.options.dismiss_on_focus_out
            && is_descendant_or_self(tree, previous, scope.root)
            && !is_descendant_or_self(tree, next, scope.root))
        .then_some(SceneEvent::DismissRequested(DismissRequested {
            id: scope.root,
            source: DismissSource::FocusOut { origin },
        }))
    }

    pub(super) fn modal_escape_dismiss_event(&self, tree: &LayoutTree) -> Option<SceneEvent> {
        let scope = self.focus_scope_matching(tree, |_| true)?;
        scope
            .options
            .dismiss_on_escape
            .then_some(SceneEvent::DismissRequested(DismissRequested {
                id: scope.root,
                source: DismissSource::Escape,
            }))
    }

    pub(crate) fn is_in_active_focus_scope(&self, tree: &LayoutTree, id: ElementId) -> bool {
        self.active_focus_scope_root(tree)
            .is_none_or(|root| is_descendant_or_self(tree, id, root))
    }

    pub(super) fn is_in_top_focus_scope(&self, tree: &LayoutTree, id: ElementId) -> bool {
        self.top_focus_scope_root(tree)
            .is_none_or(|root| is_descendant_or_self(tree, id, root))
    }

    /// Modal pointer ownership is independent of keyboard trapping. Native window chrome remains
    /// pointer-only and available outside client-area surfaces.
    pub(crate) fn is_in_active_pointer_scope(&self, tree: &LayoutTree, id: ElementId) -> bool {
        if self.is_presentation_only(tree, id) {
            return false;
        }
        let Some(scope) =
            self.focus_scope_matching(tree, |scope| scope.options.block_background_pointer)
        else {
            return true;
        };
        if is_descendant_or_self(tree, id, scope.root)
            || self.flags.get(&id).is_some_and(|flags| {
                flags
                    .interaction_flags
                    .get()
                    .contains(Interaction::NATIVE_WINDOW_CHROME)
            })
        {
            return true;
        }
        let contains = |scope: &FocusScope| {
            is_descendant_or_self(tree, id, scope.root)
                || scope.options.pointer_passthrough.is_some_and(|target| {
                    self.node_is_live_available(tree, target)
                        && is_descendant_or_self(tree, id, target)
                })
        };
        contains(&scope)
            && self
                .focus_scopes
                .iter()
                .filter(|parent| {
                    parent.root != scope.root
                        && !parent.suspended
                        && parent.options.block_background_pointer
                        && self.node_is_live_available(tree, parent.root)
                        && is_descendant_or_self(tree, scope.root, parent.root)
                })
                .all(contains)
    }

    pub(super) fn retained_focus_target_is_available(
        &self,
        tree: &LayoutTree,
        id: ElementId,
    ) -> bool {
        self.focus_target_is_available(tree, id)
            || (self.live_focus_target(tree, id)
                && self
                    .focus_scope_matching(tree, |scope| scope.options.restrict_focus_requests)
                    .is_some_and(|scope| scope.preserved_focus == Some(id)))
    }

    pub(super) fn retire_preserved_focus(&mut self) {
        for scope in &mut self.focus_scopes {
            scope.preserved_focus = None;
        }
    }

    pub(super) fn remove_focus_scope_component(&mut self, id: ElementId) {
        for scope in &mut self.focus_scopes {
            if scope.previous.target == Some(id) {
                scope.previous.target = None;
            }
            if scope.preserved_focus == Some(id) {
                scope.preserved_focus = None;
            }
        }
        self.deactivate_focus_scope(id);
    }

    fn queue_focus_scope_restoration(&mut self, scope: FocusScope) {
        let restoration = scope.restoration();
        if restoration.enabled {
            self.pending_focus_request = Some(FocusRequest::Restore {
                preferred: restoration.target,
                focus_visible: restoration.focus_visible,
            });
        }
    }

    /// Validate after callbacks/unmount, against the hierarchy that actually survived.
    pub(super) fn focus_scope_restore_target(
        &self,
        tree: &LayoutTree,
        preferred: Option<ElementId>,
    ) -> Option<ElementId> {
        preferred
            .filter(|id| self.focus_target_is_available(tree, *id))
            .or_else(|| {
                let scope = self.focus_scope_matching(tree, |scope| scope.options.trap_focus)?;
                self.focus_scope_entry_target(tree, scope.root, scope.options.initial_focus)
            })
    }

    fn remove_focus_scope_at(&mut self, index: usize) -> (FocusScope, bool) {
        let was_top = index + 1 == self.focus_scopes.len();
        let scope = self.focus_scopes.remove(index);
        let restoration = scope.restoration();
        for candidate in &mut self.focus_scopes {
            // Only a scope opened from this owner depends on its return chain. Rewriting the next
            // stack entry unconditionally corrupted unrelated non-modal surfaces' return targets.
            if candidate.previous.owner == Some(scope.root) {
                candidate.previous = restoration;
            }
        }
        (scope, was_top)
    }

    fn live_focus_target(&self, tree: &LayoutTree, id: ElementId) -> bool {
        self.node_is_live_available(tree, id)
            && self.flags.get(&id).is_some_and(|flags| {
                flags
                    .interaction_flags
                    .get()
                    .contains(Interaction::FOCUSABLE)
            })
    }

    fn focus_scope_entry_target(
        &self,
        tree: &LayoutTree,
        root: ElementId,
        policy: FocusScopeInitialFocus,
    ) -> Option<ElementId> {
        if let FocusScopeInitialFocus::Target(id) = policy
            && self.focus_target_is_available(tree, id)
        {
            return Some(id);
        }
        let tabbable = policy != FocusScopeInitialFocus::FirstFocusable;
        let mut traversal = vec![root];
        while let Some(id) = traversal.pop() {
            if self.focus_target_is_available(tree, id)
                && (!tabbable
                    || !self.flags[&id]
                        .interaction_flags
                        .get()
                        .contains(Interaction::SKIP_TAB))
            {
                return Some(id);
            }
            let Ok(children) = tree.children(id) else {
                continue;
            };
            traversal.extend(children.into_iter().rev());
        }
        self.focus_target_is_available(tree, root).then_some(root)
    }
}

pub(super) fn is_descendant_or_self(
    tree: &LayoutTree,
    candidate: ElementId,
    root: ElementId,
) -> bool {
    tree.node(candidate)
        .is_ok_and(|node| node.ancestors().any(|node| node.id() == root))
}

#[cfg(test)]
mod tests;

mod tab_order;
