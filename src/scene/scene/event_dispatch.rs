use crate::{
    build::Widget,
    core::{
        event::{
            BUBBLE_ACTIVATED, BUBBLE_BLURRED, BUBBLE_CLICKED, BUBBLE_DESELECTED, BUBBLE_DRAG_ENDED,
            BUBBLE_DRAG_STARTED, BUBBLE_DRAGGING, BUBBLE_FOCUSED, BUBBLE_HOVERED,
            BUBBLE_HOVERED_OUT, BUBBLE_MOUSE_DOWN, BUBBLE_MOUSE_MOVE, BUBBLE_MOUSE_UP,
            BUBBLE_SELECTED, BUBBLE_WHEEL, BubbleFlags,
        },
        id::ElementId,
    },
    interaction::component_event::{
        AccessibilityFocusRequested, Activated, Blurred, Clicked, Deselected, DismissRequested,
        DragEnded, DragStarted, Dragging, Focused, Hovered, HoveredOut, MouseDown, MouseMove,
        MouseUp, Selected, SetValueRequested, Wheel,
    },
    interaction::flags::Interaction,
    layout::LayoutTree,
    ui::UI,
    utils::async_executor::AsyncExecutor,
};

use super::{Scene, SceneEvent};

fn should_bubble(scene: &Scene, component_id: ElementId, flag: BubbleFlags) -> bool {
    scene
        .flags
        .get(&component_id)
        .is_some_and(|flags| flags.bubble_flags.get() & flag != 0)
}

fn has_scroll_delta(delta_x: f32, delta_y: f32) -> bool {
    delta_x != 0.0 || delta_y != 0.0
}

fn nearest_scrollable_ancestor(
    scene: &Scene,
    tree: &LayoutTree,
    component_id: ElementId,
) -> Option<ElementId> {
    scene.next_scroll_target(tree, component_id, Interaction::SCROLLABLE, false)
}

fn wheel_propagation_target(
    scene: &Scene,
    tree: &LayoutTree,
    component_id: ElementId,
) -> Option<ElementId> {
    if should_bubble(scene, component_id, BUBBLE_WHEEL) {
        scene.next_scroll_target(tree, component_id, Interaction::SCROLLABLE, true)
    } else {
        nearest_scrollable_ancestor(scene, tree, component_id)
    }
}

fn propagate_remaining_wheel<W: Widget>(
    ui: &mut UI<W>,
    component_id: ElementId,
    wheel: Wheel,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let Some(id) = wheel_propagation_target(ui.scene(), ui.tree(), component_id) else {
        return Ok(());
    };
    handle_event_inner(
        ui,
        &SceneEvent::Wheel(Wheel { id, ..wheel }),
        async_executor,
    )?;
    Ok(())
}

pub(super) fn collapse_events(mut events: Vec<SceneEvent>) -> SceneEvent {
    match events.len() {
        0 => SceneEvent::None,
        1 => events.pop().expect("one event exists"),
        _ => SceneEvent::MultiEvent(events),
    }
}

/// MouseUp and DragEnded are both required retirement events. A failed release callback cannot
/// skip another cleanup event; ordinary input groups retain their fail-fast dispatch semantics.
pub(super) fn handle_cancellation_inner<W: Widget>(
    ui: &mut UI<W>,
    event: &SceneEvent,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    if let SceneEvent::MultiEvent(events) = event {
        let mut errors = crate::errors::TeardownErrors::default();
        for event in events {
            errors.record(handle_cancellation_inner(ui, event, async_executor));
        }
        errors.finish_anyhow()
    } else {
        handle_event_inner(ui, event, async_executor)
    }
}

