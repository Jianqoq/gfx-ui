use crate::{
    core::id::ElementId,
    interaction::{
        component_event::{
            Activated, ActivationSource, Clicked, DragEnded, DragStarted, Dragging, HoveredOut,
            MouseUp,
        },
        flags::Interaction,
        mouse_handler::MouseButton,
    },
    layout::LayoutTree,
};

use super::{DragState, Scene, SceneEvent, collapse_events};

impl Scene {
    pub(super) fn advance_pointer_scope_generation(&mut self) {
        self.pointer_scope_generation = self.pointer_scope_generation.wrapping_add(1);
        if self.pointer_position_known {
            self.request_pointer_boundary_refresh();
        }
        self.motion_hover.reset_where(|_| true);

        // A scope boundary replaces the complete hit-test domain. Retire every old hover now so
        // opening a modal from keyboard/programmatic code cannot leave covered controls hovered
        // until an unrelated MouseMove arrives.
        let mut hovered = self.hovered_components.drain().collect::<Vec<_>>();
        hovered.sort_unstable_by_key(|id| id.as_u64());
        self.pending_focus_cleanup_events
            .extend(hovered.into_iter().map(|id| {
                SceneEvent::HoveredOut(HoveredOut {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                })
            }));

        self.pending_pointer_cursor_reset |= self.current_cursor
            != crate::input::CursorIcon::Default
            || self
                .previous_cursor
                .is_some_and(|(cursor, _)| cursor != crate::input::CursorIcon::Default);
        self.previous_cursor = None;
        self.hover_cursor_override = None;
        self.current_cursor = crate::input::CursorIcon::Default;
        self.drag_cursor_override = None;
        self.pointer_hit_path.clear();
        self.pointer_input_blocked = false;
    }

    /// An explicitly permitted trigger can open a modal while its press is still held.
    /// Carry only a live press from the immediately preceding domain; stale presses never revive.
    pub(super) fn preserve_pointer_passthrough_presses(
        &mut self,
        tree: &LayoutTree,
        target: ElementId,
        previous_generation: u64,
    ) {
        if !self.node_is_live_available(tree, target)
            || !self.is_in_active_pointer_scope(tree, target)
        {
            return;
        }
        let buttons = self
            .mouse_down_scope_generations
            .iter()
            .filter_map(|(button, generation)| {
                if *generation != previous_generation {
                    return None;
                }
                let owner = self.mouse_down_state(*button)?.component_id?;
                (self.node_is_live_available(tree, owner)
                    && super::focus_scope::is_descendant_or_self(tree, owner, target))
                .then_some(*button)
            })
            .collect::<Vec<_>>();
        for button in buttons {
            self.mouse_down_scope_generations
                .insert(button, self.pointer_scope_generation);
        }
    }

    pub(super) fn mouse_down_scope_is_current(&self, button: MouseButton) -> bool {
        self.mouse_down_scope_generations
            .get(&button)
            .is_none_or(|generation| *generation == self.pointer_scope_generation)
    }

    /// Release a failed synthetic press without converting it into a click or activation.
    pub(crate) fn cancel_mouse_press(&mut self, button: MouseButton) -> SceneEvent {
        self.pointer_hover_refresh_pending = None;
        if button == MouseButton::Left {
            self.cancel_left_pointer_capture()
        } else {
            self.cancel_observed_buttons(Some(button));
            self.finish_mouse_up(
                button,
                crate::input::ModifiersState::empty(),
                &[],
                None,
                true,
            )
        }
    }

    /// Forget a failed synthetic keyboard press without emitting its matching activation.
    pub(crate) fn cancel_keyboard_press(&mut self) {
        self.space_activation_target = None;
    }

