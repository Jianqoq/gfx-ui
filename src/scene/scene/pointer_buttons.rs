//! Observed held buttons are independent of routed press owners (blank-space presses count too).
use super::{Scene, pointer_release_click::ReleaseClick};
use crate::{
    ids::ElementId,
    interaction::{
        PointerButtonChange, PointerDevice,
        mouse_handler::{MouseButton, MouseEvent},
        observer::ButtonObservation,
    },
    layout::LayoutTree,
};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct ButtonState {
    held: Vec<MouseButton>,
    touch_interrupted: Option<bool>,
}
impl ButtonState {
    pub fn held(&self) -> &[MouseButton] {
        &self.held
    }
    pub fn observe(
        &mut self,
        event: &MouseEvent,
        device: PointerDevice,
    ) -> Option<PointerButtonChange> {
        match *event {
            MouseEvent::Down { button } if !self.held.contains(&button) => {
                let first = self.held.is_empty();
                self.held.push(button);
                if button == MouseButton::Left {
                    self.touch_interrupted = (device == PointerDevice::Touch).then_some(false);
                }
                Some(PointerButtonChange::Pressed { button, first })
            }
            MouseEvent::Up { button } if self.held.contains(&button) => {
                self.held.retain(|b| *b != button);
                if button == MouseButton::Left {
                    self.touch_interrupted = None;
                }
                Some(PointerButtonChange::Released {
                    button,
                    last: self.held.is_empty(),
                })
            }
            _ => None,
        }
    }
    pub fn cancel(&mut self, button: Option<MouseButton>) -> Option<PointerButtonChange> {
        if button.is_none_or(|button| button == MouseButton::Left) {
            self.touch_interrupted = None;
        }
        let changed = if let Some(button) = button {
            let before = self.held.len();
            self.held.retain(|b| *b != button);
            self.held.len() != before
        } else {
            let changed = !self.held.is_empty();
            self.held.clear();
            changed
        };
        changed.then_some(PointerButtonChange::Cancelled { button })
    }
}
pub(crate) struct ButtonTransition {
    pub change: PointerButtonChange,
    pub position: (f32, f32),
    pub target: Option<ElementId>,
    pub buttons: Vec<MouseButton>,
    pub modifiers: crate::input::ModifiersState,
    pub device: Option<PointerDevice>,
    pub(super) scope_generation: u64,
    release_observed: bool,
}
impl Scene {
    pub(super) fn record_pointer_input(
        &mut self,
        event: &MouseEvent,
        modifiers: crate::input::ModifiersState,
        device: PointerDevice,
    ) {
        self.pointer_modifiers = modifiers;
        // Wheel input uses the existing pointer position. Preserve its source for a
        // later frame that reconciles hover after scroll or another layout change.
        if !matches!(event, MouseEvent::Wheel { .. }) {
            self.pointer_device = device;
        }
    }
    pub(crate) fn activation_pointer_device(
        &self,
        source: crate::interaction::component_event::ActivationSource,
    ) -> Option<PointerDevice> {
        let crate::interaction::component_event::ActivationSource::Pointer {
            x,
            y,
            button,
            modifiers,
        } = source
        else {
            return None;
        };
        // Activation runs before button observers retire the matching release snapshot.
        // Its source remains portable while this callback can inspect the native device.
        self.pending_pointer_buttons.iter().rev().find(|event| {
            matches!(event.change, PointerButtonChange::Released { button: released, .. } if released == button)
                && event.position == (x, y) && event.modifiers == modifiers
        }).and_then(|event| event.device)
    }
    pub(crate) fn held_pointer_buttons(&self) -> &[MouseButton] {
        self.pointer_buttons.held()
    }
    pub(crate) fn note_secondary_touch(&mut self) {
        if let Some(interrupted) = self.pointer_buttons.touch_interrupted.as_mut() {
            *interrupted = true;
        }
    }

    pub(crate) fn pointer_touch_interrupted(&self) -> bool {
        self.pointer_buttons.touch_interrupted == Some(true)
    }