pub(super) fn handle_event_inner<W: Widget>(
    ui: &mut UI<W>,
    event: &SceneEvent,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    match event {
        SceneEvent::MouseDown(mouse_down) => {
            ui.handle_mouse_down(*mouse_down, async_executor)?;
            if should_bubble(ui.scene(), mouse_down.id, BUBBLE_MOUSE_DOWN) {
                bubble_to_parent(ui, mouse_down.id, event, async_executor)?;
            }
        }
        SceneEvent::MouseUp(mouse_up) => {
            ui.handle_mouse_up(*mouse_up, async_executor)?;
            if should_bubble(ui.scene(), mouse_up.id, BUBBLE_MOUSE_UP) {
                bubble_to_parent(ui, mouse_up.id, event, async_executor)?;
            }
        }
        SceneEvent::MouseMove(mouse_move) => {
            ui.handle_mouse_move(*mouse_move, async_executor)?;
            if should_bubble(ui.scene(), mouse_move.id, BUBBLE_MOUSE_MOVE) {
                bubble_to_parent(ui, mouse_move.id, event, async_executor)?;
            }
        }
        SceneEvent::Clicked(clicked) => {
            ui.scene.notify_pointer_releases(&ui.tree)?;
            let stopped = ui.handle_clicked(*clicked, async_executor)?;
            if !stopped && should_bubble(ui.scene(), clicked.id, BUBBLE_CLICKED) {
                bubble_to_parent(ui, clicked.id, event, async_executor)?;
            }
        }
        SceneEvent::DescendantClick {
            clicked,
            activation,
            scope_generation,
            pointer_hits,
        } => {
            ui.scene.notify_pointer_releases(&ui.tree)?;
            super::descendant_click::dispatch(
                ui,
                *clicked,
                *activation,
                *scope_generation,
                *pointer_hits,
                async_executor,
            )?;
        }
        SceneEvent::Activated(activated) => {
            ui.scene.notify_pointer_releases(&ui.tree)?;
            dispatch_activation(ui, *activated, None, async_executor)?;
        }
        SceneEvent::AccessibilityFocusRequested(request) => {
            ui.handle_accessibility_focus_requested(*request, async_executor)?;
        }
        SceneEvent::DismissRequested(request) => {
            ui.handle_dismiss_requested(*request, async_executor)?;
        }
        SceneEvent::SetValueRequested(request) => {
            ui.handle_set_value_requested(request.clone(), async_executor)?;
        }
        SceneEvent::Hovered(hovered) => {
            ui.handle_hovered(*hovered, async_executor)?;
            if should_bubble(ui.scene(), hovered.id, BUBBLE_HOVERED) {
                bubble_to_parent(ui, hovered.id, event, async_executor)?;
            }
        }
        SceneEvent::HoveredOut(hovered_out) => {
            ui.handle_hovered_out(*hovered_out, async_executor)?;
            if should_bubble(ui.scene(), hovered_out.id, BUBBLE_HOVERED_OUT) {
                bubble_to_parent(ui, hovered_out.id, event, async_executor)?;
            }
        }
        SceneEvent::DragStarted(drag_started) => {
            ui.handle_drag_started(*drag_started, async_executor)?;
            if should_bubble(ui.scene(), drag_started.id, BUBBLE_DRAG_STARTED) {
                bubble_to_parent(ui, drag_started.id, event, async_executor)?;
            }
        }
        SceneEvent::Dragging(dragging) => {
            ui.handle_dragging(*dragging, async_executor)?;
            if should_bubble(ui.scene(), dragging.id, BUBBLE_DRAGGING) {
                bubble_to_parent(ui, dragging.id, event, async_executor)?;
            }
        }
        SceneEvent::DragEnded(drag_ended) => {
            ui.handle_drag_ended(*drag_ended, async_executor)?;
            if should_bubble(ui.scene(), drag_ended.id, BUBBLE_DRAG_ENDED) {
                bubble_to_parent(ui, drag_ended.id, event, async_executor)?;
            }
        }
        SceneEvent::Focused(focused) => {
            ui.handle_focused(*focused, async_executor)?;
            ui.handle_descendant_focus(*focused, async_executor)?;
            if should_bubble(ui.scene(), focused.id, BUBBLE_FOCUSED) {
                bubble_to_parent(ui, focused.id, event, async_executor)?;
            }
        }
        SceneEvent::Blurred(blurred) => {
            ui.handle_blurred(*blurred, async_executor)?;
            if should_bubble(ui.scene(), blurred.id, BUBBLE_BLURRED) {
                bubble_to_parent(ui, blurred.id, event, async_executor)?;
            }
        }
        SceneEvent::Selected(selected) => {
            ui.handle_selected(*selected, async_executor)?;
            if should_bubble(ui.scene(), selected.id, BUBBLE_SELECTED) {
                bubble_to_parent(ui, selected.id, event, async_executor)?;
            }
        }
        SceneEvent::Deselected(deselected) => {
            ui.handle_deselected(*deselected, async_executor)?;
            if should_bubble(ui.scene(), deselected.id, BUBBLE_DESELECTED) {
                bubble_to_parent(ui, deselected.id, event, async_executor)?;
            }
        }
        SceneEvent::Wheel(wheel) => {
            let remaining = ui.handle_wheel(*wheel, async_executor)?;
            if has_scroll_delta(remaining.delta_x, remaining.delta_y) {
                propagate_remaining_wheel(ui, wheel.id, remaining, async_executor)?;
            }
        }
        SceneEvent::MultiEvent(events) => {
            for event in events {
                handle_event_inner(ui, event, async_executor)?;
            }
        }
        SceneEvent::None => {}
    }
    Ok(())
}

