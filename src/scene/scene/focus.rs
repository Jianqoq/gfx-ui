#[cfg(test)]
use super::transaction::{
    InteractionDrainBudget, MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION,
    cancel_interaction_requests_on_error,
};
use super::{Scene, SceneEvent, collapse_events, focus_scope::is_descendant_or_self};
use crate::{
    core::id::ElementId,
    interaction::{
        component_event::{Activated, ActivationSource, Blurred, FocusOrigin, Focused},
        flags::Interaction,
    },
    layout::LayoutTree,
    window::platform_window::PlatformWindow,
};

#[derive(Clone, Copy)]
pub(super) struct TabCandidate {
    pub id: ElementId,
    pub tab_stop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FocusRequest {
    Focus {
        id: ElementId,
        focus_visible: bool,
    },
    /// Entry belongs to a live scope, unlike an explicit application focus request. Exit-start
    /// can retire this automatic work without discarding a later user-authored focus/clear.
    ScopeEntry {
        root: ElementId,
        target: Option<ElementId>,
        focus_visible: bool,
    },
    /// Resolve the preferred owner and active-scope fallback at dispatch time. Component removal
    /// has no live tree while Scene state is being cleaned, so eager validation would be stale.
    Restore {
        preferred: Option<ElementId>,
        focus_visible: bool,
    },
    Clear,
}

impl Scene {
    pub(crate) fn set_focus_root(&mut self, root: ElementId) {
        self.focus_root = Some(root);
    }

    /// Resolve the command bubbling target and modal boundary from committed focus state.
    pub(crate) fn command_route(
        &self,
        tree: &LayoutTree,
        preferred_target: Option<ElementId>,
    ) -> Option<(ElementId, ElementId)> {
        let root = self.focus_root.filter(|root| tree.has_node(*root))?;
        let boundary = self.active_focus_scope_root(tree).unwrap_or(root);
        let target = preferred_target
            .filter(|target| is_descendant_or_self(tree, *target, boundary))
            .unwrap_or(boundary);
        Some((target, boundary))
    }

    pub(super) fn replace_focused_component(
        &mut self,
        target: Option<ElementId>,
    ) -> Option<ElementId> {
        if self.focused_component != target {
            // Moving focus cancels an in-flight Space activation instead of transferring the
            // eventual key release to a different control.
            self.space_activation_target = None;
            self.retire_preserved_focus();
            self.focus_visible = false;
        }
        std::mem::replace(&mut self.focused_component, target)
    }

    pub(crate) fn set_focused_state(&mut self, id: ElementId, focus_visible: bool) {
        if self.focused_component != Some(id) {
            self.replace_focused_component(Some(id));
        }
        self.focus_visible = focus_visible;
    }

    pub(crate) fn acknowledge_blurred(&mut self, id: ElementId) {
        if self.focused_component == Some(id) {
            self.replace_focused_component(None);
        }
    }

    pub fn is_focused(&self, id: ElementId) -> bool {
        self.focused_component == Some(id)
    }

    pub(crate) fn request_focus_with_visibility(
        &mut self,
        tree: &LayoutTree,
        id: ElementId,
        focus_visible: bool,
    ) -> bool {
        if !self.focus_target_is_available(tree, id) {
            return false;
        }
        self.pending_focus_request = Some(FocusRequest::Focus { id, focus_visible });
        true
    }

    /// Validate focus against the live hierarchy instead of the propagated visibility cache.
    pub(super) fn focus_target_is_available(&self, tree: &LayoutTree, id: ElementId) -> bool {
        if !self.node_is_live_available(tree, id) {
            return false;
        }
        if let Some(scope) = self.active_focus_request_scope_root(tree)
            && !is_descendant_or_self(tree, id, scope)
        {
            return false;
        }
        let Some(target) = self.flags.get(&id) else {
            return false;
        };
        let interaction = target.interaction_flags.get();
        interaction.contains(Interaction::FOCUSABLE)
    }

    pub(super) fn node_is_live_available(&self, tree: &LayoutTree, id: ElementId) -> bool {
        let Some(root) = self.focus_root else {
            return false;
        };
        if !tree.has_node(root) {
            return false;
        }
        let Ok(node) = tree.node(id) else {
            return false;
        };
        for node in node.ancestors() {
            let id = node.id();
            if self.presentation_only.contains(&id) {
                return false;
            }
            if !self.flags.get(&id).is_some_and(|flags| {
                flags.visible.get_self_visible() && flags.interaction_flags.get().is_enabled()
            }) {
                return false;
            }
            if id == root {
                return true;
            }
        }
        false
    }

    pub(crate) fn command_owner_is_available(&self, tree: &LayoutTree, id: ElementId) -> bool {
        self.node_is_live_available(tree, id)
    }

    /// Clear a retained raw-input owner that is no longer a live focus target. The normal blur
    /// event keeps component state and callbacks synchronized with the Scene owner.
    pub(crate) fn take_unavailable_focus_event(&mut self, tree: &LayoutTree) -> Option<SceneEvent> {
        let id = self.focused_component?;
        if self.retained_focus_target_is_available(tree, id) {
            return None;
        }
        self.replace_focused_component(None);
        Some(SceneEvent::Blurred(Blurred {
            id,
            x: self.mouse_position.0,
            y: self.mouse_position.1,
        }))
    }

    pub(crate) fn request_clear_focus(&mut self) -> bool {
        if self.focused_component.is_none()
            && !matches!(
                self.pending_focus_request,
                Some(
                    FocusRequest::Focus { .. }
                        | FocusRequest::ScopeEntry { .. }
                        | FocusRequest::Restore { .. }
                )
            )
        {
            return false;
        }
        self.pending_focus_request = Some(FocusRequest::Clear);
        true
    }

    /// Discard only deferred work from a failed transaction; already committed ownership remains.
    pub(crate) fn discard_pending_focus_request(&mut self) {
        self.pending_focus_request = None;
    }

    pub(super) fn has_pending_focus_work(&self) -> bool {
        self.pending_focus_request.is_some()
            || !self.pending_focus_cleanup_events.is_empty()
            || self.pending_pointer_cursor_reset
    }

    pub(super) fn reset_pending_native_cursor(&mut self, window: &PlatformWindow) {
        if self.pending_pointer_cursor_reset {
            window.set_cursor(crate::input::CursorIcon::Default);
            self.pending_pointer_cursor_reset = false;
        }
    }