    pub(crate) fn observe_pointer_buttons_without_hit(
        &mut self,
        event: &MouseEvent,
        modifiers: crate::input::ModifiersState,
        device: PointerDevice,
    ) {
        self.record_pointer_input(event, modifiers, device);
        self.pointer_hit_path.clear();
        self.pointer_input_blocked = false;
        if let Some(change) = self.pointer_buttons.observe(event, device) {
            self.queue_button_transition(change, None, Some(device));
        }
    }
    pub(super) fn queue_button_transition(
        &mut self,
        change: PointerButtonChange,
        target: Option<ElementId>,
        device: Option<PointerDevice>,
    ) {
        self.pending_pointer_buttons.push_back(ButtonTransition {
            change,
            target,
            position: self.mouse_position,
            buttons: self.pointer_buttons.held().to_vec(),
            modifiers: self.pointer_modifiers,
            device,
            scope_generation: self.pointer_scope_generation,
            release_observed: false,
        });
    }
    pub(super) fn cancel_observed_buttons(&mut self, button: Option<MouseButton>) {
        if let Some(change) = self.pointer_buttons.cancel(button) {
            self.queue_button_transition(change, None, None);
        }
    }
    pub(super) fn take_pointer_button_transition(&mut self) -> Option<ButtonTransition> {
        self.pending_pointer_buttons.pop_front()
    }
    pub(super) fn notify_pointer_releases(
        &mut self,
        tree: &LayoutTree,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        for index in 0..self.pending_pointer_buttons.len() {
            let event = &mut self.pending_pointer_buttons[index];
            if event.release_observed || matches!(event.change, PointerButtonChange::Pressed { .. })
            {
                continue;
            }
            // Preserve the snapshot for activation and the original post-dispatch observers.
            // Mark it even if no observer is enabled, so a click cannot register retroactively.
            event.release_observed = true;
            if let Some(observers) = &self.pointer_release_observers {
                errors.record(self.deliver_pointer_button(
                    observers,
                    tree,
                    &self.pending_pointer_buttons[index],
                    None,
                ));
            }
        }
        errors.finish()
    }

    pub(crate) fn notify_pointer_buttons(
        &mut self,
        tree: &LayoutTree,
    ) -> crate::errors::Result<()> {
        self.deliver_pointer_buttons(tree, None)
    }

    pub(super) fn dispatchable_pointer_releases(
        &mut self,
        tree: &LayoutTree,
    ) -> crate::errors::Result<Vec<ReleaseClick>> {
        let mut clicks = Vec::new();
        self.deliver_pointer_buttons(tree, Some(&mut clicks))?;
        Ok(clicks)
    }

    fn deliver_pointer_buttons(
        &mut self,
        tree: &LayoutTree,
        mut clicks: Option<&mut Vec<ReleaseClick>>,
    ) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        while let Some(event) = self.take_pointer_button_transition() {
            if matches!(
                event.change,
                PointerButtonChange::Released { last: true, .. }
                    | PointerButtonChange::Cancelled { .. }
            ) {
                self.motion_hover.release();
            }
            let request = Cell::new(None);
            let can_request = clicks.is_some()
                && matches!(event.change, PointerButtonChange::Released { .. })
                && event.scope_generation == self.pointer_scope_generation;
            errors.record(self.deliver_pointer_button(
                &self.pointer_button_observers,
                tree,
                &event,
                can_request.then_some(&request),
            ));
            if let Some(clicks) = clicks.as_deref_mut()
                && let Some(target) = request.get()
                && let Some(click) = ReleaseClick::new(&event, target)
            {
                clicks.push(click);
            }
        }
        errors.finish()
    }

    fn deliver_pointer_button(
        &self,
        observers: &crate::interaction::observer::PointerButtonObservers,
        tree: &LayoutTree,
        event: &ButtonTransition,
        request: Option<&Cell<Option<ElementId>>>,
    ) -> crate::errors::Result<()> {
        let target = event
            .target
            .filter(|target| self.observed_pointer_target_is_available(tree, *target));
        let button = ButtonObservation {
            device: event.device,
            scene: self,
            release_click: request,
        };
        observers.notify(
            crate::interaction::PointerButtonEvent {
                pointer: crate::interaction::WindowPointer::new(
                    event.position,
                    target,
                    tree,
                    &event.buttons,
                    event.modifiers,
                )
                .with_device(event.device.unwrap_or(self.pointer_device))
                .with_button_context(&button),
                change: event.change,
            },
            // A live disabled/hidden owner still needs to retire its pressed presentation.
            |owner| tree.has_node(owner),
        )
    }
    fn observed_pointer_target_is_available(&self, tree: &LayoutTree, target: ElementId) -> bool {
        self.node_is_live_available(tree, target) && self.is_in_active_pointer_scope(tree, target)
    }
}
#[cfg(test)]
mod tests {

