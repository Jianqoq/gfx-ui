//! Observed held buttons are independent of routed press owners (blank-space presses count too).
use super::Scene;
use crate::{
    ids::ElementId,
    interaction::{
        PointerButtonChange,
        mouse_handler::{MouseButton, MouseEvent},
    },
    layout::LayoutTree,
};

#[derive(Default)]
pub(super) struct ButtonState {
    held: Vec<MouseButton>,
}
impl ButtonState {
    pub fn held(&self) -> &[MouseButton] {
        &self.held
    }
    pub fn observe(&mut self, event: &MouseEvent) -> Option<PointerButtonChange> {
        match *event {
            MouseEvent::Down { button } if !self.held.contains(&button) => {
                let first = self.held.is_empty();
                self.held.push(button);
                Some(PointerButtonChange::Pressed { button, first })
            }
            MouseEvent::Up { button } if self.held.contains(&button) => {
                self.held.retain(|b| *b != button);
                Some(PointerButtonChange::Released {
                    button,
                    last: self.held.is_empty(),
                })
            }
            _ => None,
        }
    }
    pub fn cancel(&mut self, button: Option<MouseButton>) -> Option<PointerButtonChange> {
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
}
impl Scene {
    pub(crate) fn held_pointer_buttons(&self) -> &[MouseButton] {
        self.pointer_buttons.held()
    }
    pub(crate) fn observe_pointer_buttons_without_hit(&mut self, event: &MouseEvent) {
        self.pointer_hit_path.clear();
        self.pointer_input_blocked = false;
        if let Some(change) = self.pointer_buttons.observe(event) {
            self.queue_button_transition(change, None);
        }
    }
    pub(super) fn queue_button_transition(
        &mut self,
        change: PointerButtonChange,
        target: Option<ElementId>,
    ) {
        self.pending_pointer_buttons.push_back(ButtonTransition {
            change,
            target,
            position: self.mouse_position,
            buttons: self.pointer_buttons.held().to_vec(),
        });
    }
    pub(super) fn cancel_observed_buttons(&mut self, button: Option<MouseButton>) {
        if let Some(change) = self.pointer_buttons.cancel(button) {
            self.queue_button_transition(change, None);
        }
    }
    pub(super) fn take_pointer_button_transition(&mut self) -> Option<ButtonTransition> {
        self.pending_pointer_buttons.pop_front()
    }
    pub(crate) fn notify_pointer_buttons(
        &mut self,
        tree: &LayoutTree,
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
            let target = event
                .target
                .filter(|target| self.observed_pointer_target_is_available(tree, *target));
            errors.record(self.pointer_button_observers.notify(
                crate::interaction::PointerButtonEvent {
                    pointer: crate::interaction::WindowPointer::new(
                        event.position,
                        target,
                        tree,
                        &event.buttons,
                    ),
                    change: event.change,
                },
                // A live disabled/hidden owner still needs to retire its pressed presentation.
                |owner| tree.has_node(owner),
            ));
        }
        errors.finish()
    }
    fn observed_pointer_target_is_available(&self, tree: &LayoutTree, target: ElementId) -> bool {
        self.node_is_live_available(tree, target) && self.is_in_active_pointer_scope(tree, target)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
            .observe(&MouseEvent::Down {
                button: MouseButton::Left,
            })
            .unwrap();
        scene.queue_button_transition(change, Some(owner));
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
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Down {
            button: MouseButton::Right,
        });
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
            scene.observe_pointer_buttons_without_hit(&event);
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
    fn observation_without_a_root_cannot_reuse_the_previous_hit_path() {
        let mut scene = Scene::default();
        scene.pointer_hit_path.push(ElementId::new(10));
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Move);
        assert!(scene.pointer_target().is_none());
    }
    #[test]
    fn physical_transitions_without_a_hit_owner_form_a_render_dispatch_barrier() {
        let mut scene = Scene::default();
        let tree = LayoutTree::new();
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Down {
            button: MouseButton::Left,
        });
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
            state.observe(&MouseEvent::Down {
                button: MouseButton::Right
            }),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Right,
                first: true
            })
        );
        assert_eq!(
            state.observe(&MouseEvent::Down {
                button: MouseButton::Left
            }),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Left,
                first: false
            })
        );
        assert_eq!(
            state.observe(&MouseEvent::Up {
                button: MouseButton::Left
            }),
            Some(PointerButtonChange::Released {
                button: MouseButton::Left,
                last: false
            })
        );
        assert_eq!(
            state.observe(&MouseEvent::Down {
                button: MouseButton::Other(65535)
            }),
            Some(PointerButtonChange::Pressed {
                button: MouseButton::Other(65535),
                first: false
            })
        );
        assert_eq!(
            state.observe(&MouseEvent::Up {
                button: MouseButton::Right
            }),
            Some(PointerButtonChange::Released {
                button: MouseButton::Right,
                last: false
            })
        );
        assert_eq!(
            state.observe(&MouseEvent::Up {
                button: MouseButton::Other(65535)
            }),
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
                .observe(&MouseEvent::Up {
                    button: MouseButton::Left
                })
                .is_none()
        );
        state.observe(&MouseEvent::Down {
            button: MouseButton::Left,
        });
        assert!(
            state
                .observe(&MouseEvent::Down {
                    button: MouseButton::Left
                })
                .is_none()
        );
        assert!(state.observe(&MouseEvent::Move).is_none());
        assert_eq!(state.held(), [MouseButton::Left]);
    }
    #[test]
    fn cancellation_never_becomes_a_real_last_release_and_snapshots_remain_ordered() {
        let mut scene = Scene::default();
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Down {
            button: MouseButton::Left,
        });
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Down {
            button: MouseButton::Right,
        });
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
        scene.observe_pointer_buttons_without_hit(&MouseEvent::Up {
            button: MouseButton::Right,
        });
        assert!(scene.take_pointer_button_transition().is_none());
    }
}

#[cfg(all(test, target_os = "windows"))]
mod native_tests;