    /// Deferred focus and scope cleanup are a rendering barrier because their callbacks may
    /// change pixels.
    pub(crate) fn pending_focus_requires_dispatch(&self, tree: &LayoutTree) -> bool {
        if !self.pending_focus_cleanup_events.is_empty() || self.pending_pointer_cursor_reset {
            return true;
        }
        match self.pending_focus_request {
            Some(FocusRequest::Focus { id, focus_visible }) => {
                self.focus_target_is_available(tree, id)
                    && (self.focused_component != Some(id) || self.focus_visible != focus_visible)
            }
            Some(FocusRequest::ScopeEntry {
                root,
                target,
                focus_visible,
            }) => {
                self.top_focus_scope_root(tree) == Some(root)
                    && match target {
                        Some(id) => {
                            self.focus_target_is_available(tree, id)
                                && (self.focused_component != Some(id)
                                    || self.focus_visible != focus_visible)
                        }
                        None => self.focused_component.is_some(),
                    }
            }
            Some(FocusRequest::Restore {
                preferred,
                focus_visible,
            }) => match self.focus_scope_restore_target(tree, preferred) {
                Some(id) => {
                    self.focused_component != Some(id) || self.focus_visible != focus_visible
                }
                None => self.focused_component.is_some(),
            },
            Some(FocusRequest::Clear) => self.focused_component.is_some(),
            None => false,
        }
    }

    pub(super) fn take_pending_focus_event(&mut self, tree: &LayoutTree) -> Option<SceneEvent> {
        let mut events = std::mem::take(&mut self.pending_focus_cleanup_events);
        if let Some(request) = self.pending_focus_request.take() {
            let event = match request {
                FocusRequest::Focus { id, focus_visible } => {
                    if self.focus_target_is_available(tree, id) {
                        collapse_events(self.focus_events(
                            tree,
                            id,
                            focus_visible,
                            FocusOrigin::Programmatic,
                        ))
                    } else {
                        SceneEvent::None
                    }
                }
                FocusRequest::ScopeEntry {
                    root,
                    target,
                    focus_visible,
                } => {
                    if self.top_focus_scope_root(tree) != Some(root) {
                        SceneEvent::None
                    } else if let Some(id) = target {
                        if self.focus_target_is_available(tree, id) {
                            collapse_events(self.focus_events(
                                tree,
                                id,
                                focus_visible,
                                FocusOrigin::ScopeEntry,
                            ))
                        } else {
                            SceneEvent::None
                        }
                    } else {
                        self.clear_focus_event()
                    }
                }
                FocusRequest::Restore {
                    preferred,
                    focus_visible,
                } => self
                    .focus_scope_restore_target(tree, preferred)
                    .map(|id| {
                        collapse_events(self.focus_events(
                            tree,
                            id,
                            focus_visible,
                            FocusOrigin::Restoration,
                        ))
                    })
                    .unwrap_or_else(|| self.clear_focus_event()),
                FocusRequest::Clear => self.clear_focus_event(),
            };
            match event {
                SceneEvent::None => {}
                SceneEvent::MultiEvent(mut focus_events) => events.append(&mut focus_events),
                event => events.push(event),
            }
        }
        match collapse_events(events) {
            SceneEvent::None => None,
            event => Some(event),
        }
    }

    fn clear_focus_event(&mut self) -> SceneEvent {
        self.replace_focused_component(None)
            .map(|id| {
                SceneEvent::Blurred(Blurred {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                })
            })
            .unwrap_or(SceneEvent::None)
    }

    /// Change both focus ownership and its visible-focus modality.
    pub(super) fn focus_events(
        &mut self,
        tree: &LayoutTree,
        target: ElementId,
        focus_visible: bool,
        origin: FocusOrigin,
    ) -> Vec<SceneEvent> {
        if self.focused_component == Some(target) {
            if self.focus_visible == focus_visible {
                return Vec::new();
            }
            self.focus_visible = focus_visible;
            return vec![SceneEvent::Focused(Focused {
                id: target,
                related_target: Some(target),
                origin,
                focus_visible,
            })];
        }

        let dismiss = self.focus_out_dismiss_event(tree, self.focused_component, target, origin);
        let mut events = Vec::with_capacity(2 + usize::from(dismiss.is_some()));
        let previous = self.replace_focused_component(Some(target));
        if let Some(previous) = previous {
            events.push(SceneEvent::Blurred(Blurred {
                id: previous,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
            }));
        }
        self.focus_visible = focus_visible;
        events.push(SceneEvent::Focused(Focused {
            id: target,
            related_target: previous,
            origin,
            focus_visible,
        }));
        // Focus ownership and ordinary cleanup are committed first. The owner can then decide
        // whether this real transition closes its surface, without another focus request.
        events.extend(dismiss);
        events
    }

    pub(crate) fn move_focus(
        &mut self,
        tree: &LayoutTree,
        root: ElementId,
        reverse: bool,
    ) -> crate::errors::Result<SceneEvent> {
        let root = self.active_tab_scope_root(tree).unwrap_or(root);
        let mut traversal = vec![root];
        let mut focusable = Vec::new();
        while let Some(id) = traversal.pop() {
            // Prune unavailable ancestry before descending. Structural nodes need no interaction
            // registration; their registered visibility/availability still governs descendants.
            if self.flags.get(&id).is_some_and(|flags| {
                !flags.visible.get_self_visible() || !flags.interaction_flags.get().is_enabled()
            }) {
                continue;
            }
            if let Some(flags) = self.flags.get(&id)
                && flags.accepts(Interaction::FOCUSABLE)
            {
                focusable.push(TabCandidate {
                    id,
                    tab_stop: !flags
                        .interaction_flags
                        .get()
                        .contains(Interaction::SKIP_TAB),
                });
            }
            traversal.extend(tree.children(id)?.into_iter().rev());
        }
        self.project_tab_order(tree, &mut focusable);
        let mut anchor = None;
        let mut sequential = 0;
        focusable.retain(|candidate| {
            if self.focused_component == Some(candidate.id) {
                anchor = Some((sequential, candidate.tab_stop));
            }
            if candidate.tab_stop {
                sequential += 1;
            }
            candidate.tab_stop
        });
        if focusable.is_empty() {
            if self.active_focus_scope_root(tree) == Some(root)
                && self.focus_target_is_available(tree, root)
            {
                return Ok(collapse_events(self.focus_events(
                    tree,
                    root,
                    true,
                    FocusOrigin::KeyboardNavigation { reverse },
                )));
            }
            // Dynamic state can invalidate the current focus between key events. Clear it so raw
            // keyboard and IME input cannot retain a stale target.
            return Ok(self
                .replace_focused_component(None)
                .map(|id| {
                    SceneEvent::Blurred(Blurred {
                        id,
                        x: self.mouse_position.0,
                        y: self.mouse_position.1,
                    })
                })
                .unwrap_or(SceneEvent::None));
        }

        // A roving member may own focus while excluded from Tab. Continue from its real
        // layout position, rather than restarting at the first/last element in the scope.
        let target = match anchor {
            Some((index, _)) if reverse => {
                focusable[(index + focusable.len() - 1) % focusable.len()].id
            }
            Some((index, included)) => {
                focusable[(index + usize::from(included)) % focusable.len()].id
            }
            None if reverse => focusable.last().expect("focusable is not empty").id,
            None => focusable[0].id,
        };
        Ok(collapse_events(
            self.tab_focus_events(tree, target, reverse),
        ))
    }