pub(super) fn dispatch_activation<W: Widget>(
    ui: &mut UI<W>,
    origin: Activated,
    release_click_device: Option<crate::interaction::PointerDevice>,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let default = ui.activation_default(origin.id);
    let mut current = origin;
    let mut prevented = false;
    loop {
        prevented = ui.handle_activated(
            current,
            current.id == origin.id,
            prevented,
            release_click_device,
            async_executor,
        )?;
        if !should_bubble(ui.scene(), current.id, BUBBLE_ACTIVATED) {
            break;
        }
        let Some(parent) = ui
            .tree()
            .node(current.id)
            .ok()
            .and_then(|node| node.parent())
        else {
            break;
        };
        current.id = parent.id();
    }
    // A callback may have retired or replaced the default before the route finished.
    if !prevented && let Some(action) = default {
        ui.run_activation_default(origin, action, release_click_device, async_executor)?;
    }
    Ok(())
}

fn bubble_to_parent<W: Widget>(
    ui: &mut UI<W>,
    component_id: ElementId,
    event: &SceneEvent,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    // Removing an event owner cancels further bubbling, rather than probing a dead Taffy key.
    let Ok(node) = ui.tree().node(component_id) else {
        return Ok(());
    };
    let Some(parent) = node.parent() else {
        return Ok(());
    };
    let parent_event = transform_event_for_parent(parent.id(), event);
    handle_event_inner(ui, &parent_event, async_executor)
}