    /// Native capture loss retires pointer ownership without cancelling keyboard activation.
    pub(crate) fn cancel_pointer_transactions(&mut self) -> SceneEvent {
        self.pointer_hover_refresh_pending = None;
        self.cancel_observed_buttons(None);
        let mut buttons = vec![MouseButton::Left, MouseButton::Right, MouseButton::Middle];
        buttons.extend(self.other_mouse_down_states.keys().copied());
        let events = buttons
            .into_iter()
            .map(|button| self.cancel_mouse_press(button))
            .filter(|event| !matches!(event, SceneEvent::None))
            .collect();
        self.cancel_native_window_drag_request();
        collapse_events(events)
    }

    /// Focus loss and automation reset retire both pointer and keyboard transactions.
    pub(crate) fn cancel_input_transactions(&mut self) -> SceneEvent {
        let event = self.cancel_pointer_transactions();
        self.cancel_keyboard_press();
        event
    }

    /// Complete a pointer press transaction against the component that originally received it.
    ///
    /// `MouseUp` always goes to the original press owner. Conventional clicks require the same
    /// owner at release. Opted-in controls route clicks through both committed hit endpoints.
    pub(super) fn handle_mouse_up(
        &mut self,
        button: MouseButton,
        modifiers: crate::input::ModifiersState,
        hit_ids: &[ElementId],
        tree: Option<&LayoutTree>,
    ) -> SceneEvent {
        self.finish_mouse_up(button, modifiers, hit_ids, tree, false)
    }
    fn finish_mouse_up(
        &mut self,
        button: MouseButton,
        modifiers: crate::input::ModifiersState,
        hit_ids: &[ElementId],
        tree: Option<&LayoutTree>,
        cancelled: bool,
    ) -> SceneEvent {
        let click_suppressed =
            button == MouseButton::Left && self.primary_click_suppressed.replace(false);
        if button == MouseButton::Left {
            self.drag_cursor_override = None;
        }
        let capture_scope_is_current = self.mouse_down_scope_is_current(button);
        let down_state = self.take_mouse_down_state(button);
        let mut events = Vec::new();

        if let Some(down_state) = down_state
            && let Some(component_id) = down_state.component_id
        {
            debug_assert_eq!(down_state.button, button);
            let released_target = (!cancelled && capture_scope_is_current)
                .then(|| {
                    self.first_hit_with(
                        hit_ids,
                        Interaction::PRESSABLE
                            | Interaction::CLICKABLE
                            | Interaction::ACTIVATABLE
                            | Interaction::DRAGGABLE,
                    )
                })
                .flatten();
            events.push(SceneEvent::MouseUp(MouseUp {
                id: component_id,
                press_target: component_id,
                released_over_target: released_target == Some(component_id),
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                button,
                modifiers,
                cancelled,
            }));

            if button == MouseButton::Left
                && let Some(drag_state) = self.drag_state.take()
            {
                events.push(SceneEvent::DragEnded(DragEnded {
                    id: drag_state.component_id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    total_dx: self.mouse_position.0 - drag_state.start_x,
                    total_dy: self.mouse_position.1 - drag_state.start_y,
                    cancelled: false,
                }));
                return collapse_events(events);
            }

            if !click_suppressed && let Some(released_target) = released_target {
                // Clicked keeps the press position. Semantic activation uses the release.
                let clicked = Clicked {
                    id: component_id,
                    x: down_state.x,
                    y: down_state.y,
                    button,
                    modifiers,
                };
                let activation_source = ActivationSource::Pointer {
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                    modifiers,
                };
                if let (MouseButton::Left, Some(tree), Some(origin), Some(&released_leaf)) =
                    (button, tree, down_state.click_origin, hit_ids.first())
                {
                    events.extend(self.complete_descendant_click(
                        tree,
                        origin,
                        released_leaf,
                        clicked,
                        activation_source,
                    ));
                } else if released_target == component_id
                    && let Some(flags) = self.flags.get(&component_id)
                {
                    let interaction = flags.interaction_flags.get();
                    if interaction.contains(Interaction::CLICKABLE) {
                        events.push(SceneEvent::Clicked(clicked));
                    }
                    if button == MouseButton::Left && interaction.contains(Interaction::ACTIVATABLE)
                    {
                        events.push(SceneEvent::Activated(Activated {
                            id: component_id,
                            source: activation_source,
                        }));
                    }
                }
            }
        } else if button == MouseButton::Left {
            self.drag_state = None;
        }

        collapse_events(events)
    }

