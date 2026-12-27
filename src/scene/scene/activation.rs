//! Queue semantic activation without re-entering a live label/composite callback.
use super::{Scene, SceneEvent};
use crate::{
    ids::ElementId,
    interaction::{
        component_event::{Activated, ActivationSource},
        flags::Interaction,
    },
    layout::LayoutTree,
};
pub(super) struct Request {
    event: Activated,
    require_visible: bool,
    still_current: Option<Box<dyn FnOnce() -> bool>>,
}

impl Scene {
    pub(crate) fn keyboard_component_activation(
        &self,
        tree: &LayoutTree,
        id: ElementId,
    ) -> Option<Activated> {
        (self.focused_component == Some(id)
            && self.node_is_live_available(tree, id)
            && self.is_in_active_focus_scope(tree, id)
            && self
                .flags
                .get(&id)
                .is_some_and(|flags| flags.accepts(Interaction::ACTIVATABLE)))
        .then_some(Activated {
            id,
            source: ActivationSource::Keyboard,
        })
    }

    fn activation_target_is_available(&self, tree: &LayoutTree, request: &Request) -> bool {
        let id = request.event.id;
        let require_visible = request.require_visible;
        self.node_is_live_and_enabled(tree, id, require_visible)
            && self.is_in_active_pointer_scope(tree, id)
            && self.flags.get(&id).is_some_and(|flags| {
                if require_visible {
                    flags.accepts(Interaction::ACTIVATABLE)
                } else {
                    flags.accepts_enabled(Interaction::ACTIVATABLE)
                }
            })
    }

    pub(crate) fn request_activation(&mut self, tree: &LayoutTree, id: ElementId) -> bool {
        self.queue_activation(
            tree,
            Request {
                event: Activated {
                    id,
                    source: ActivationSource::Programmatic,
                },
                require_visible: true,
                still_current: None,
            },
        )
    }

    pub(crate) fn request_associated_activation(
        &mut self,
        tree: &LayoutTree,
        id: ElementId,
    ) -> bool {
        self.queue_activation(
            tree,
            Request {
                event: Activated {
                    id,
                    source: ActivationSource::Programmatic,
                },
                require_visible: false,
                still_current: None,
            },
        )
    }

    fn queue_activation(&mut self, tree: &LayoutTree, request: Request) -> bool {
        if !self.activation_target_is_available(tree, &request) {
            return false;
        }
        self.pending_activations.push_back(request);
        true
    }

