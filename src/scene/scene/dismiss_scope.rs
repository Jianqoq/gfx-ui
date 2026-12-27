use crate::{
    core::id::ElementId,
    interaction::component_event::{DismissRequested, DismissSource},
    layout::LayoutTree,
};

use super::{Scene, SceneEvent, focus::FocusRequest, focus_scope::is_descendant_or_self};
use crate::scene::event_ctx::DismissScopeOptions;

/// A non-modal dismissal boundary for statically owned transient surfaces.
///
/// The scope contains IDs only. Widget ownership and dispatch remain in the static component tree;
/// this stack merely establishes which nested surface receives Escape or an outside press first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DismissScope {
    root: ElementId,
    structural_ancestors: Vec<ElementId>,
    pointer_passthrough_targets: Vec<ElementId>,
    restore_target: Option<ElementId>,
    restore_focus_visible: bool,
    options: DismissScopeOptions,
}

impl Scene {
    pub(crate) fn activate_dismiss_scope(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        options: DismissScopeOptions,
    ) -> bool {
        if !self.node_is_live_available(tree, root) || !self.is_in_active_focus_scope(tree, root) {
            return false;
        }

        if let Some(scope) = self
            .dismiss_scopes
            .iter_mut()
            .find(|scope| scope.root == root)
        {
            scope.options = options;
            return true;
        }

        let scope = DismissScope {
            root,
            structural_ancestors: self
                .dismiss_scopes
                .iter()
                .filter(|scope| is_descendant_or_self(tree, root, scope.root))
                .map(|scope| scope.root)
                .collect(),
            pointer_passthrough_targets: Vec::new(),
            restore_target: self.focused_component,
            restore_focus_visible: self.focus_visible,
            options,
        };
        for existing in &mut self.dismiss_scopes {
            if is_descendant_or_self(tree, existing.root, root) {
                existing.structural_ancestors.push(root);
            }
        }
        // Visibility hooks are hash-map backed and can activate nested surfaces in either order.
        // Tree ancestry, rather than callback order, defines the dismissal stack.
        let index = self
            .dismiss_scopes
            .iter()
            .position(|existing| is_descendant_or_self(tree, existing.root, root))
            .unwrap_or(self.dismiss_scopes.len());
        self.dismiss_scopes.insert(index, scope);
        true
    }

    pub(crate) fn deactivate_dismiss_scope(&mut self, root: ElementId) -> bool {
        if self.outside_click_scope == Some(root) {
            self.outside_click_scope = None;
        }
        let Some(index) = self
            .dismiss_scopes
            .iter()
            .position(|scope| scope.root == root)
        else {
            return false;
        };
        let (scope, was_top) = self.remove_dismiss_scope_at(index);
        if was_top {
            self.queue_dismiss_scope_restoration(scope);
        }
        true
    }

    /// Let a peer control receive its complete press/release while this scope stays open.
    pub(crate) fn allow_dismiss_scope_pointer_target(
        &mut self,
        root: ElementId,
        target: ElementId,
    ) -> bool {
        let Some(scope) = self
            .dismiss_scopes
            .iter_mut()
            .find(|scope| scope.root == root)
        else {
            return false;
        };
        if !scope.pointer_passthrough_targets.contains(&target) {
            scope.pointer_passthrough_targets.push(target);
        }
        true
    }

    pub(crate) fn set_dismiss_scope_pointer_targets(
        &mut self,
        root: ElementId,
        targets: impl IntoIterator<Item = ElementId>,
    ) -> bool {
        let Some(scope) = self
            .dismiss_scopes
            .iter_mut()
            .find(|scope| scope.root == root)
        else {
            return false;
        };
        scope.pointer_passthrough_targets.clear();
        for target in targets {
            if !scope.pointer_passthrough_targets.contains(&target) {
                scope.pointer_passthrough_targets.push(target);
            }
        }
        true
    }

    fn active_dismiss_scope(&self, tree: &LayoutTree) -> Option<&DismissScope> {
        self.dismiss_scopes.iter().rev().find(|scope| {
            self.node_is_live_available(tree, scope.root)
                && self.is_in_top_focus_scope(tree, scope.root)
        })
    }

    pub(crate) fn escape_dismiss_event(&self, tree: &LayoutTree) -> Option<SceneEvent> {
        if let Some(scope) = self.active_dismiss_scope(tree) {
            return scope
                .options
                .dismiss_on_escape
                .then_some(SceneEvent::DismissRequested(DismissRequested {
                    id: scope.root,
                    source: DismissSource::Escape,
                }));
        }
        self.modal_escape_dismiss_event(tree)
    }

    pub(super) fn outside_dismiss_is_click(&self, tree: &LayoutTree) -> bool {
        self.active_dismiss_scope(tree).is_some_and(|scope| {
            scope.options.outside_pointer_event
                == crate::scene::event_ctx::DismissPointerEvent::Click
        })
    }

