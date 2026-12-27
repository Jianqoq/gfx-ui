use std::time::Instant;

use super::super::{
    AutomationSelector, UiAutomationError, action::validate_index_scroll_target,
    gesture::drag_position, query::resolve_automation_node,
};
use crate::{
    build::Widget,
    elements::build::WidgetInit,
    frame::FrameTransaction,
    ids::ElementId,
    interaction::{
        component_event::{ScrollToIndex, SetValueRequested, ValueActionSource},
        keyboard::input::KeyInput,
        mouse_handler::MouseEvent,
    },
    scene::scene::{SceneEvent, handle_event},
    semantics::AutomationValue,
    utils::async_executor::AsyncExecutor,
    window::{frame_transaction, input_dispatch, ui::AutomationScrollPlan, window::WindowState},
};

pub(super) enum AutomationFrame<T> {
    Ready(T),
    Deferred,
}

pub(super) fn begin_element_pointer_press<
    W: Widget + WidgetInit + crate::build::FrameWidget + 'static,
>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    target: ElementId,
    position: (f32, f32),
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    require_pointer_target(
        state.ui.automation_pointer_target(position)?,
        target,
        selector,
    )?;
    input_dispatch::move_mouse(&mut state.ui, &state.window, position, async_executor)?;
    // Hover callbacks may rebuild or reorder the tree. Validate the live hit path again before
    // sending MouseDown so an occluder cannot receive focus or pressed state on a failed action.
    require_pointer_target(
        state.ui.automation_pointer_target(position)?,
        target,
        selector,
    )?;

    if let Err(error) = input_dispatch::mouse(
        &mut state.ui,
        &state.window,
        MouseEvent::Down {
            button: crate::input::MouseButton::Left,
        },
        state.modifiers_state,
        async_executor,
    ) {
        return Err(crate::errors::TeardownErrors::with_cleanup(
            error.into(),
            input_dispatch::cancel_mouse_press(
                &mut state.ui,
                &state.window,
                crate::input::MouseButton::Left,
                async_executor,
            )
            .map(|_| ())
            .map_err(anyhow::Error::from),
        ));
    }
    Ok(())
}

fn require_pointer_target(
    actual: Option<ElementId>,
    expected: ElementId,
    selector: &AutomationSelector,
) -> anyhow::Result<()> {
    if actual == Some(expected) {
        Ok(())
    } else {
        Err(element_not_hit(selector))
    }
}

fn element_not_hit(selector: &AutomationSelector) -> anyhow::Error {
    anyhow::Error::new(UiAutomationError::ElementNotHit {
        selector: selector.clone(),
    })
}

pub(super) fn set_element_value<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    value: &AutomationValue,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<AutomationFrame<()>> {
    let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())? else {
        return Ok(AutomationFrame::Deferred);
    };
    let node = resolve_automation_node(&snapshot, selector).map_err(anyhow::Error::new)?;
    if !node.value_settable {
        return Err(anyhow::Error::new(
            UiAutomationError::ElementValueReadOnly {
                selector: selector.clone(),
            },
        ));
    }
    handle_event(
        &mut state.ui,
        &SceneEvent::SetValueRequested(SetValueRequested {
            id: ElementId::new(node.id.as_u64()),
            value: value.clone(),
            source: ValueActionSource::Automation,
        }),
        async_executor,
    )?;
    Ok(AutomationFrame::Ready(()))
}

pub(super) fn drag_element<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    to: (f32, f32),
    steps: usize,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<AutomationFrame<()>> {
    let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())? else {
        return Ok(AutomationFrame::Deferred);
    };
    let node = resolve_automation_node(&snapshot, selector).map_err(anyhow::Error::new)?;
    let Some(from) = node.bounds.center() else {
        return Err(anyhow::Error::new(UiAutomationError::ElementHasNoBounds {
            selector: selector.clone(),
        }));
    };
    let target = ElementId::new(node.id.as_u64());
    begin_element_pointer_press(state, selector, target, from, async_executor)?;

    for step in 1..=steps {
        let position = drag_position(from, to, step, steps).map_err(anyhow::Error::new)?;
        if let Err(error) =
            input_dispatch::move_mouse(&mut state.ui, &state.window, position, async_executor)
        {
            // Element drags own the same failure-total cleanup as coordinate drags. Preserve
            // cleanup causes instead of losing them in this older action path.
            return Err(crate::errors::TeardownErrors::with_cleanup(
                error.into(),
                input_dispatch::cancel_mouse_press(
                    &mut state.ui,
                    &state.window,
                    crate::input::MouseButton::Left,
                    async_executor,
                )
                .map(|_| ())
                .map_err(anyhow::Error::from),
            ));
        }
    }
    state.ui.scene.cancel_native_window_drag_request();
    input_dispatch::mouse(
        &mut state.ui,
        &state.window,
        MouseEvent::Up {
            button: crate::input::MouseButton::Left,
        },
        state.modifiers_state,
        async_executor,
    )?;
    Ok(AutomationFrame::Ready(()))
}