    /// Continue a valid primary-button capture or terminate one invalidated by a modal boundary.
    ///
    /// Invalid captures still receive their matching cleanup events so components cannot retain
    /// pressed or dragging visuals, but they never receive a new drag/click/activation event.
    pub(super) fn handle_captured_pointer_move(&mut self, tree: &LayoutTree) -> Option<SceneEvent> {
        let button = MouseButton::Left;
        let down_state = self.mouse_down_state(button);
        let owner = down_state.and_then(|state| state.component_id);
        let capture_is_valid = owner.is_some_and(|id| {
            self.mouse_down_scope_is_current(button)
                && self.is_in_active_pointer_scope(tree, id)
                && self.is_paint_visible(id)
                && self.flags.get(&id).is_some_and(|flags| {
                    flags.is_enabled()
                        && flags.visible.is_visible()
                        && flags.interaction_flags.get().contains(
                            Interaction::PRESSABLE
                                | Interaction::CLICKABLE
                                | Interaction::ACTIVATABLE
                                | Interaction::DRAGGABLE,
                        )
                })
        });

        if owner.is_some() && !capture_is_valid {
            return Some(self.cancel_left_pointer_capture());
        }

        if self.drag_state.is_none() {
            let (down_state, component_id) = (down_state?, owner?);
            if !self.accepts_interaction(tree, component_id, Interaction::DRAGGABLE) {
                return None;
            }
            self.drag_state = Some(DragState {
                component_id,
                start_x: down_state.x,
                start_y: down_state.y,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
            });
            return Some(SceneEvent::DragStarted(DragStarted {
                id: component_id,
                start_x: down_state.x,
                start_y: down_state.y,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                modifiers: self.left_drag_modifiers,
            }));
        }

        if !capture_is_valid
            || owner.is_some_and(|id| !self.accepts_interaction(tree, id, Interaction::DRAGGABLE))
        {
            return Some(self.cancel_left_pointer_capture());
        }

        let Some(drag_state) = self
            .drag_state
            .as_mut()
            .filter(|drag| Some(drag.component_id) == owner)
        else {
            return Some(self.cancel_left_pointer_capture());
        };
        let dx = self.mouse_position.0 - drag_state.x;
        let dy = self.mouse_position.1 - drag_state.y;
        let total_dx = self.mouse_position.0 - drag_state.start_x;
        let total_dy = self.mouse_position.1 - drag_state.start_y;
        drag_state.x = self.mouse_position.0;
        drag_state.y = self.mouse_position.1;
        Some(SceneEvent::Dragging(Dragging {
            id: drag_state.component_id,
            x: self.mouse_position.0,
            y: self.mouse_position.1,
            dx,
            dy,
            total_dx,
            total_dy,
        }))
    }

    fn cancel_left_pointer_capture(&mut self) -> SceneEvent {
        self.cancel_observed_buttons(Some(MouseButton::Left));
        self.outside_click_scope = None;
        let down_state = self.take_mouse_down_state(MouseButton::Left);
        let drag_state = self.drag_state.take();
        self.drag_cursor_override = None;
        let mut events = Vec::with_capacity(2);

        if let Some(component_id) = down_state.and_then(|state| state.component_id) {
            events.push(SceneEvent::MouseUp(MouseUp {
                id: component_id,
                press_target: component_id,
                released_over_target: false,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                button: MouseButton::Left,
                modifiers: crate::input::ModifiersState::empty(),
                cancelled: true,
            }));
        }
        if let Some(drag_state) = drag_state {
            events.push(SceneEvent::DragEnded(DragEnded {
                id: drag_state.component_id,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                total_dx: self.mouse_position.0 - drag_state.start_x,
                total_dy: self.mouse_position.1 - drag_state.start_y,
                cancelled: true,
            }));
        }
        collapse_events(events)
    }
}