    pub(crate) fn keyboard_activation_for(
        &self,
        id: ElementId,
        key: &crate::input::Key,
    ) -> Option<Activated> {
        if self.focused_component != Some(id) {
            return None;
        }
        self.flags
            .get(&id)
            .filter(|flags| {
                flags.accepts(Interaction::ACTIVATABLE)
                    && flags.interaction_flags.get().allows_activation_key(key)
            })
            .map(|_| Activated {
                id,
                source: ActivationSource::Keyboard,
            })
    }

    pub(crate) fn focused_element_captures_keys(&self, id: ElementId) -> bool {
        self.focused_component == Some(id)
            && self
                .flags
                .get(&id)
                .is_some_and(|flags| flags.accepts(Interaction::KEY_CAPTURE))
    }

    pub(crate) fn focused_element_captures_tab(&self, id: ElementId) -> bool {
        self.focused_component == Some(id)
            && self
                .flags
                .get(&id)
                .is_some_and(|flags| flags.accepts(Interaction::TAB_CAPTURE))
    }

    pub(crate) fn capture_space_activation_for(&mut self, target: Option<ElementId>) {
        self.space_activation_target = target
            .and_then(|id| {
                self.keyboard_activation_for(
                    id,
                    &crate::input::Key::Named(crate::input::NamedKey::Space),
                )
            })
            .map(|event| event.id);
    }