    pub(crate) fn defer_keyboard_activation(
        &mut self,
        id: ElementId,
        still_current: impl FnOnce() -> bool + 'static,
    ) {
        self.pending_activations.push_back(Request {
            event: Activated {
                id,
                source: ActivationSource::Keyboard,
            },
            require_visible: true,
            still_current: Some(Box::new(still_current)),
        });
    }
    pub(super) fn has_pending_targeted_interaction_work(&self) -> bool {
        self.has_pending_focus_work() || !self.pending_activations.is_empty()
    }
    pub(super) fn has_pending_interaction_work(&self) -> bool {
        self.has_pending_targeted_interaction_work() || !self.pending_pointer_buttons.is_empty()
    }
    pub(crate) fn discard_pending_interaction_requests(&mut self) {
        self.discard_pending_focus_request();
        self.pending_activations.clear();
    }
    pub(crate) fn pending_interaction_requires_dispatch(&self, tree: &LayoutTree) -> bool {
        // Physical observers can clear paint state without a routed press owner or focus event.
        !self.pending_pointer_buttons.is_empty()
            || self.pending_focus_requires_dispatch(tree)
            || self.unavailable_focus_owner(tree).is_some()
            || self.pending_activations.iter().any(|request| {
                // Composites may queue a newly mounted option during layout. Give the
                // request its dispatch boundary even if that option ended up unavailable.
                request.event.source == ActivationSource::Keyboard
                    || self.activation_target_is_available(tree, request)
            })
    }
    pub(super) fn take_pending_interaction_event(
        &mut self,
        tree: &LayoutTree,
    ) -> Option<SceneEvent> {
        // Focus/blur callbacks commit first and may disable or remove the activation target.
        if self.has_pending_focus_work() {
            return self.take_pending_focus_event(tree);
        }
        while let Some(request) = self.pending_activations.pop_front() {
            if self.activation_target_is_available(tree, &request)
                && request.still_current.is_none_or(|guard| guard())
            {
                return Some(SceneEvent::Activated(request.event));
            }
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core::event::NO_BUBBLE, layout::visibility::Visibility};
    use std::{cell::Cell, rc::Rc};
    fn register(scene: &mut Scene, id: ElementId, interaction: Interaction) {
        scene.update(
            id,
            Rc::new(Cell::new(NO_BUBBLE)),
            Rc::new(Cell::new(interaction)),
            Visibility {
                self_visible: Rc::new(Cell::new(true)).into(),
                parent_visible: Rc::new(Cell::new(true)),
            },
        );
    }
    fn setup() -> (Scene, LayoutTree, ElementId, ElementId) {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let target = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[target]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(root);
        register(&mut scene, root, Interaction::NONE);
        register(
            &mut scene,
            target,
            Interaction::ACTIVATABLE | Interaction::FOCUSABLE,
        );
        (scene, tree, root, target)
    }
    #[test]
    fn component_only_keyboard_activation_does_not_queue_or_escape_focus_and_availability() {
        let (mut scene, mut tree, root, target) = setup();
        assert!(scene.keyboard_component_activation(&tree, target).is_none());
        scene.focused_component = Some(target);
        assert_eq!(
            scene.keyboard_component_activation(&tree, target),
            Some(Activated {
                id: target,
                source: ActivationSource::Keyboard
            })
        );
        assert!(scene.take_pending_interaction_event(&tree).is_none());
        scene
            .flags
            .get(&target)
            .unwrap()
            .interaction_flags
            .set(Interaction::FOCUSABLE);
        assert!(scene.keyboard_component_activation(&tree, target).is_none());
        scene
            .flags
            .get(&target)
            .unwrap()
            .interaction_flags
            .set(Interaction::FOCUSABLE | Interaction::ACTIVATABLE);
        scene.flags.get_mut(&target).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        assert!(scene.keyboard_component_activation(&tree, target).is_none());
        scene.flags.get_mut(&target).unwrap().visible.self_visible =
            Rc::new(Cell::new(true)).into();
        tree.set_children(root, &[]).unwrap();
        assert!(scene.keyboard_component_activation(&tree, target).is_none());
    }

    #[test]
    fn forwarded_activation_commits_after_focus_and_only_once() {
        let (mut scene, tree, _, target) = setup();
        assert!(scene.request_activation(&tree, target));
        assert!(scene.request_focus_with_visibility(&tree, target, false));
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        assert_eq!(scene.focused_component, None);
        assert!(matches!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Focused(_))
        ));
        assert_eq!(scene.focused_component, Some(target));
        assert!(
            matches!(scene.take_pending_interaction_event(&tree),Some(SceneEvent::Activated(Activated{id,source:ActivationSource::Programmatic})) if id==target)
        );
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
    }

    #[test]
    fn deferred_keyboard_activation_uses_the_live_option_without_transferring_focus() {
        let (mut scene, tree, root, target) = setup();
        scene.set_focused_state(root, true);
        assert!(scene.keyboard_component_activation(&tree, target).is_none());

        let current = Rc::new(Cell::new(true));
        let guard = current.clone();
        scene.defer_keyboard_activation(target, move || guard.get());
        current.set(false);
        scene.defer_keyboard_activation(target, || true);
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        assert_eq!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Activated(Activated {
                id: target,
                source: ActivationSource::Keyboard,
            }))
        );
        assert_eq!(scene.focused_component, Some(root));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
    }

    #[test]
    fn a_keyboard_request_commits_after_attachment_or_retires_without_dispatch() {
        let (mut scene, mut tree, root, target) = setup();
        tree.set_children(root, &[]).unwrap();
        scene.defer_keyboard_activation(target, || true);
        tree.set_children(root, &[target]).unwrap();
        assert!(matches!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Activated(Activated { id, source: ActivationSource::Keyboard }))
                if id == target
        ));

        scene.defer_keyboard_activation(target, || true);
        tree.set_children(root, &[]).unwrap();
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
        assert!(!scene.has_pending_interaction_work());
    }
    #[test]
    fn queued_activation_rechecks_disabled_hidden_detached_and_modal_ancestry() {
        let (mut scene, mut tree, root, target) = setup();
        assert!(scene.request_activation(&tree, target));
        scene
            .flags
            .get(&root)
            .unwrap()
            .interaction_flags
            .set(Interaction::DISABLED);
        assert!(!scene.request_activation(&tree, target));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
        scene
            .flags
            .get(&root)
            .unwrap()
            .interaction_flags
            .set(Interaction::NONE);
        assert!(scene.request_activation(&tree, target));
        scene.flags.get_mut(&target).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        assert!(!scene.pending_interaction_requires_dispatch(&tree));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
        scene.flags.get_mut(&target).unwrap().visible.self_visible =
            Rc::new(Cell::new(true)).into();
        assert!(scene.request_activation(&tree, target));
        tree.set_children(root, &[]).unwrap();
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
        assert!(!scene.request_activation(&tree, target));
        tree.set_children(root, &[target]).unwrap();
        let modal = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[target, modal]).unwrap();
        register(&mut scene, modal, Interaction::NONE);
        assert!(scene.activate_focus_scope(&tree, modal, None, true));
        assert!(!scene.request_activation(&tree, target));
    }
    #[test]
    fn associated_activation_accepts_hidden_controls_but_requires_enabled_ancestry_and_scope() {
        let (mut scene, mut tree, root, target) = setup();
        scene.flags.get_mut(&target).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        assert!(!scene.request_activation(&tree, target));
        assert!(scene.request_associated_activation(&tree, target));
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        assert!(matches!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Activated(Activated { id, source: ActivationSource::Programmatic }))
                if id == target
        ));

        assert!(scene.request_associated_activation(&tree, target));
        let root_flags = scene.flags.get(&root).unwrap().interaction_flags.clone();
        root_flags.set(Interaction::DISABLED);
        assert!(scene.take_pending_interaction_event(&tree).is_none());
        assert!(!scene.request_associated_activation(&tree, target));
        root_flags.set(Interaction::NONE);
        tree.set_children(root, &[]).unwrap();
        assert!(!scene.request_associated_activation(&tree, target));

        let modal = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[target, modal]).unwrap();
        register(&mut scene, modal, Interaction::NONE);
        assert!(scene.activate_focus_scope(&tree, modal, None, true));
        assert!(!scene.request_associated_activation(&tree, target));
    }

    #[test]
    fn failed_transactions_discard_focus_and_forwarded_activation_together() {
        let (mut scene, tree, _, target) = setup();
        assert!(scene.request_focus_with_visibility(&tree, target, true));
        assert!(scene.request_activation(&tree, target));
        let result: Result<(), ()> =
            super::super::transaction::cancel_interaction_requests_on_error(&mut scene, Err(()));
        assert_eq!(result, Err(()));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
    }
    #[test]
    fn activation_without_focus_and_after_a_noop_focus_request_remains_valid() {
        let (mut scene, tree, _, target) = setup();
        scene
            .flags
            .get(&target)
            .unwrap()
            .interaction_flags
            .set(Interaction::ACTIVATABLE | Interaction::FOCUS_PRESERVING);
        assert!(!scene.request_focus_with_visibility(&tree, target, true));
        assert!(scene.request_activation(&tree, target));
        assert!(matches!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Activated(_))
        ));
        scene
            .flags
            .get(&target)
            .unwrap()
            .interaction_flags
            .set(Interaction::ACTIVATABLE | Interaction::FOCUSABLE);
        scene.set_focused_state(target, false);
        assert!(scene.request_focus_with_visibility(&tree, target, false));
        assert!(scene.request_activation(&tree, target));
        assert_eq!(scene.take_pending_interaction_event(&tree), None);
        assert!(scene.has_pending_interaction_work());
        assert!(matches!(
            scene.take_pending_interaction_event(&tree),
            Some(SceneEvent::Activated(_))
        ));
    }
}