pub(super) fn type_text_element<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    text: &str,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<AutomationFrame<()>> {
    let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())? else {
        return Ok(AutomationFrame::Deferred);
    };
    let node = resolve_automation_node(&snapshot, selector).map_err(anyhow::Error::new)?;
    if !node.focusable {
        return Err(anyhow::Error::new(UiAutomationError::ElementNotFocusable {
            selector: selector.clone(),
        }));
    }
    if !state
        .ui
        .focus_automation_element(ElementId::new(node.id.as_u64()), true, async_executor)?
    {
        return Err(anyhow::Error::new(UiAutomationError::ElementDidNotFocus {
            selector: selector.clone(),
        }));
    }
    if text.is_empty() {
        return Ok(AutomationFrame::Ready(()));
    }

    super::input_actions::press_key(state, KeyInput::text(text.to_owned()), async_executor)?;
    Ok(AutomationFrame::Ready(()))
}

pub(super) fn scroll_element_into_view<
    W: Widget + WidgetInit + crate::build::FrameWidget + 'static,
>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<AutomationFrame<()>> {
    const MAX_SCROLL_STEPS: usize = 128;
    const MAX_STAGNANT_STEPS: usize = 3;

    let mut previous_center = None;
    let mut stagnant_steps = 0;
    for _ in 0..MAX_SCROLL_STEPS {
        let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())?
        else {
            return Ok(AutomationFrame::Deferred);
        };
        let node = resolve_automation_node(&snapshot, selector).map_err(anyhow::Error::new)?;
        let Some(center) = node.bounds.center() else {
            return Err(anyhow::Error::new(UiAutomationError::ElementHasNoBounds {
                selector: selector.clone(),
            }));
        };
        stagnant_steps = if previous_center.is_some_and(|previous: (f32, f32)| {
            (previous.0 - center.0).abs() < 0.01 && (previous.1 - center.1).abs() < 0.01
        }) {
            stagnant_steps + 1
        } else {
            0
        };
        if stagnant_steps == MAX_STAGNANT_STEPS {
            return Err(anyhow::Error::new(
                UiAutomationError::ScrollDidNotConverge {
                    selector: selector.clone(),
                },
            ));
        }
        previous_center = Some(center);

        match state
            .ui
            .automation_scroll_plan(ElementId::new(node.id.as_u64()), node.bounds)?
        {
            AutomationScrollPlan::Visible => return Ok(AutomationFrame::Ready(())),
            AutomationScrollPlan::Unavailable => {
                return Err(anyhow::Error::new(
                    UiAutomationError::ElementNotScrollable {
                        selector: selector.clone(),
                    },
                ));
            }
            AutomationScrollPlan::Scroll {
                controllers,
                delta_x,
                delta_y,
            } => state.ui.dispatch_automation_scroll(
                &controllers,
                delta_x,
                delta_y,
                async_executor,
            )?,
        }
        match frame_transaction::render_frame(state, Instant::now())? {
            FrameTransaction::Presented(()) => {}
            FrameTransaction::Deferred(_) => return Ok(AutomationFrame::Deferred),
        }
    }
    Err(anyhow::Error::new(
        UiAutomationError::ScrollDidNotConverge {
            selector: selector.clone(),
        },
    ))
}

pub(super) fn scroll_element_to_index<
    W: Widget + WidgetInit + crate::build::FrameWidget + 'static,
>(
    state: &mut WindowState<W>,
    selector: &AutomationSelector,
    index: usize,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<AutomationFrame<()>> {
    let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())? else {
        return Ok(AutomationFrame::Deferred);
    };
    let node = resolve_automation_node(&snapshot, selector).map_err(anyhow::Error::new)?;
    validate_index_scroll_target(&node, selector, index).map_err(anyhow::Error::new)?;
    state.ui.handle_scroll_to_index(
        ScrollToIndex {
            id: ElementId::new(node.id.as_u64()),
            index,
        },
        async_executor,
    )?;
    let AutomationFrame::Ready(_) = current_semantics(state, Instant::now())? else {
        return Ok(AutomationFrame::Deferred);
    };
    Ok(AutomationFrame::Ready(()))
}

pub(super) fn current_semantics<W: Widget + crate::build::FrameWidget>(
    state: &mut WindowState<W>,
    now: Instant,
) -> anyhow::Result<AutomationFrame<(crate::semantics::AutomationSnapshot, bool)>> {
    let rendered = state.ui.automation_frame_pending() || state.pending_viewport_resize.is_some();
    if rendered
        && matches!(
            frame_transaction::render_frame(state, now)?,
            FrameTransaction::Deferred(_)
        )
    {
        return Ok(AutomationFrame::Deferred);
    }
    Ok(AutomationFrame::Ready((
        state.ui.automation_snapshot()?,
        rendered,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_preflight_rejects_an_occluding_interaction_target() {
        let expected = ElementId::new(1);
        let occluder = ElementId::new(2);
        let selector = AutomationSelector::by_id("covered");

        assert!(require_pointer_target(Some(expected), expected, &selector).is_ok());
        let error = require_pointer_target(Some(occluder), expected, &selector).unwrap_err();
        assert!(matches!(
            error.downcast_ref::<UiAutomationError>(),
            Some(UiAutomationError::ElementNotHit { selector: failed }) if failed == &selector
        ));
    }
}