    pub(crate) fn take_space_activation_target(&mut self) -> Option<ElementId> {
        self.space_activation_target.take()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn focus_deliveries_keep_transfer_provenance_separate_from_visible_modality_updates() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let a = tree.new_leaf(Default::default()).unwrap();
        let b = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[a, b]).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, a, Interaction::FOCUSABLE);
        register(&mut scene, b, Interaction::FOCUSABLE);
        let first = scene.focus_events(&tree, a, true, FocusOrigin::Programmatic);
        let SceneEvent::Focused(event) = first.last().unwrap() else {
            panic!("focus event missing")
        };
        assert_eq!(event.related_target, None);
        let transfer = scene.focus_events(&tree, b, false, FocusOrigin::Pointer);
        let SceneEvent::Focused(event) = transfer.last().unwrap() else {
            panic!("focus event missing")
        };
        assert_eq!(event.related_target, Some(a));
        let modality = scene.focus_events(&tree, b, true, FocusOrigin::Programmatic);
        let SceneEvent::Focused(event) = modality.last().unwrap() else {
            panic!("focus event missing")
        };
        assert_eq!(
            event.related_target,
            Some(b),
            "modality alone is not another focus transfer"
        );
        assert!(
            scene
                .focus_events(&tree, b, true, FocusOrigin::Programmatic)
                .is_empty()
        );
    }

    use std::{cell::Cell, rc::Rc};

    use super::*;
    use crate::{
        input::{CursorIcon, ModifiersState, MouseButton},
        interaction::component_event::{DismissRequested, DismissSource, HoveredOut, MouseDown},
        layout::visibility::Visibility,
    };

    fn make_id(value: u64) -> ElementId {
        ElementId::new(value)
    }

    fn visible() -> Visibility {
        Visibility {
            self_visible: Rc::new(Cell::new(true)).into(),
            parent_visible: Rc::new(Cell::new(true)),
        }
    }

    fn register(scene: &mut Scene, id: ElementId, interaction: Interaction) {
        register_enabled(scene, id, interaction, true);
    }

    fn register_enabled(
        scene: &mut Scene,
        id: ElementId,
        mut interaction: Interaction,
        enabled: bool,
    ) {
        interaction.set_enabled(enabled);
        scene.update(
            id,
            Rc::new(Cell::new(0u32)),
            Rc::new(Cell::new(interaction)),
            visible(),
        );
    }

    fn flat_focus_tree(scene: &mut Scene, target_count: usize) -> (LayoutTree, Vec<ElementId>) {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let targets = (0..target_count)
            .map(|_| tree.new_leaf(Default::default()).unwrap())
            .collect::<Vec<_>>();
        tree.set_children(root, &targets).unwrap();
        register(scene, root, Interaction::NONE);
        scene.set_focus_root(root);
        (tree, targets)
    }

    fn nested_focus_tree(scene: &mut Scene) -> (LayoutTree, ElementId, ElementId, ElementId) {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let parent = tree.new_leaf(Default::default()).unwrap();
        let child = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[parent]).unwrap();
        tree.set_children(parent, &[child]).unwrap();
        register(scene, root, Interaction::NONE);
        register(scene, parent, Interaction::NONE);
        register(scene, child, Interaction::FOCUSABLE);
        scene.set_focus_root(root);
        (tree, root, parent, child)
    }

    #[test]
    fn command_route_uses_focused_target_and_active_modal_boundary() {
        let mut scene = Scene::default();
        let (tree, root, dialog, child) = nested_focus_tree(&mut scene);
        scene.set_focused_state(child, true);
        assert_eq!(scene.command_route(&tree, Some(child)), Some((child, root)));

        assert!(scene.activate_focus_scope(&tree, dialog, Some(child), true));
        assert_eq!(
            scene.command_route(&tree, Some(child)),
            Some((child, dialog))
        );
        // A stale target outside the active modal cannot escape the modal command route.
        assert_eq!(
            scene.command_route(&tree, Some(root)),
            Some((dialog, dialog))
        );
    }

    #[test]
    fn space_release_cannot_transfer_activation_after_focus_moves() {
        let mut scene = Scene::default();
        let first = make_id(44);
        let second = make_id(45);
        let interaction = Interaction::FOCUSABLE | Interaction::ACTIVATABLE;
        register(&mut scene, first, interaction);
        register(&mut scene, second, interaction);
        scene.set_focused_state(first, true);
        scene.capture_space_activation_for(Some(first));

        scene.set_focused_state(second, true);

        assert_eq!(scene.take_space_activation_target(), None);
        assert_eq!(
            scene
                .keyboard_activation_for(
                    second,
                    &crate::input::Key::Named(crate::input::NamedKey::Enter)
                )
                .map(|event| event.id),
            Some(second)
        );
    }

    #[test]
    fn per_control_activation_keys_preserve_focus_pointer_and_space_transactions() {
        use crate::input::{Key, NamedKey};
        use crate::interaction::ActivationKeys;
        let mut tree = LayoutTree::new();
        let control = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        register(
            &mut scene,
            control,
            Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
        );
        scene.set_focused_state(control, true);
        for (keys, enter, space) in [
            (ActivationKeys::EnterAndSpace, true, true),
            (ActivationKeys::Space, false, true),
            (ActivationKeys::Enter, true, false),
            (ActivationKeys::None, false, false),
        ] {
            let flags = &scene.flags[&control].interaction_flags;
            let mut interaction = flags.get();
            interaction.set_activation_keys(keys);
            flags.set(interaction);
            assert_eq!(
                scene
                    .keyboard_activation_for(control, &Key::Named(NamedKey::Enter))
                    .is_some(),
                enter
            );
            assert_eq!(
                scene
                    .keyboard_activation_for(control, &Key::Named(NamedKey::Space))
                    .is_some(),
                space
            );
            assert!(scene.flags[&control].accepts(Interaction::ACTIVATABLE));
            assert!(scene.flags[&control].accepts(Interaction::FOCUSABLE));
            scene.capture_space_activation_for(Some(control));
            assert_eq!(
                scene.take_space_activation_target(),
                space.then_some(control)
            );
        }
    }

    #[test]
    fn space_release_without_a_matching_press_has_no_activation_target() {
        let mut scene = Scene::default();
        let button = make_id(46);
        register(
            &mut scene,
            button,
            Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
        );
        scene.set_focused_state(button, true);

        assert_eq!(scene.take_space_activation_target(), None);
    }

    #[test]
    fn focus_navigation_uses_depth_first_layout_order_and_skips_unavailable_nodes() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let first = tree.new_leaf(Default::default()).unwrap();
        let group = tree.new_leaf(Default::default()).unwrap();
        let nested = tree.new_leaf(Default::default()).unwrap();
        let hidden = tree.new_leaf(Default::default()).unwrap();
        let disabled = tree.new_leaf(Default::default()).unwrap();
        let last = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[first, group, hidden, disabled, last])
            .unwrap();
        tree.set_children(group, &[nested]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, nested, Interaction::FOCUSABLE);
        register(&mut scene, hidden, Interaction::FOCUSABLE);
        scene.flags.get_mut(&hidden).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        register_enabled(&mut scene, disabled, Interaction::FOCUSABLE, false);
        register(&mut scene, last, Interaction::FOCUSABLE);

        assert_eq!(
            scene.move_focus(&tree, root, false).unwrap().id(),
            Some(first)
        );
        assert_eq!(scene.move_focus(&tree, root, false).unwrap().id(), None);
        assert_eq!(scene.focused_component, Some(nested));
        assert_eq!(scene.move_focus(&tree, root, false).unwrap().id(), None);
        assert_eq!(scene.focused_component, Some(last));
        assert_eq!(scene.move_focus(&tree, root, true).unwrap().id(), None);
        assert_eq!(scene.focused_component, Some(nested));
    }

    #[test]
    fn tab_reveals_focus_when_the_only_target_was_pointer_focused() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let only = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[only]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, only, Interaction::FOCUSABLE);
        assert_eq!(
            scene.focus_events(&tree, only, false, FocusOrigin::Pointer),
            vec![SceneEvent::Focused(Focused {
                id: only,
                related_target: None,
                origin: FocusOrigin::Pointer,
                focus_visible: false,
            })]
        );

        // Regression: Tab must report the modality change even though focus stays on the same ID,
        // otherwise a one-control window can never reveal its keyboard focus indicator.
        assert_eq!(
            scene.move_focus(&tree, root, false).unwrap(),
            SceneEvent::Focused(Focused {
                id: only,
                related_target: Some(only),
                origin: FocusOrigin::KeyboardNavigation { reverse: false },
                focus_visible: true,
            })
        );
        assert_eq!(scene.focused_component, Some(only));
        assert!(scene.focus_visible);
    }

    #[test]
    fn pointer_refocus_hides_keyboard_focus_without_a_blur() {
        let tree = LayoutTree::new();
        let mut scene = Scene::default();
        let button = make_id(47);
        register(&mut scene, button, Interaction::FOCUSABLE);
        scene.set_focused_state(button, true);
        assert!(scene.focus_visible);

        assert_eq!(
            scene.focus_events(&tree, button, false, FocusOrigin::Pointer),
            vec![SceneEvent::Focused(Focused {
                id: button,
                related_target: Some(button),
                origin: FocusOrigin::Pointer,
                focus_visible: false,
            })]
        );
        assert_eq!(scene.focused_component, Some(button));
        assert!(!scene.focus_visible);
        assert!(
            scene
                .focus_events(&tree, button, false, FocusOrigin::Pointer)
                .is_empty()
        );
    }

    #[test]
    fn programmatic_focus_emits_blur_and_visible_focus_once_dispatched() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 2);
        let [first, second] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, second, Interaction::FOCUSABLE);
        scene.set_mouse_position((12.0, 14.0));
        scene.focus_events(&tree, first, false, FocusOrigin::Pointer);

        assert!(scene.request_focus_with_visibility(&tree, second, true));
        assert_eq!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(vec![
                SceneEvent::Blurred(Blurred {
                    id: first,
                    x: 12.0,
                    y: 14.0,
                }),
                SceneEvent::Focused(Focused {
                    id: second,
                    related_target: Some(first),
                    origin: FocusOrigin::Programmatic,
                    focus_visible: true,
                }),
            ]))
        );
        assert_eq!(scene.focused_component, Some(second));
        assert!(scene.focus_visible);
        assert_eq!(scene.take_pending_focus_event(&tree), None);
    }

    #[test]
    fn virtualized_focus_transfer_preserves_pointer_modality() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 2);
        let [recycled_slot, rebound_slot] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, recycled_slot, Interaction::FOCUSABLE);
        register(&mut scene, rebound_slot, Interaction::FOCUSABLE);
        scene.focus_events(&tree, recycled_slot, false, FocusOrigin::Pointer);

        // Regression: moving a logical item between virtualized element slots must not turn
        // pointer focus into keyboard focus and briefly reveal a focus ring.
        assert!(scene.request_focus_with_visibility(&tree, rebound_slot, false));
        assert_eq!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(vec![
                SceneEvent::Blurred(Blurred {
                    id: recycled_slot,
                    x: 0.0,
                    y: 0.0,
                }),
                SceneEvent::Focused(Focused {
                    id: rebound_slot,
                    related_target: Some(recycled_slot),
                    origin: FocusOrigin::Programmatic,
                    focus_visible: false,
                }),
            ]))
        );
        assert_eq!(scene.focused_component, Some(rebound_slot));
        assert!(!scene.focus_visible);
    }

    #[test]
    fn retained_closing_surface_rejects_focus_through_its_disabled_parent() {
        let mut scene = Scene::default();
        let (tree, _root, parent, child) = nested_focus_tree(&mut scene);
        assert!(scene.focus_target_is_available(&tree, child));
        register_enabled(&mut scene, parent, Interaction(0), false);
        assert!(!scene.focus_target_is_available(&tree, child));
        assert!(!scene.request_focus_with_visibility(&tree, child, true));
    }

    #[test]
    fn programmatic_focus_rejects_non_focusable_hidden_and_disabled_targets() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 3);
        let [plain, hidden, disabled] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, plain, Interaction::ACTIVATABLE);
        register(&mut scene, hidden, Interaction::FOCUSABLE);
        scene.flags.get_mut(&hidden).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        register_enabled(&mut scene, disabled, Interaction::FOCUSABLE, false);

        assert!(!scene.request_focus_with_visibility(&tree, plain, true));
        assert!(!scene.request_focus_with_visibility(&tree, hidden, true));
        assert!(!scene.request_focus_with_visibility(&tree, disabled, true));
        assert_eq!(scene.take_pending_focus_event(&tree), None);
        assert_eq!(scene.focused_component, None);
    }

    #[test]
    fn programmatic_focus_uses_live_ancestor_visibility_before_layout_propagates_it() {
        let mut scene = Scene::default();
        let (tree, _root, parent, child) = nested_focus_tree(&mut scene);
        let child_visibility = scene.flags.get(&child).unwrap().visible.clone();
        let parent_visible = Rc::new(Cell::new(true));
        scene.flags.get_mut(&parent).unwrap().visible.self_visible = parent_visible.clone().into();

        // Regression: `parent_visible` is updated only by the next layout pass. Hiding a parent
        // and focusing its child in one callback must use the parent's current reactive value.
        assert!(child_visibility.get_parent_visible());
        parent_visible.set(false);
        assert!(!scene.request_focus_with_visibility(&tree, child, true));

        // The inverse stale-cache state occurs when a parent is shown. A now-visible child should
        // be focusable immediately instead of waiting for layout to copy the ancestor state down.
        parent_visible.set(true);
        child_visibility.parent_visible.set(false);
        assert!(scene.request_focus_with_visibility(&tree, child, true));
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Focused(Focused { id, .. })) if id == child
        ));
    }

    #[test]
    fn raw_input_clears_focus_after_an_ancestor_becomes_hidden() {
        let mut scene = Scene::default();
        let (tree, _root, parent, child) = nested_focus_tree(&mut scene);
        scene.set_mouse_position((18.0, 24.0));
        scene.set_focused_state(child, true);
        scene.capture_space_activation_for(Some(child));

        scene.flags.get_mut(&parent).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();

        // Regression: raw keyboard and IME dispatch used only the retained focus ID. A hidden
        // Slider therefore continued changing from Arrow keys even though it was no longer an
        // available input target. Returning Blur also tells UI to suppress this originating input.
        assert_eq!(
            scene.take_unavailable_focus_event(&tree),
            Some(SceneEvent::Blurred(Blurred {
                id: child,
                x: 18.0,
                y: 24.0,
            }))
        );
        assert_eq!(scene.focused_component, None);
        assert_eq!(scene.take_space_activation_target(), None);
        assert_eq!(scene.take_unavailable_focus_event(&tree), None);
    }

    #[test]
    fn detached_focus_target_is_rejected_and_existing_focus_is_blurred() {
        let mut scene = Scene::default();
        let (mut tree, root, _parent, child) = nested_focus_tree(&mut scene);
        tree.set_children(root, &[]).unwrap();

        // Regression: Taffy retains detached nodes, so existence plus a locally visible ancestor
        // chain is insufficient. Focus is valid only while that chain reaches the active UI root.
        assert!(!scene.request_focus_with_visibility(&tree, child, true));

        scene.set_focused_state(child, true);
        assert!(matches!(
            scene.take_unavailable_focus_event(&tree),
            Some(SceneEvent::Blurred(Blurred { id, .. })) if id == child
        ));
        assert_eq!(scene.focused_component, None);
    }

    #[test]
    fn pending_programmatic_focus_is_cancelled_when_an_ancestor_hides_before_commit() {
        let mut scene = Scene::default();
        let (tree, _root, parent, child) = nested_focus_tree(&mut scene);

        assert!(scene.request_focus_with_visibility(&tree, child, true));
        scene.flags.get_mut(&parent).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();

        // Availability must be checked again at the renderer barrier and at commit because state
        // may change after the request was queued.
        assert!(!scene.pending_focus_requires_dispatch(&tree));
        assert_eq!(scene.take_pending_focus_event(&tree), None);
        assert_eq!(scene.focused_component, None);
    }

    #[test]
    fn programmatic_focus_requests_coalesce_and_clear_cancels_the_pending_target() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 3);
        let [first, second, third] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, second, Interaction::FOCUSABLE);
        register(&mut scene, third, Interaction::FOCUSABLE);
        scene.focus_events(&tree, first, true, FocusOrigin::Pointer);

        assert!(scene.request_focus_with_visibility(&tree, second, true));
        assert!(scene.request_focus_with_visibility(&tree, third, true));
        assert!(scene.request_clear_focus());
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Blurred(Blurred { id, .. })) if id == first
        ));
        assert_eq!(scene.focused_component, None);
        assert_eq!(scene.take_pending_focus_event(&tree), None);
    }

    #[test]
    fn frame_recording_waits_only_for_observable_focus_transitions() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 2);
        let [first, second] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, second, Interaction::FOCUSABLE);
        scene.set_focused_state(first, false);

        // An idempotent request has no callbacks or pixel changes, so it must not create a render
        // retry loop when a persistent layout hook repeats it on every pass.
        assert!(scene.request_focus_with_visibility(&tree, first, false));
        assert!(!scene.pending_focus_requires_dispatch(&tree));
        assert_eq!(scene.take_pending_focus_event(&tree), None);

        // Regression: an observable request from on_mount/on_layout used to cross GPU recording
        // before Focused ran, so UiAction::Screenshot returned the pre-focus frame.
        assert!(scene.request_focus_with_visibility(&tree, second, true));
        assert!(scene.pending_focus_requires_dispatch(&tree));
    }

    #[test]
    fn failed_transaction_discards_deferred_focus_before_the_next_event() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 2);
        let [current, requested] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, current, Interaction::FOCUSABLE);
        register(&mut scene, requested, Interaction::FOCUSABLE);
        scene.set_focused_state(current, true);

        assert!(scene.request_focus_with_visibility(&tree, requested, true));
        let result: anyhow::Result<()> = cancel_interaction_requests_on_error(
            &mut scene,
            Err(anyhow::anyhow!("handler failed")),
        );

        assert!(result.is_err());
        assert_eq!(scene.focused_component, Some(current));
        assert_eq!(scene.take_pending_focus_event(&tree), None);
    }

    #[test]
    fn failed_focus_callback_discards_only_the_remaining_request() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 3);
        let [first, second, stale] = targets[..] else {
            unreachable!()
        };
        for id in [first, second, stale] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focused_state(first, true);
        assert!(scene.request_focus_with_visibility(&tree, second, true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert!(scene.request_focus_with_visibility(&tree, stale, true));

        let result: anyhow::Result<()> = cancel_interaction_requests_on_error(
            &mut scene,
            Err(anyhow::anyhow!("focus hook failed")),
        );

        assert!(result.is_err());
        assert_eq!(scene.focused_component, Some(second));
        assert_eq!(scene.take_pending_focus_event(&tree), None);
    }

    #[test]
    fn focus_drain_budget_allows_a_single_control_to_focus_then_clear() {
        let mut scene = Scene::default();
        let mut tree = LayoutTree::new();
        let button = tree.new_leaf(Default::default()).unwrap();
        register(&mut scene, button, Interaction::FOCUSABLE);
        scene.set_focus_root(button);
        assert_eq!(scene.flags.len(), 1);

        let mut budget = InteractionDrainBudget::default();
        assert!(scene.request_focus_with_visibility(&tree, button, true));
        assert!(budget.begin_transition());
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Focused(Focused { id, .. })) if id == button
        ));

        // Regression: the old element-count limit stopped here because this valid terminal blur
        // is the second transition in a scene containing only one registered element.
        assert!(scene.request_clear_focus());
        assert!(budget.begin_transition());
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Blurred(Blurred { id, .. })) if id == button
        ));
        assert!(scene.pending_focus_request.is_none());
    }

    #[test]
    fn stateful_finite_focus_chain_may_repeat_transition_states() {
        let mut scene = Scene::default();
        let (tree, targets) = flat_focus_tree(&mut scene, 2);
        let [first, second] = targets[..] else {
            unreachable!()
        };
        register(&mut scene, first, Interaction::FOCUSABLE);
        register(&mut scene, second, Interaction::FOCUSABLE);
        scene.set_focused_state(first, true);

        let mut budget = InteractionDrainBudget::default();
        // The first -> second transition repeats. A Focused callback may be advancing unrelated
        // application state, so this finite sequence must not be rejected merely for repetition.
        for target in [second, first, second, first] {
            assert!(scene.request_focus_with_visibility(&tree, target, true));
            assert!(budget.begin_transition());
            assert!(scene.take_pending_focus_event(&tree).is_some());
        }
        assert_eq!(scene.focused_component, Some(first));
        assert!(scene.pending_focus_request.is_none());
    }

    #[test]
    fn focus_drain_budget_stops_a_non_settling_chain() {
        let mut budget = InteractionDrainBudget::default();
        for _ in 0..MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION {
            assert!(budget.begin_transition());
        }
        assert!(!budget.begin_transition());
    }

    #[test]
    fn programmatic_focus_reveals_pointer_focus_without_a_false_blur() {
        let mut scene = Scene::default();
        let mut tree = LayoutTree::new();
        let button = tree.new_leaf(Default::default()).unwrap();
        register(&mut scene, button, Interaction::FOCUSABLE);
        scene.set_focus_root(button);
        scene.focus_events(&tree, button, false, FocusOrigin::Pointer);

        assert!(scene.request_focus_with_visibility(&tree, button, true));
        assert_eq!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Focused(Focused {
                id: button,
                related_target: Some(button),
                origin: FocusOrigin::Programmatic,
                focus_visible: true,
            }))
        );
        assert!(scene.request_clear_focus());
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Blurred(Blurred { id, .. })) if id == button
        ));
        assert!(!scene.request_clear_focus());
    }

    #[test]
    fn removing_a_pending_programmatic_focus_target_cancels_the_request() {
        let mut scene = Scene::default();
        let mut tree = LayoutTree::new();
        let button = tree.new_leaf(Default::default()).unwrap();
        register(&mut scene, button, Interaction::FOCUSABLE);
        scene.set_focus_root(button);

        assert!(scene.request_focus_with_visibility(&tree, button, true));
        scene.remove_component(button);

        assert_eq!(scene.take_pending_focus_event(&tree), None);
        assert_eq!(scene.focused_component, None);
    }

    #[test]
    fn focused_event_acknowledgement_preserves_pointer_modality() {
        let mut scene = Scene::default();
        let child = make_id(48);
        let bubbling_parent = make_id(49);

        scene.set_focused_state(child, true);
        scene.set_focused_state(bubbling_parent, false);

        assert_eq!(scene.focused_component, Some(bubbling_parent));
        assert!(!scene.focus_visible);
    }

    #[test]
    fn focus_navigation_clears_focus_when_no_enabled_target_remains() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let disabled = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[disabled]).unwrap();

        let mut scene = Scene::default();
        register_enabled(&mut scene, disabled, Interaction::FOCUSABLE, false);
        scene.set_focused_state(disabled, true);
        scene.set_mouse_position((8.0, 9.0));

        assert_eq!(
            scene.move_focus(&tree, root, false).unwrap(),
            SceneEvent::Blurred(Blurred {
                id: disabled,
                x: 8.0,
                y: 9.0,
            })
        );
        assert_eq!(scene.focused_component, None);
    }

    #[test]
    fn modal_focus_scope_traps_tab_and_rejects_external_programmatic_focus() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let outside = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let first = tree.new_leaf(Default::default()).unwrap();
        let second = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outside, dialog]).unwrap();
        tree.set_children(dialog, &[first, second]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [outside, first, second] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        scene.set_focused_state(outside, true);

        assert!(scene.activate_focus_scope(&tree, dialog, Some(second), true));
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(events))
                if events.last() == Some(&SceneEvent::Focused(Focused {
                    id: second,
                    related_target: Some(outside),
                    origin: FocusOrigin::ScopeEntry,
                    focus_visible: true,
                }))
        ));
        assert!(!scene.request_focus_with_visibility(&tree, outside, true));

        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(first));
        scene.move_focus(&tree, root, true).unwrap();
        assert_eq!(scene.focused_component, Some(second));
    }

    #[test]
    fn nested_focus_scopes_restore_the_previous_owner_in_lifo_order() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let outside = tree.new_leaf(Default::default()).unwrap();
        let outer = tree.new_leaf(Default::default()).unwrap();
        let outer_button = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        let inner_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outside, outer]).unwrap();
        tree.set_children(outer, &[outer_button, inner]).unwrap();
        tree.set_children(inner, &[inner_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [outside, outer_button, inner_button] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        scene.set_focused_state(outside, true);

        assert!(scene.activate_focus_scope(&tree, outer, Some(outer_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(outer_button));
        assert!(scene.activate_focus_scope(&tree, inner, Some(inner_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(inner_button));

        assert!(scene.deactivate_focus_scope(inner));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(outer_button));
        assert!(scene.deactivate_focus_scope(outer));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(outside));
    }

    #[test]
    fn focus_scope_falls_back_to_the_first_available_descendant() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let disabled = tree.new_leaf(Default::default()).unwrap();
        let available = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[dialog]).unwrap();
        tree.set_children(dialog, &[disabled, available]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        register_enabled(&mut scene, disabled, Interaction::FOCUSABLE, false);
        register(&mut scene, available, Interaction::FOCUSABLE);
        scene.set_focus_root(root);

        assert!(scene.activate_focus_scope(&tree, dialog, Some(disabled), true));
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::Focused(Focused { id, .. })) if id == available
        ));
    }

    #[test]
    fn active_focus_scope_blocks_background_interaction_capabilities() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let dialog_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();
        tree.set_children(dialog, &[dialog_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [background, dialog_button] {
            register(
                &mut scene,
                id,
                Interaction::CLICKABLE | Interaction::FOCUSABLE,
            );
        }
        scene.set_focus_root(root);
        assert!(scene.activate_focus_scope(&tree, dialog, Some(dialog_button), true));

        assert!(!scene.accepts_interaction(&tree, background, Interaction::CLICKABLE));
        assert!(scene.accepts_interaction(&tree, dialog_button, Interaction::CLICKABLE));
    }

    #[test]
    fn modal_focus_scope_keeps_pointer_only_native_window_chrome_available() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let window_chrome = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[window_chrome, background, dialog])
            .unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(
            &mut scene,
            window_chrome,
            Interaction::PRESSABLE | Interaction::NATIVE_WINDOW_CHROME,
        );
        register(&mut scene, background, Interaction::PRESSABLE);
        register(&mut scene, dialog, Interaction::PRESSABLE);
        scene.set_focus_root(root);
        assert!(scene.activate_focus_scope(&tree, dialog, None, true));

        let routed_hits = [background, window_chrome, dialog]
            .into_iter()
            .filter(|id| scene.is_in_active_pointer_scope(&tree, *id))
            .collect::<Vec<_>>();
        assert_eq!(routed_hits, [window_chrome, dialog]);
        assert_eq!(
            scene.first_hit_with(&routed_hits, Interaction::PRESSABLE),
            Some(window_chrome)
        );
        scene.set_mouse_position((24.0, 12.0));
        let pointer_down = scene.handle_pointer_down(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &routed_hits,
        );
        assert!(matches!(
            pointer_down,
            SceneEvent::MultiEvent(ref events)
                if matches!(events.first(), Some(SceneEvent::MouseDown(MouseDown { id, .. })) if *id == window_chrome)
        ));
        assert!(scene.take_native_window_drag_request());
        assert!(scene.accepts_interaction(&tree, window_chrome, Interaction::PRESSABLE));
        assert!(!scene.accepts_interaction(&tree, background, Interaction::PRESSABLE));
        assert!(scene.accepts_interaction(&tree, dialog, Interaction::PRESSABLE));
    }

    #[test]
    fn activating_a_scope_retires_background_hover_and_cursor_state() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let dialog_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();
        tree.set_children(dialog, &[dialog_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        register(&mut scene, background, Interaction::HOVERABLE);
        register(&mut scene, dialog_button, Interaction::FOCUSABLE);
        scene.set_focus_root(root);
        scene.set_mouse_position((12.0, 18.0));
        scene.hovered_components.insert(background);
        scene.previous_cursor = Some((CursorIcon::Pointer, background));
        scene.current_cursor = CursorIcon::Pointer;
        scene.hover_cursor_override = Some((CursorIcon::Crosshair, background));

        assert!(scene.activate_focus_scope(&tree, dialog, Some(dialog_button), true));

        // Regression: opening a modal without another MouseMove must not leave the covered
        // component visually hovered or retain its native pointer cursor.
        assert!(scene.hovered_components.is_empty());
        assert_eq!(scene.hover_cursor_override, None);
        assert_eq!(scene.previous_cursor, None);
        assert_eq!(scene.current_cursor, CursorIcon::Default);
        assert_eq!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(vec![
                SceneEvent::HoveredOut(HoveredOut {
                    id: background,
                    x: 12.0,
                    y: 18.0,
                }),
                SceneEvent::Focused(Focused {
                    id: dialog_button,
                    related_target: None,
                    origin: FocusOrigin::ScopeEntry,
                    focus_visible: true,
                }),
            ]))
        );
    }

    #[test]
    fn hiding_the_top_scope_retires_its_hover_before_deactivation_dispatch() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let dialog_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[dialog]).unwrap();
        tree.set_children(dialog, &[dialog_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        register(
            &mut scene,
            dialog_button,
            Interaction::FOCUSABLE | Interaction::HOVERABLE,
        );
        scene.set_focus_root(root);
        assert!(scene.activate_focus_scope(&tree, dialog, Some(dialog_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        scene.hovered_components.insert(dialog_button);
        scene.previous_cursor = Some((CursorIcon::Pointer, dialog_button));
        scene.current_cursor = CursorIcon::Pointer;

        // Visibility state changes before Modal's on_visible callback deactivates the boundary.
        scene.flags.get_mut(&dialog).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        assert!(scene.deactivate_focus_scope(dialog));

        // Regression: calculating the "previous active" scope after visibility changed made the
        // transition look idempotent and retained the hidden dialog's hover/cursor indefinitely.
        assert!(scene.hovered_components.is_empty());
        assert_eq!(scene.previous_cursor, None);
        assert_eq!(scene.current_cursor, CursorIcon::Default);
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(events))
                if events.first() == Some(&SceneEvent::HoveredOut(HoveredOut {
                    id: dialog_button,
                    x: 0.0,
                    y: 0.0,
                }))
        ));
    }

    #[test]
    fn escape_dismisses_only_the_top_scope_that_opted_in() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[dialog]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        scene.set_focus_root(root);

        assert!(scene.activate_focus_scope(&tree, dialog, None, false));
        assert_eq!(scene.escape_dismiss_event(&tree), None);
        assert!(scene.deactivate_focus_scope(dialog));
        assert!(scene.activate_focus_scope(&tree, dialog, None, true));
        assert_eq!(
            scene.escape_dismiss_event(&tree),
            Some(SceneEvent::DismissRequested(DismissRequested {
                id: dialog,
                source: DismissSource::Escape,
            }))
        );
    }

    #[test]
    fn closing_a_scope_restores_the_openers_pointer_focus_modality() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let opener = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let close = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[opener, dialog]).unwrap();
        tree.set_children(dialog, &[close]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [opener, close] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        scene.set_focused_state(opener, false);

        assert!(scene.activate_focus_scope(&tree, dialog, Some(close), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(close));
        assert!(!scene.focus_visible);

        assert!(scene.deactivate_focus_scope(dialog));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(opener));
        assert!(!scene.focus_visible);
    }

    #[test]
    fn nested_focus_scope_order_follows_ancestry_when_inner_activates_first() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let opener = tree.new_leaf(Default::default()).unwrap();
        let outer = tree.new_leaf(Default::default()).unwrap();
        let outer_fallback = tree.new_leaf(Default::default()).unwrap();
        let outer_button = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        let inner_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[opener, outer]).unwrap();
        tree.set_children(outer, &[outer_fallback, outer_button, inner])
            .unwrap();
        tree.set_children(inner, &[inner_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [opener, outer_fallback, outer_button, inner_button] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        scene.set_focused_state(opener, true);

        // Visible and mounted hooks are stored in hash maps, so nested scopes can be observed in
        // either order during one frame. Tree ancestry, not callback order, defines the top scope.
        assert!(scene.activate_focus_scope(&tree, inner, Some(inner_button), true));
        assert!(scene.activate_focus_scope(&tree, outer, Some(outer_button), true));

        assert_eq!(scene.active_focus_scope_root(&tree), Some(inner));
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(events))
                if events.last() == Some(&SceneEvent::Focused(Focused {
                    id: inner_button,
                    related_target: Some(opener),
                    origin: FocusOrigin::ScopeEntry,
                    focus_visible: true,
                }))
        ));

        assert!(scene.deactivate_focus_scope(inner));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(outer_button));
        assert!(scene.deactivate_focus_scope(outer));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(opener));
    }

    #[test]
    fn removing_an_outer_scope_first_preserves_the_restore_chain() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let opener = tree.new_leaf(Default::default()).unwrap();
        let outer = tree.new_leaf(Default::default()).unwrap();
        let outer_button = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        let inner_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[opener, outer]).unwrap();
        tree.set_children(outer, &[outer_button, inner]).unwrap();
        tree.set_children(inner, &[inner_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [opener, outer_button, inner_button] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        scene.set_focused_state(opener, false);
        assert!(scene.activate_focus_scope(&tree, outer, Some(outer_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert!(scene.activate_focus_scope(&tree, inner, Some(inner_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());

        // Hiding the parent makes both scopes invisible, but on_visible callback order is not
        // deterministic. Removing the outer scope first must not discard its opener.
        scene.flags.get_mut(&outer).unwrap().visible.self_visible =
            Rc::new(Cell::new(false)).into();
        assert!(scene.deactivate_focus_scope(outer));
        assert!(scene.deactivate_focus_scope(inner));
        assert!(scene.take_pending_focus_event(&tree).is_some());

        assert_eq!(scene.focused_component, Some(opener));
        assert!(!scene.focus_visible);
    }

    #[test]
    fn removing_a_nested_scope_falls_back_when_its_restore_target_is_unavailable() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let outer = tree.new_leaf(Default::default()).unwrap();
        let previous = tree.new_leaf(Default::default()).unwrap();
        let fallback = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        let inner_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[outer]).unwrap();
        tree.set_children(outer, &[previous, fallback, inner])
            .unwrap();
        tree.set_children(inner, &[inner_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, outer, inner] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [previous, fallback, inner_button] {
            register(&mut scene, id, Interaction::FOCUSABLE);
        }
        scene.set_focus_root(root);
        assert!(scene.activate_focus_scope(&tree, outer, Some(previous), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert!(scene.activate_focus_scope(&tree, inner, Some(inner_button), true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        scene
            .flags
            .get(&previous)
            .unwrap()
            .interaction_flags
            .set(Interaction::FOCUSABLE | Interaction::DISABLED);

        scene.remove_component(inner);

        // Regression: an unmounted inner modal cannot blindly restore a disabled owner. It must
        // use the newly active outer scope's first available focus target instead.
        assert!(matches!(
            scene.take_pending_focus_event(&tree),
            Some(SceneEvent::MultiEvent(events))
                if events.last() == Some(&SceneEvent::Focused(Focused {
                    id: fallback,
                    related_target: Some(inner_button),
                    origin: FocusOrigin::Restoration,
                    focus_visible: true,
                }))
        ));
        assert_eq!(scene.focused_component, Some(fallback));
    }

    #[test]
    fn focus_scope_ignores_an_unavailable_retained_focus_owner() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let stale = tree.new_leaf(Default::default()).unwrap();
        let available = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[dialog]).unwrap();
        tree.set_children(dialog, &[stale, available]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        register(&mut scene, stale, Interaction::FOCUSABLE);
        register(&mut scene, available, Interaction::FOCUSABLE);
        scene.set_focus_root(root);
        scene.set_focused_state(stale, true);
        scene
            .flags
            .get(&stale)
            .unwrap()
            .interaction_flags
            .set(Interaction::FOCUSABLE | Interaction::DISABLED);

        assert!(scene.activate_focus_scope(&tree, dialog, None, true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(available));
    }

    #[test]
    fn non_tab_stop_keeps_focus_and_activation_but_traversal_uses_its_layout_position() {
        let mut scene = Scene::default();
        let (tree, ids) = flat_focus_tree(&mut scene, 4);
        for id in &ids {
            register(
                &mut scene,
                *id,
                Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
            );
        }
        scene.flags[&ids[2]]
            .interaction_flags
            .set(Interaction::FOCUSABLE | Interaction::ACTIVATABLE | Interaction::SKIP_TAB);
        let root = tree.parent(ids[0]).unwrap().unwrap();
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(ids[0]));
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(ids[1]));
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(ids[3]));
        assert!(scene.request_focus_with_visibility(&tree, ids[2], true));
        scene.take_pending_focus_event(&tree);
        assert_eq!(scene.focused_component, Some(ids[2]));
        assert!(
            scene
                .keyboard_activation_for(
                    ids[2],
                    &crate::input::Key::Named(crate::input::NamedKey::Enter)
                )
                .is_some()
        );
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(ids[3]));
        assert!(scene.request_focus_with_visibility(&tree, ids[2], true));
        scene.take_pending_focus_event(&tree);
        scene.move_focus(&tree, root, true).unwrap();
        assert_eq!(scene.focused_component, Some(ids[1]));
        scene.flags[&ids[3]]
            .interaction_flags
            .set(Interaction::FOCUSABLE | Interaction::DISABLED);
        assert!(scene.request_focus_with_visibility(&tree, ids[2], true));
        scene.take_pending_focus_event(&tree);
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(ids[0]));
    }

    #[test]
    fn all_non_tab_stops_clear_focus_on_tab_and_rejoining_restores_traversal() {
        let mut scene = Scene::default();
        let (tree, ids) = flat_focus_tree(&mut scene, 2);
        let root = tree.parent(ids[0]).unwrap().unwrap();
        for id in &ids {
            register(
                &mut scene,
                *id,
                Interaction::FOCUSABLE | Interaction::SKIP_TAB,
            );
        }
        assert!(scene.request_focus_with_visibility(&tree, ids[1], true));
        scene.take_pending_focus_event(&tree);
        assert_eq!(
            scene.move_focus(&tree, root, false).unwrap().id(),
            Some(ids[1])
        );
        assert_eq!(scene.focused_component, None);
        scene.flags[&ids[0]]
            .interaction_flags
            .set(Interaction::FOCUSABLE);
        scene.move_focus(&tree, root, true).unwrap();
        assert_eq!(scene.focused_component, Some(ids[0]));
    }
}