    pub(super) fn outside_dismiss_consumes_pointer(&self, tree: &LayoutTree) -> bool {
        self.active_dismiss_scope(tree)
            .is_some_and(|scope| scope.options.consume_outside_pointer)
    }

    pub(super) fn outside_dismiss_event(
        &self,
        tree: &LayoutTree,
        hit_ids: &[ElementId],
    ) -> Option<SceneEvent> {
        let scope = self.active_dismiss_scope(tree)?;
        if !scope.options.dismiss_on_outside_pointer
            || hit_ids.iter().any(|id| {
                is_descendant_or_self(tree, *id, scope.root)
                    || scope
                        .pointer_passthrough_targets
                        .iter()
                        .any(|target| is_descendant_or_self(tree, *id, *target))
            })
        {
            return None;
        }
        Some(SceneEvent::DismissRequested(DismissRequested {
            id: scope.root,
            source: DismissSource::OutsidePointer,
        }))
    }

    pub(super) fn remove_dismiss_scope_component(&mut self, id: ElementId) {
        if self.outside_click_scope == Some(id) {
            self.outside_click_scope = None;
        }
        for scope in &mut self.dismiss_scopes {
            if scope.restore_target == Some(id) {
                scope.restore_target = None;
            }
        }
        let Some(index) = self
            .dismiss_scopes
            .iter()
            .position(|scope| scope.root == id)
        else {
            return;
        };
        let (scope, was_top) = self.remove_dismiss_scope_at(index);
        if was_top {
            self.queue_dismiss_scope_restoration(scope);
        }
    }