    #[test]
    fn release_observation_is_delivered_once_before_click_with_the_original_snapshot() {
        use crate::input::ModifiersState;
        use std::{cell::RefCell, rc::Rc};

        let mut tree = LayoutTree::new();
        let owner = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        let order = Rc::new(RefCell::new(Vec::new()));
        let early = order.clone();
        let observer = scene
            .pointer_release_observers
            .get_or_insert_with(Default::default)
            .register(owner, move |event| {
                assert_eq!(event.pointer.position, (20., 30.));
                assert_eq!(event.device(), Some(PointerDevice::Pen));
                assert!(event.pointer.buttons.is_empty());
                assert!(matches!(
                    event.change,
                    PointerButtonChange::Released { last: true, .. }
                ));
                early.borrow_mut().push("release");
                Ok(())
            });
        observer.handle().set_enabled(true);
        let late = order.clone();
        let observer_after = scene
            .pointer_button_observers
            .register(owner, move |event| {
                if matches!(event.change, PointerButtonChange::Released { .. }) {
                    late.borrow_mut().push("after");
                }
                Ok(())
            });
        observer_after.handle().set_enabled(true);

        let modifiers = ModifiersState::empty();
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Left,
            },
            modifiers,
            PointerDevice::Pen,
        );
        scene.set_mouse_position((20., 30.));
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Up {
                button: MouseButton::Left,
            },
            modifiers,
            PointerDevice::Pen,
        );
        scene.set_mouse_position((40., 50.));
        scene.notify_pointer_releases(&tree).unwrap();
        order.borrow_mut().push("click");
        scene.notify_pointer_releases(&tree).unwrap();
        scene.notify_pointer_buttons(&tree).unwrap();
        assert_eq!(*order.borrow(), ["release", "click", "after"]);
        assert!(!scene.pending_interaction_requires_dispatch(&tree));
    }

    #[test]
    fn release_observation_does_not_deliver_an_already_dispatched_release_or_report_cancel_as_up() {
        use crate::input::ModifiersState;
        use std::{cell::RefCell, rc::Rc};

        let mut tree = LayoutTree::new();
        let owner = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        let mods = ModifiersState::empty();
        let press = MouseEvent::Down {
            button: MouseButton::Left,
        };
        scene.observe_pointer_buttons_without_hit(&press, mods, PointerDevice::Mouse);
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Up {
                button: MouseButton::Left,
            },
            mods,
            PointerDevice::Mouse,
        );
        scene.notify_pointer_releases(&tree).unwrap();

        let seen = Rc::new(RefCell::new(Vec::new()));
        let output = seen.clone();
        let observer = scene
            .pointer_release_observers
            .get_or_insert_with(Default::default)
            .register(owner, move |event| {
                output.borrow_mut().push((event.change, event.device()));
                Ok(())
            });
        observer.handle().set_enabled(true);
        scene.notify_pointer_releases(&tree).unwrap();
        assert!(seen.borrow().is_empty());
        scene.observe_pointer_buttons_without_hit(&press, mods, PointerDevice::Mouse);
        scene.cancel_input_transactions();
        scene.notify_pointer_releases(&tree).unwrap();
        scene.notify_pointer_buttons(&tree).unwrap();
        assert_eq!(
            *seen.borrow(),
            [(PointerButtonChange::Cancelled { button: None }, None)]
        );
    }

    #[test]
    fn activation_device_follows_the_matching_release_and_retires_after_dispatch() {
        use crate::input::ModifiersState;
        use crate::interaction::component_event::ActivationSource;

        let mut scene = Scene::default();
        let modifiers = ModifiersState::empty();
        scene.mouse_position = (26., 51.);
        let release = ActivationSource::Pointer {
            x: 26.,
            y: 51.,
            button: MouseButton::Left,
            modifiers,
        };
        for device in [
            PointerDevice::Touch,
            PointerDevice::Pen,
            PointerDevice::Mouse,
        ] {
            scene.observe_pointer_buttons_without_hit(
                &MouseEvent::Down {
                    button: MouseButton::Left,
                },
                modifiers,
                device,
            );
            assert_eq!(scene.activation_pointer_device(release), None);
            scene.observe_pointer_buttons_without_hit(
                &MouseEvent::Up {
                    button: MouseButton::Left,
                },
                modifiers,
                device,
            );
            assert_eq!(scene.activation_pointer_device(release), Some(device));
            assert_eq!(
                scene.activation_pointer_device(ActivationSource::Accessibility),
                None
            );
            assert_eq!(
                scene.activation_pointer_device(ActivationSource::Pointer {
                    x: 25.,
                    y: 51.,
                    button: MouseButton::Left,
                    modifiers
                }),
                None
            );
            while scene.take_pointer_button_transition().is_some() {}
            assert_eq!(scene.activation_pointer_device(release), None);
        }
    }

    use super::*;
    #[test]
    fn second_touch_interrupts_only_the_current_promoted_primary_contact() {
        let mut scene = Scene::default();
        let press = MouseEvent::Down {
            button: MouseButton::Left,
        };
        let release = MouseEvent::Up {
            button: MouseButton::Left,
        };
        for device in [
            PointerDevice::Mouse,
            PointerDevice::Touch,
            PointerDevice::Pen,
        ] {
            scene.observe_pointer_buttons_without_hit(&press, Default::default(), device);
            assert!(!scene.pointer_touch_interrupted());
            scene.note_secondary_touch();
            assert_eq!(
                scene.pointer_touch_interrupted(),
                device == PointerDevice::Touch
            );
            scene.observe_pointer_buttons_without_hit(&release, Default::default(), device);
            assert!(!scene.pointer_touch_interrupted());
        }

        scene.observe_pointer_buttons_without_hit(&press, Default::default(), PointerDevice::Touch);
        scene.note_secondary_touch();
        scene.cancel_observed_buttons(None);
        assert!(!scene.pointer_touch_interrupted());
    }

    #[test]
    fn button_hit_can_find_an_editable_control_through_its_shaped_text_child() {
        use crate::semantics::{SemanticRole, SemanticsHandle};

        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let editor = tree.new_leaf(Default::default()).unwrap();
        let text = tree.new_leaf(Default::default()).unwrap();
        let other = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[editor, other]).unwrap();
        tree.set_children(editor, &[text]).unwrap();

        let mut scene = Scene::default();
        let metadata = SemanticsHandle::default();
        metadata.set_role(SemanticRole::TextField);
        scene.update_semantics(editor, Some(metadata), Default::default());
        let button = ButtonObservation {
            device: Some(PointerDevice::Mouse),
            scene: &scene,
            release_click: None,
        };

        for (hit, in_editor) in [
            (Some(editor), true),
            (Some(text), true),
            (Some(other), false),
            (None, false),
        ] {
            let pointer = crate::interaction::WindowPointer::new(
                (0.0, 0.0),
                hit,
                &tree,
                &[MouseButton::Left],
                Default::default(),
            )
            .with_button_context(&button);
            let event = crate::interaction::PointerButtonEvent {
                pointer,
                change: PointerButtonChange::Pressed {
                    button: MouseButton::Left,
                    first: true,
                },
            };
            assert_eq!(
                event.target_is_within_role(&[SemanticRole::TextField]),
                in_editor
            );
            assert!(!event.target_is_within_role(&[SemanticRole::ComboBox]));
        }
    }

    #[test]
    fn live_disabled_owners_receive_cleanup_and_dead_hit_targets_are_removed() {
        use crate::{interaction::flags::Interaction, layout::visibility::Visibility};
        use std::{
            cell::{Cell, RefCell},
            rc::Rc,
        };
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let owner = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[owner]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(root);
        let visible = Rc::new(Cell::new(false));
        let mut interaction = Interaction::NONE;
        interaction.set_enabled(false);
        scene.update(
            root,
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(Interaction::NONE)),
            Visibility {
                self_visible: Rc::new(Cell::new(true)).into(),
                parent_visible: Rc::new(Cell::new(true)),
            },
        );
        scene.update(
            owner,
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(interaction)),
            Visibility {
                self_visible: visible.into(),
                parent_visible: Rc::new(Cell::new(true)),
            },
        );
        let received = Rc::new(RefCell::new(Vec::new()));
        let output = received.clone();
        let lease = scene
            .pointer_button_observers
            .register(owner, move |event| {
                output.borrow_mut().push((
                    event.pointer.position,
                    event.pointer.target,
                    event.change,
                    event.pointer.buttons.to_vec(),
                ));
                Ok(())
            });
        lease.handle().set_enabled(true);
        scene.set_mouse_position((3., 4.));
        let change = scene
            .pointer_buttons
            .observe(
                &MouseEvent::Down {
                    button: MouseButton::Left,
                },
                PointerDevice::Touch,
            )
            .unwrap();
        scene.queue_button_transition(change, Some(owner), Some(PointerDevice::Touch));
        scene.set_mouse_position((20., 30.));
        scene.cancel_input_transactions();
        scene.notify_pointer_buttons(&tree).unwrap();
        let events = received.borrow();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            (
                (3., 4.),
                None,
                PointerButtonChange::Pressed {
                    button: MouseButton::Left,
                    first: true
                },
                vec![MouseButton::Left]
            )
        );
        assert_eq!(
            events[1],
            (
                (20., 30.),
                None,
                PointerButtonChange::Cancelled { button: None },
                vec![]
            )
        );
        drop(events);
        // A copied registry entry cannot deliver a new event to a removed native owner.
        tree.remove(owner).unwrap();
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Right,
            },
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        scene.notify_pointer_buttons(&tree).unwrap();
        assert_eq!(received.borrow().len(), 2);
        assert!(!scene.pending_interaction_requires_dispatch(&tree));
    }
    #[test]
    fn button_errors_cannot_starve_other_transitions_or_leak_into_the_next_dispatch() {
        use std::{cell::RefCell, rc::Rc};
        let mut tree = LayoutTree::new();
        let owner = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        let failing = scene
            .pointer_button_observers
            .register(owner, |_| anyhow::bail!("button failure"));
        failing.handle().set_enabled(true);
        let received = Rc::new(RefCell::new(Vec::new()));
        let output = received.clone();
        let lease = scene
            .pointer_button_observers
            .register(owner, move |event| {
                output
                    .borrow_mut()
                    .push((event.change, event.pointer.buttons.to_vec()));
                Ok(())
            });
        lease.handle().set_enabled(true);
        for event in [
            MouseEvent::Down {
                button: MouseButton::Left,
            },
            MouseEvent::Down {
                button: MouseButton::Right,
            },
            MouseEvent::Up {
                button: MouseButton::Left,
            },
        ] {
            scene.observe_pointer_buttons_without_hit(
                &event,
                crate::input::ModifiersState::empty(),
                PointerDevice::Mouse,
            );
        }
        scene.cancel_input_transactions();
        assert!(scene.notify_pointer_buttons(&tree).is_err());
        assert_eq!(
            *received.borrow(),
            vec![
                (
                    PointerButtonChange::Pressed {
                        button: MouseButton::Left,
                        first: true
                    },
                    vec![MouseButton::Left]
                ),
                (
                    PointerButtonChange::Pressed {
                        button: MouseButton::Right,
                        first: false
                    },
                    vec![MouseButton::Left, MouseButton::Right]
                ),
                (
                    PointerButtonChange::Released {
                        button: MouseButton::Left,
                        last: false
                    },
                    vec![MouseButton::Right]
                ),
                (PointerButtonChange::Cancelled { button: None }, vec![]),
            ]
        );
        assert!(!scene.has_pending_interaction_work());
        scene.notify_pointer_buttons(&tree).unwrap();
        assert_eq!(received.borrow().len(), 4);
    }
    #[test]
    fn queued_pointer_events_keep_their_modifier_and_device_snapshot() {
        use crate::input::ModifiersState;
        use std::{cell::RefCell, rc::Rc};
        let mut tree = LayoutTree::new();
        let owner = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        let received = Rc::new(RefCell::new(Vec::new()));
        let output = received.clone();
        let observer = scene
            .pointer_button_observers
            .register(owner, move |event| {
                output
                    .borrow_mut()
                    .push((event.pointer.modifiers, event.device()));
                Ok(())
            });
        observer.handle().set_enabled(true);
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Left,
            },
            ModifiersState::SHIFT,
            PointerDevice::Touch,
        );
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Up {
                button: MouseButton::Left,
            },
            ModifiersState::CONTROL,
            PointerDevice::Pen,
        );
        // Delivery happens later; a subsequent modifier state cannot rewrite either transition.
        scene.pointer_modifiers = ModifiersState::ALT;
        scene.notify_pointer_buttons(&tree).unwrap();
        assert_eq!(
            *received.borrow(),
            [
                (ModifiersState::SHIFT, Some(PointerDevice::Touch)),
                (ModifiersState::CONTROL, Some(PointerDevice::Pen)),
            ]
        );
    }

    #[test]
    fn observation_without_a_root_cannot_reuse_the_previous_hit_path() {
        let mut scene = Scene::default();
        scene.pointer_hit_path.push(ElementId::new(10));
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Move,
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        assert!(scene.pointer_target().is_none());
    }
    #[test]
    fn physical_transitions_without_a_hit_owner_form_a_render_dispatch_barrier() {
        let mut scene = Scene::default();
        let tree = LayoutTree::new();
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Left,
            },
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        // A raw press owner/focus request is not required for global press-state cleanup.
        assert!(scene.has_pending_interaction_work());
        assert!(!scene.has_pending_targeted_interaction_work());
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        scene.discard_pending_interaction_requests();
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        scene.take_pointer_button_transition().unwrap();
        assert!(!scene.has_pending_interaction_work());
        assert!(!scene.pending_interaction_requires_dispatch(&tree));
        scene.cancel_pointer_transactions();
        assert!(scene.has_pending_interaction_work());
        assert!(scene.pending_interaction_requires_dispatch(&tree));
        assert_eq!(
            scene.take_pointer_button_transition().unwrap().change,
            PointerButtonChange::Cancelled { button: None }
        );
        assert!(!scene.has_pending_interaction_work());
    }
    #[test]
    fn first_and_last_follow_all_buttons_including_outside_target_and_nonstandard_buttons() {
        let mut state = ButtonState::default();
        assert_eq!(
            state.observe(
                &MouseEvent::Down {
                    button: MouseButton::Right
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Right,
                first: true
            })
        );
        assert_eq!(
            state.observe(
                &MouseEvent::Down {
                    button: MouseButton::Left
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Left,
                first: false
            })
        );
        assert_eq!(
            state.observe(
                &MouseEvent::Up {
                    button: MouseButton::Left
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Released {
                button: MouseButton::Left,
                last: false
            })
        );
        assert_eq!(
            state.observe(
                &MouseEvent::Down {
                    button: MouseButton::Other(65535)
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Other(65535),
                first: false
            })
        );
        assert_eq!(
            state.observe(
                &MouseEvent::Up {
                    button: MouseButton::Right
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Released {
                button: MouseButton::Right,
                last: false
            })
        );
        assert_eq!(
            state.observe(
                &MouseEvent::Up {
                    button: MouseButton::Other(65535)
                },
                PointerDevice::Mouse
            ),
            Some(PointerButtonChange::Released {
                button: MouseButton::Other(65535),
                last: true
            })
        );
        assert!(state.held().is_empty());
    }
    #[test]
    fn duplicates_moves_and_unknown_releases_do_not_invent_transitions() {
        let mut state = ButtonState::default();
        assert!(
            state
                .observe(
                    &MouseEvent::Up {
                        button: MouseButton::Left
                    },
                    PointerDevice::Mouse
                )
                .is_none()
        );
        state.observe(
            &MouseEvent::Down {
                button: MouseButton::Left,
            },
            PointerDevice::Mouse,
        );
        assert!(
            state
                .observe(
                    &MouseEvent::Down {
                        button: MouseButton::Left
                    },
                    PointerDevice::Mouse
                )
                .is_none()
        );
        assert!(
            state
                .observe(&MouseEvent::Move, PointerDevice::Mouse)
                .is_none()
        );
        assert_eq!(state.held(), [MouseButton::Left]);
    }
    #[test]
    fn cancellation_never_becomes_a_real_last_release_and_snapshots_remain_ordered() {
        let mut scene = Scene::default();
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Left,
            },
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Down {
                button: MouseButton::Right,
            },
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        scene.cancel_observed_buttons(Some(MouseButton::Left));
        scene.cancel_observed_buttons(None);
        assert!(scene.held_pointer_buttons().is_empty());
        let events =
            std::iter::from_fn(|| scene.take_pointer_button_transition()).collect::<Vec<_>>();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].buttons, [MouseButton::Left]);
        assert_eq!(events[1].buttons, [MouseButton::Left, MouseButton::Right]);
        assert_eq!(
            events[2].change,
            PointerButtonChange::Cancelled {
                button: Some(MouseButton::Left)
            }
        );
        assert_eq!(events[2].buttons, [MouseButton::Right]);
        assert_eq!(
            events[3].change,
            PointerButtonChange::Cancelled { button: None }
        );
        assert!(events[3].buttons.is_empty());
        scene.observe_pointer_buttons_without_hit(
            &MouseEvent::Up {
                button: MouseButton::Right,
            },
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
        );
        assert!(scene.take_pointer_button_transition().is_none());
    }
}

#[cfg(all(test, target_os = "windows"))]
mod native_tests;