fn transform_event_for_parent(parent_id: ElementId, event: &SceneEvent) -> SceneEvent {
    match event {
        SceneEvent::MouseDown(event) => SceneEvent::MouseDown(MouseDown {
            id: parent_id,
            ..*event
        }),
        SceneEvent::MouseUp(event) => SceneEvent::MouseUp(MouseUp {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Clicked(event) => SceneEvent::Clicked(Clicked {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Activated(event) => SceneEvent::Activated(Activated {
            id: parent_id,
            ..*event
        }),
        SceneEvent::DismissRequested(event) => SceneEvent::DismissRequested(DismissRequested {
            id: parent_id,
            ..*event
        }),
        SceneEvent::AccessibilityFocusRequested(_) => {
            SceneEvent::AccessibilityFocusRequested(AccessibilityFocusRequested { id: parent_id })
        }
        SceneEvent::SetValueRequested(event) => SceneEvent::SetValueRequested(SetValueRequested {
            id: parent_id,
            ..event.clone()
        }),
        SceneEvent::Hovered(event) => SceneEvent::Hovered(Hovered {
            id: parent_id,
            ..*event
        }),
        SceneEvent::HoveredOut(event) => SceneEvent::HoveredOut(HoveredOut {
            id: parent_id,
            ..*event
        }),
        SceneEvent::DragStarted(event) => SceneEvent::DragStarted(DragStarted {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Dragging(event) => SceneEvent::Dragging(Dragging {
            id: parent_id,
            ..*event
        }),
        SceneEvent::DragEnded(event) => SceneEvent::DragEnded(DragEnded {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Focused(event) => SceneEvent::Focused(Focused {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Blurred(event) => SceneEvent::Blurred(Blurred {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Selected(_) => SceneEvent::Selected(Selected { id: parent_id }),
        SceneEvent::Deselected(_) => SceneEvent::Deselected(Deselected { id: parent_id }),
        SceneEvent::MouseMove(event) => SceneEvent::MouseMove(MouseMove {
            id: parent_id,
            ..*event
        }),
        SceneEvent::Wheel(event) => SceneEvent::Wheel(Wheel {
            id: parent_id,
            ..*event
        }),
        SceneEvent::DescendantClick { .. } | SceneEvent::MultiEvent(_) | SceneEvent::None => {
            event.clone()
        }
    }
}

#[cfg(test)]
mod scroll_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::{
        component_event::{ActivationSource, DismissSource},
        mouse_handler::MouseButton,
    };

    // Regression: bubbling used to leave several event variants addressed to the child, so their
    // parent hooks were silently skipped. Keep the exhaustive owner rewrite here with its policy.
    #[test]
    fn bubbling_keeps_pointer_press_modifiers_and_coordinates() {
        let modifiers = crate::input::ModifiersState::ALT | crate::input::ModifiersState::SHIFT;
        let original = SceneEvent::MouseDown(MouseDown {
            id: ElementId::new(1),
            x: 7.0,
            y: 9.0,
            button: MouseButton::Right,
            modifiers,
        });
        let SceneEvent::MouseDown(event) = transform_event_for_parent(ElementId::new(2), &original)
        else {
            panic!("event kind changed");
        };
        assert_eq!(
            (event.x, event.y, event.button, event.modifiers),
            (7.0, 9.0, MouseButton::Right, modifiers)
        );
    }
    #[test]
    fn parent_transform_replaces_the_owner_for_every_bubbling_event() {
        let child = ElementId::new(1);
        let parent = ElementId::new(2);
        let events = [
            SceneEvent::MouseDown(MouseDown {
                id: child,
                x: 0.0,
                y: 0.0,
                button: MouseButton::Left,
                modifiers: crate::input::ModifiersState::CONTROL,
            }),
            SceneEvent::MouseUp(MouseUp {
                id: child,
                press_target: child,
                released_over_target: false,
                x: 0.0,
                y: 0.0,
                button: MouseButton::Left,
                modifiers: crate::input::ModifiersState::ALT | crate::input::ModifiersState::SHIFT,
                cancelled: true,
            }),
            SceneEvent::Clicked(Clicked {
                id: child,
                x: 0.0,
                y: 0.0,
                button: MouseButton::Left,
                modifiers: crate::input::ModifiersState::empty(),
            }),
            SceneEvent::Activated(Activated {
                id: child,
                source: ActivationSource::Keyboard,
            }),
            SceneEvent::DismissRequested(DismissRequested {
                id: child,
                source: DismissSource::Escape,
            }),
            SceneEvent::Hovered(Hovered {
                id: child,
                x: 0.0,
                y: 0.0,
            }),
            SceneEvent::HoveredOut(HoveredOut {
                id: child,
                x: 0.0,
                y: 0.0,
            }),
            SceneEvent::DragStarted(DragStarted {
                id: child,
                start_x: 0.0,
                start_y: 0.0,
                x: 0.0,
                y: 0.0,
                modifiers: crate::input::ModifiersState::empty(),
            }),
            SceneEvent::Dragging(Dragging {
                id: child,
                x: 0.0,
                y: 0.0,
                dx: 0.0,
                dy: 0.0,
                total_dx: 0.0,
                total_dy: 0.0,
            }),
            SceneEvent::DragEnded(DragEnded {
                id: child,
                x: 0.0,
                y: 0.0,
                total_dx: 0.0,
                total_dy: 0.0,
                cancelled: true,
            }),
            SceneEvent::Focused(Focused {
                id: child,
                related_target: Some(child),
                origin: crate::interaction::component_event::FocusOrigin::KeyboardNavigation {
                    reverse: true,
                },
                focus_visible: false,
            }),
            SceneEvent::Blurred(Blurred {
                id: child,
                x: 0.0,
                y: 0.0,
            }),
            SceneEvent::Selected(Selected { id: child }),
            SceneEvent::Deselected(Deselected { id: child }),
            SceneEvent::MouseMove(MouseMove {
                id: child,
                x: 0.0,
                y: 0.0,
                movement_x: 2.5,
                movement_y: -7.25,
            }),
            SceneEvent::Wheel(Wheel {
                id: child,
                x: 0.0,
                y: 0.0,
                delta_x: 0.0,
                delta_y: 1.0,
                modifiers: crate::input::ModifiersState::empty(),
            }),
        ];

        for event in events {
            let transformed = transform_event_for_parent(parent, &event);
            assert_eq!(
                transformed.id(),
                Some(parent),
                "event type {:?}: id was not replaced with parent id",
                std::mem::discriminant(&event),
            );
            if let SceneEvent::Focused(focused) = &transformed {
                assert_eq!(focused.related_target, Some(child));
                assert_eq!(
                    focused.origin,
                    crate::interaction::component_event::FocusOrigin::KeyboardNavigation {
                        reverse: true
                    }
                );
            }
            if let SceneEvent::MouseUp(mouse_up) = transformed {
                assert_eq!(mouse_up.press_target, child);
                assert!(!mouse_up.released_over_target);
                assert!(mouse_up.cancelled);
                assert_eq!(
                    mouse_up.modifiers,
                    crate::input::ModifiersState::ALT | crate::input::ModifiersState::SHIFT
                );
            }
        }
    }
}