    fn remove_dismiss_scope_at(&mut self, index: usize) -> (DismissScope, bool) {
        let was_top = index + 1 == self.dismiss_scopes.len();
        let scope = self.dismiss_scopes.remove(index);
        let descendant = self
            .dismiss_scopes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, candidate)| candidate.structural_ancestors.contains(&scope.root))
            .map(|(index, _)| index);
        if scope.options.restore_focus
            && let Some(index) = descendant
        {
            let next = &mut self.dismiss_scopes[index];
            // Preserve the original opener when an outer surface closes before its nested child.
            next.restore_target = scope.restore_target;
            next.restore_focus_visible = scope.restore_focus_visible;
            next.options.restore_focus = true;
        }
        for existing in &mut self.dismiss_scopes {
            existing
                .structural_ancestors
                .retain(|ancestor| *ancestor != scope.root);
        }
        (scope, was_top)
    }

    fn queue_dismiss_scope_restoration(&mut self, scope: DismissScope) {
        if scope.options.restore_focus {
            self.pending_focus_request = Some(FocusRequest::Restore {
                preferred: scope.restore_target,
                focus_visible: scope.restore_focus_visible,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use crate::{interaction::flags::Interaction, layout::visibility::Visibility};

    use super::*;

    fn visible() -> Visibility {
        Visibility {
            self_visible: Rc::new(Cell::new(true)).into(),
            parent_visible: Rc::new(Cell::new(true)),
        }
    }

    fn register(scene: &mut Scene, id: ElementId, interaction: Interaction) {
        scene.update(
            id,
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(interaction)),
            visible(),
        );
    }

    fn nested_tree() -> (LayoutTree, ElementId, ElementId, ElementId, ElementId) {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let outside = tree.new_leaf(Default::default()).unwrap();
        let outer = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outside, outer]).unwrap();
        tree.set_children(outer, &[inner]).unwrap();
        (tree, root, outside, outer, inner)
    }

    #[test]
    fn nested_scope_order_follows_tree_and_escape_targets_the_inner_surface() {
        let (tree, root, _, outer, inner) = nested_tree();
        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);

        // Activate in reverse callback order to exercise structural insertion.
        assert!(scene.activate_dismiss_scope(
            &tree,
            inner,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert!(scene.activate_dismiss_scope(
            &tree,
            outer,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert_eq!(
            scene.escape_dismiss_event(&tree),
            Some(SceneEvent::DismissRequested(DismissRequested {
                id: inner,
                source: DismissSource::Escape,
            }))
        );
    }

    #[test]
    fn top_scope_that_keeps_escape_open_does_not_dismiss_an_outer_scope() {
        let (tree, root, _, outer, inner) = nested_tree();
        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);
        assert!(scene.activate_dismiss_scope(
            &tree,
            outer,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert!(scene.activate_dismiss_scope(
            &tree,
            inner,
            DismissScopeOptions {
                dismiss_on_escape: false,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));

        assert_eq!(scene.escape_dismiss_event(&tree), None);
    }

    #[test]
    fn outside_press_dismisses_only_when_hit_path_leaves_the_active_scope() {
        let (tree, root, outside, outer, inner) = nested_tree();
        let mut scene = Scene::default();
        for id in [root, outside, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);
        assert!(scene.activate_dismiss_scope(
            &tree,
            outer,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));

        assert_eq!(scene.outside_dismiss_event(&tree, &[inner, outer]), None);
        assert_eq!(
            scene.outside_dismiss_event(&tree, &[outside, root]),
            Some(SceneEvent::DismissRequested(DismissRequested {
                id: outer,
                source: DismissSource::OutsidePointer,
            }))
        );
    }

    #[test]
    fn peer_pointer_target_passes_through_without_disabling_outside_dismissal() {
        let (mut tree, root, outside, menu, _) = nested_tree();
        let peer = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outside, menu, peer]).unwrap();
        let mut scene = Scene::default();
        for id in [root, outside, menu, peer] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);
        assert!(scene.activate_dismiss_scope(
            &tree,
            menu,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert!(scene.allow_dismiss_scope_pointer_target(menu, peer));
        assert_eq!(scene.outside_dismiss_event(&tree, &[peer, root]), None);
        assert_eq!(
            scene.outside_dismiss_event(&tree, &[outside, root]),
            Some(SceneEvent::DismissRequested(DismissRequested {
                id: menu,
                source: DismissSource::OutsidePointer,
            }))
        );
        assert!(scene.set_dismiss_scope_pointer_targets(menu, []));
        assert!(scene.outside_dismiss_event(&tree, &[peer, root]).is_some());
        assert!(scene.set_dismiss_scope_pointer_targets(menu, [peer]));
        assert!(scene.outside_dismiss_event(&tree, &[peer, root]).is_none());
        assert!(scene.deactivate_dismiss_scope(menu));
        assert!(scene.activate_dismiss_scope(
            &tree,
            menu,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert!(scene.outside_dismiss_event(&tree, &[peer, root]).is_some());
    }

    #[test]
    fn closing_a_scope_restores_the_focus_owner_captured_when_it_opened() {
        let (tree, root, outside, outer, _) = nested_tree();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, outer, Interaction::NONE);
        register(&mut scene, outside, Interaction::FOCUSABLE);
        scene.set_focus_root(root);
        scene.focused_component = Some(outside);

        assert!(scene.activate_dismiss_scope(
            &tree,
            outer,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        assert!(scene.deactivate_dismiss_scope(outer));
        assert!(matches!(
            scene.pending_focus_request,
            Some(FocusRequest::Restore {
                preferred: Some(id),
                ..
            }) if id == outside
        ));
    }

    #[test]
    fn outer_focus_restoration_survives_reverse_nested_close_order() {
        let (tree, root, outside, outer, inner) = nested_tree();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, outside, Interaction::FOCUSABLE);
        register(&mut scene, outer, Interaction::FOCUSABLE);
        register(&mut scene, inner, Interaction::NONE);
        scene.set_focus_root(root);
        scene.focused_component = Some(outside);
        assert!(scene.activate_dismiss_scope(
            &tree,
            outer,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        scene.focused_component = Some(outer);
        assert!(scene.activate_dismiss_scope(
            &tree,
            inner,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: false,
                ..Default::default()
            }
        ));

        assert!(scene.deactivate_dismiss_scope(outer));
        assert!(scene.pending_focus_request.is_none());
        assert!(scene.deactivate_dismiss_scope(inner));
        assert!(matches!(
            scene.pending_focus_request,
            Some(FocusRequest::Restore {
                preferred: Some(id),
                ..
            }) if id == outside
        ));
    }

    #[test]
    fn closing_an_unrelated_lower_scope_preserves_the_top_scope_restore_target() {
        let (mut tree, root, outside, first, _) = nested_tree();
        let second = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outside, first, second]).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, outside, Interaction::FOCUSABLE);
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, second, Interaction::NONE);
        scene.set_focus_root(root);
        scene.focused_component = Some(outside);
        assert!(scene.activate_dismiss_scope(
            &tree,
            first,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));
        scene.focused_component = Some(first);
        assert!(scene.activate_dismiss_scope(
            &tree,
            second,
            DismissScopeOptions {
                dismiss_on_escape: true,
                dismiss_on_outside_pointer: true,
                restore_focus: true,
                ..Default::default()
            }
        ));

        assert!(scene.deactivate_dismiss_scope(first));
        assert!(scene.pending_focus_request.is_none());
        assert!(scene.deactivate_dismiss_scope(second));
        assert!(matches!(
            scene.pending_focus_request,
            Some(FocusRequest::Restore {
                preferred: Some(id),
                ..
            }) if id == first
        ));
    }
    #[test]
    fn non_consuming_outside_dismissal_preserves_the_real_press_release_transaction() {
        let (tree, root, outside, popup, _) = nested_tree();
        for consume in [false, true] {
            let mut scene = Scene::default();
            register(&mut scene, root, Interaction::NONE);
            register(&mut scene, popup, Interaction::NONE);
            register(
                &mut scene,
                outside,
                Interaction::ACTIVATABLE | Interaction::PRESSABLE,
            );
            scene.set_focus_root(root);
            assert!(scene.activate_dismiss_scope(
                &tree,
                popup,
                DismissScopeOptions {
                    consume_outside_pointer: consume,
                    restore_focus: false,
                    ..Default::default()
                }
            ));
            let down = scene.handle_pointer_down(
                crate::input::MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &tree,
                &[outside, root],
            );
            if consume {
                assert!(matches!(down, SceneEvent::DismissRequested(_)));
            } else {
                assert!(matches!(down,SceneEvent::MultiEvent(ref events)
                    if matches!(events.first(),Some(SceneEvent::DismissRequested(_)))));
            }
            // Keep the scope mounted as a controlled/vetoed close does. Its release must still
            // belong to the original target, rather than depending on unmount timing.
            let up = scene.handle_mouse_up(
                crate::input::MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &[outside, root],
                None,
            );
            let activated = matches!(up,SceneEvent::MultiEvent(ref events)
                if events.iter().any(|event|matches!(event,SceneEvent::Activated(value) if value.id==outside)));
            assert_eq!(activated, !consume);
        }
    }
    #[test]
    fn click_dismissal_waits_for_a_matching_outside_release_and_cancels_drag_out_or_capture_loss() {
        use crate::{
            input::{ModifiersState, MouseButton},
            scene::event_ctx::DismissPointerEvent,
        };
        let (tree, root, outside, popup, inside) = nested_tree();
        let mut scene = Scene::default();
        for id in [root, outside, popup, inside] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);
        assert!(scene.activate_dismiss_scope(
            &tree,
            popup,
            DismissScopeOptions {
                outside_pointer_event: DismissPointerEvent::Click,
                consume_outside_pointer: false,
                ..Default::default()
            }
        ));
        assert!(!matches!(
            scene.handle_pointer_down(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside]
            ),
            SceneEvent::DismissRequested(_)
        ));
        assert!(matches!(
            scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside]
            ),
            SceneEvent::DismissRequested(_)
        ));
        scene.handle_pointer_down(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[inside, popup],
        );
        assert_eq!(
            scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside]
            ),
            SceneEvent::None
        );
        scene.handle_pointer_down(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[outside],
        );
        assert_eq!(
            scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[inside, popup]
            ),
            SceneEvent::None
        );
        scene.handle_pointer_down(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[outside],
        );
        scene.cancel_pointer_transactions();
        assert_eq!(
            scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside]
            ),
            SceneEvent::None
        );
    }

    #[test]
    fn click_dismissal_preserves_external_activation_and_cannot_leak_to_a_replaced_scope() {
        use crate::{
            input::{ModifiersState, MouseButton},
            scene::event_ctx::DismissPointerEvent,
        };
        let (tree, root, outside, popup, inside) = nested_tree();
        for consume in [false, true] {
            let mut scene = Scene::default();
            register(&mut scene, root, Interaction::NONE);
            register(&mut scene, popup, Interaction::NONE);
            register(
                &mut scene,
                outside,
                Interaction::ACTIVATABLE | Interaction::PRESSABLE,
            );
            scene.set_focus_root(root);
            let options = DismissScopeOptions {
                outside_pointer_event: DismissPointerEvent::Click,
                consume_outside_pointer: consume,
                restore_focus: false,
                ..Default::default()
            };
            scene.activate_dismiss_scope(&tree, popup, options);
            let down = scene.handle_pointer_down(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside],
            );
            assert!(
                matches!(down,SceneEvent::MultiEvent(ref events) if matches!(events.first(),Some(SceneEvent::MouseDown(_))))
            );
            let up = scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside],
            );
            let SceneEvent::MultiEvent(events) = up else {
                panic!("missing captured release")
            };
            assert!(matches!(
                events.first(),
                Some(SceneEvent::DismissRequested(_))
            ));
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, SceneEvent::MouseUp(_)))
            );
            assert_eq!(
                events
                    .iter()
                    .any(|event| matches!(event, SceneEvent::Activated(_))),
                !consume
            );
            scene.handle_pointer_down(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside],
            );
            scene.deactivate_dismiss_scope(popup);
            register(&mut scene, inside, Interaction::NONE);
            scene.activate_dismiss_scope(&tree, inside, options);
            let up = scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[outside],
            );
            assert!(
                matches!(up,SceneEvent::MultiEvent(ref events) if !events.iter().any(|event|matches!(event,SceneEvent::DismissRequested(_))))
            );
        }
    }
}
