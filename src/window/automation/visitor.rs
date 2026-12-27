use std::time::Instant;

mod element_actions;
mod input_actions;

use crate::{
    app::Window,
    build::Widget,
    elements::build::WidgetInit,
    frame::FrameTransaction,
    ids::ElementId,
    interaction::{PointerDevice, keyboard::input::KeyInput, mouse_handler::MouseEvent},
    utils::async_executor::AsyncExecutor,
    window::{
        frame_transaction,
        input_dispatch::{self, ResizeRequest},
        multi_window::AppVisitor,
        platform_window::PlatformWindowId,
        resize_tracker::ResizeWait,
    },
};

use crate::build::WidgetTraceCollect;

trait AutomationWidget: Widget + WidgetTraceCollect + input_dispatch::PointerWidget {}

impl<T: Widget + WidgetTraceCollect> AutomationWidget for T {}

use super::{UiAction, UiActionOutput, UiAutomationError, query::resolve_automation_node};
use element_actions::{
    AutomationFrame, begin_element_pointer_press, current_semantics, drag_element,
    scroll_element_into_view, scroll_element_to_index, set_element_value, type_text_element,
};
use input_actions::{click, drag, press_key};

pub(crate) enum UiActionDispatch {
    Complete(Result<UiActionOutput, UiAutomationError>),
    SemanticSnapshot {
        result: Result<UiActionOutput, UiAutomationError>,
        rendered: bool,
    },
    ResizePending(ResizeWait),
    Deferred(UiAction),
}

pub(crate) struct UiActionVisitor {
    target: PlatformWindowId,
    action: Option<UiAction>,
    result: UiActionDispatch,
}

impl UiActionVisitor {
    pub(crate) fn new(target: PlatformWindowId, action: UiAction) -> Self {
        Self {
            target,
            action: Some(action),
            result: UiActionDispatch::Complete(Err(UiAutomationError::WindowNotFound)),
        }
    }

    pub(crate) fn finish(self) -> UiActionDispatch {
        self.result
    }

    fn visit_window<W: Widget + WidgetInit + AutomationWidget + 'static>(
        &mut self,
        window: &mut Window<W>,
    ) {
        if !window.is_window_id(self.target) {
            return;
        }
        // Completion belongs to the consumed action. Re-visiting a subsequently closed window
        // must not replace its accepted result with a second, unrelated lifecycle outcome.
        let Some(action) = self.action.take() else {
            return;
        };
        let Some(state) = &mut window.state else {
            self.result = UiActionDispatch::Complete(Err(UiAutomationError::WindowClosed));
            return;
        };
        let converted = state
            .window
            .scale_factor()
            .map_err(|error| {
                UiAutomationError::ActionFailed(format!("native scale query failed: {error:#}"))
            })
            .and_then(|scale| action.physical_coordinates(scale));
        let action = match converted {
            Ok(action) => action,
            Err(error) => {
                self.result = UiActionDispatch::Complete(Err(error));
                return;
            }
        };
        let may_change_semantics = action.may_change_semantics();

        let async_executor = state.async_executor.clone();
        self.result = match apply_action(state, action, &async_executor) {
            Ok(ActionResult::Applied(output)) => {
                if may_change_semantics {
                    input_dispatch::request_accessibility_sync(&state.ui, &state.window);
                }
                UiActionDispatch::Complete(Ok(output))
            }
            Ok(ActionResult::ResizePending(wait)) => UiActionDispatch::ResizePending(wait),
            Ok(ActionResult::SemanticSnapshot { output, rendered }) => {
                UiActionDispatch::SemanticSnapshot {
                    result: Ok(output),
                    rendered,
                }
            }
            Ok(ActionResult::Deferred(action)) => UiActionDispatch::Deferred(action),
            Err(error) => UiActionDispatch::Complete(Err(into_automation_error(error))),
        };
    }
}

impl AppVisitor for UiActionVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        window: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(window);
        Ok(())
    }
}

enum ActionResult {
    Applied(UiActionOutput),
    SemanticSnapshot {
        output: UiActionOutput,
        rendered: bool,
    },
    ResizePending(ResizeWait),
    Deferred(UiAction),
}

fn apply_action<W: Widget + WidgetInit + AutomationWidget + 'static>(
    state: &mut crate::window::window::WindowState<W>,
    action: UiAction,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<ActionResult> {
    // Deferrable arms rebuild the action from their owned fields. Keeping retry ownership local
    // avoids cloning text, semantic values, and selectors for ordinary actions that cannot defer.
    match action {
        UiAction::MoveMouse { position } => {
            input_dispatch::pointer_move(&mut state.ui, &state.window, position, async_executor)?;
        }
        UiAction::MouseDown { button } => {
            let position = state.ui.mouse_position();
            input_dispatch::pointer_down(
                &mut state.ui,
                &state.window,
                position,
                button,
                state.modifiers_state,
                PointerDevice::Mouse,
                async_executor,
            )?;
        }
        UiAction::MouseUp { button } => {
            let position = state.ui.mouse_position();
            input_dispatch::pointer_up(
                &mut state.ui,
                &state.window,
                position,
                button,
                state.modifiers_state,
                PointerDevice::Mouse,
                async_executor,
            )?;
        }
        UiAction::MouseDownAt { position, button } => {
            input_dispatch::pointer_down(
                &mut state.ui,
                &state.window,
                position,
                button,
                state.modifiers_state,
                PointerDevice::Mouse,
                async_executor,
            )?;
        }
        UiAction::MouseUpAt { position, button } => {
            input_dispatch::pointer_up(
                &mut state.ui,
                &state.window,
                position,
                button,
                state.modifiers_state,
                PointerDevice::Mouse,
                async_executor,
            )?;
        }
        UiAction::Click { position, button } => {
            click(state, position, button, async_executor)?;
        }
        UiAction::Drag { from, to, steps } => {
            drag(state, from, to, steps, async_executor)?;
        }
        UiAction::Scroll { delta_x, delta_y } => {
            input_dispatch::mouse(
                &mut state.ui,
                &state.window,
                MouseEvent::Wheel {
                    delta_x,
                    delta_y,
                    modifiers: state.modifiers_state,
                },
                state.modifiers_state,
                async_executor,
            )?;
        }
        UiAction::ModifiersChanged(modifiers) => state.modifiers_state = modifiers,
        UiAction::Key(input) => input_dispatch::keyboard(
            &mut state.ui,
            &state.window,
            input,
            state.modifiers_state,
            async_executor,
        )?,
        UiAction::PressKey { logical_key } => {
            press_key(state, KeyInput::pressed(logical_key), async_executor)?;
        }
        UiAction::TypeText { text } => {
            if !text.is_empty() {
                press_key(state, KeyInput::text(text), async_executor)?;
            }
        }
        UiAction::Ime(input) => {
            input_dispatch::ime(&mut state.ui, &state.window, input, async_executor)?
        }
        UiAction::InvokeCommand { id } => {
            if !input_dispatch::command(&mut state.ui, &state.window, &id, async_executor)? {
                return Err(UiAutomationError::CommandUnavailable { id }.into());
            }
        }
        UiAction::ResizeLogical { .. } | UiAction::ScreenshotLogical { .. } => {
            return Err(UiAutomationError::ActionFailed(
                "logical action was not normalized".into(),
            )
            .into());
        }
        UiAction::Resize { width, height } => {
            return Ok(
                match input_dispatch::request_resize(state, (width, height))? {
                    ResizeRequest::Applied((width, height)) => {
                        ActionResult::Applied(UiActionOutput::Resized { width, height })
                    }
                    ResizeRequest::Pending(wait) => ActionResult::ResizePending(wait),
                },
            );
        }
        UiAction::ResizeFromEdge { edge, extent } => {
            return Ok(
                match input_dispatch::request_resize_from_edge(state, edge, extent)? {
                    ResizeRequest::Applied((width, height)) => {
                        ActionResult::Applied(UiActionOutput::Resized { width, height })
                    }
                    ResizeRequest::Pending(wait) => ActionResult::ResizePending(wait),
                },
            );
        }
        UiAction::Screenshot { region } => {
            return capture_screenshot(state, region, UiAction::Screenshot { region });
        }
        UiAction::ScreenshotFull => {
            return Ok(captured_action_result(
                frame_transaction::screenshot_full(state, Instant::now())?,
                UiAction::ScreenshotFull,
            ));
        }
        UiAction::ResetInput => {
            state.modifiers_state = Default::default();
            input_dispatch::cancel_input_transactions(
                &mut state.ui,
                &state.window,
                async_executor,
            )?;
        }
        UiAction::RenderFrame => {
            return Ok(render_action_result(
                frame_transaction::render_frame(state, Instant::now())?,
                UiAction::RenderFrame,
            ));
        }
        UiAction::SnapshotSemantics => {
            let AutomationFrame::Ready((snapshot, rendered)) =
                current_semantics(state, Instant::now())?
            else {
                return Ok(ActionResult::Deferred(UiAction::SnapshotSemantics));
            };
            return Ok(ActionResult::SemanticSnapshot {
                output: UiActionOutput::Semantics(snapshot),
                rendered,
            });
        }
        UiAction::ClickElement { selector } => {
            let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())?
            else {
                return Ok(ActionResult::Deferred(UiAction::ClickElement { selector }));
            };
            let node = resolve_automation_node(&snapshot, &selector).map_err(anyhow::Error::new)?;
            if !node.clickable {
                return Err(anyhow::Error::new(UiAutomationError::ElementNotClickable {
                    selector,
                }));
            }
            let Some(position) = node.bounds.center() else {
                return Err(anyhow::Error::new(UiAutomationError::ElementHasNoBounds {
                    selector,
                }));
            };
            let target = ElementId::new(node.id.as_u64());
            begin_element_pointer_press(state, &selector, target, position, async_executor)?;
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
        }
        UiAction::FocusElement {
            selector,
            focus_visible,
        } => {
            let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())?
            else {
                return Ok(ActionResult::Deferred(UiAction::FocusElement {
                    selector,
                    focus_visible,
                }));
            };
            let node = resolve_automation_node(&snapshot, &selector).map_err(anyhow::Error::new)?;
            if !node.focusable {
                return Err(anyhow::Error::new(UiAutomationError::ElementNotFocusable {
                    selector,
                }));
            }
            if !state.ui.focus_automation_element(
                ElementId::new(node.id.as_u64()),
                focus_visible,
                async_executor,
            )? {
                return Err(anyhow::Error::new(UiAutomationError::ElementDidNotFocus {
                    selector,
                }));
            }
        }
        UiAction::HoverElement { selector } => {
            let AutomationFrame::Ready((snapshot, _)) = current_semantics(state, Instant::now())?
            else {
                return Ok(ActionResult::Deferred(UiAction::HoverElement { selector }));
            };
            let node = resolve_automation_node(&snapshot, &selector).map_err(anyhow::Error::new)?;
            let Some(position) = node.bounds.center() else {
                return Err(anyhow::Error::new(UiAutomationError::ElementHasNoBounds {
                    selector,
                }));
            };
            input_dispatch::move_mouse(&mut state.ui, &state.window, position, async_executor)?;
        }
        UiAction::ScrollElementIntoView { selector } => {
            let frame = scroll_element_into_view(state, &selector, async_executor)?;
            return Ok(element_action_result(
                frame,
                UiAction::ScrollElementIntoView { selector },
            ));
        }
        UiAction::ScrollElementToIndex { selector, index } => {
            let frame = scroll_element_to_index(state, &selector, index, async_executor)?;
            return Ok(element_action_result(
                frame,
                UiAction::ScrollElementToIndex { selector, index },
            ));
        }
        UiAction::DragElement {
            selector,
            to,
            steps,
        } => {
            let frame = drag_element(state, &selector, to, steps, async_executor)?;
            return Ok(element_action_result(
                frame,
                UiAction::DragElement {
                    selector,
                    to,
                    steps,
                },
            ));
        }
        UiAction::TypeTextElement { selector, text } => {
            let frame = type_text_element(state, &selector, &text, async_executor)?;
            return Ok(element_action_result(
                frame,
                UiAction::TypeTextElement { selector, text },
            ));
        }
        UiAction::SetElementValue { selector, value } => {
            let frame = set_element_value(state, &selector, &value, async_executor)?;
            return Ok(element_action_result(
                frame,
                UiAction::SetElementValue { selector, value },
            ));
        }
    }
    Ok(ActionResult::Applied(UiActionOutput::Applied))
}

fn capture_screenshot<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut crate::window::window::WindowState<W>,
    region: crate::rendering::screenshot::ScreenshotRegion,
    retry_action: UiAction,
) -> anyhow::Result<ActionResult> {
    Ok(captured_action_result(
        frame_transaction::screenshot(state, region, Instant::now())?,
        retry_action,
    ))
}

fn into_automation_error(error: anyhow::Error) -> UiAutomationError {
    match error.downcast::<UiAutomationError>() {
        Ok(error) => error,
        Err(error) => UiAutomationError::ActionFailed(error.to_string()),
    }
}

fn element_action_result(frame: AutomationFrame<()>, retry_action: UiAction) -> ActionResult {
    match frame {
        AutomationFrame::Ready(()) => ActionResult::Applied(UiActionOutput::Applied),
        AutomationFrame::Deferred => ActionResult::Deferred(retry_action),
    }
}

fn render_action_result(transaction: FrameTransaction<()>, retry_action: UiAction) -> ActionResult {
    match transaction {
        FrameTransaction::Presented(()) => ActionResult::Applied(UiActionOutput::Applied),
        FrameTransaction::Deferred(_) => ActionResult::Deferred(retry_action),
    }
}

fn captured_action_result(
    transaction: FrameTransaction<crate::rendering::screenshot::Screenshot>,
    retry_action: UiAction,
) -> ActionResult {
    match transaction {
        FrameTransaction::Presented(screenshot) => {
            ActionResult::Applied(UiActionOutput::Screenshot(screenshot))
        }
        FrameTransaction::Deferred(_) => ActionResult::Deferred(retry_action),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::FrameDeferReason;

    #[test]
    fn deferred_render_action_remains_pending_until_a_frame_is_presented() {
        let result = render_action_result(
            FrameTransaction::Deferred(FrameDeferReason::Occluded),
            UiAction::RenderFrame,
        );

        assert!(matches!(
            result,
            ActionResult::Deferred(UiAction::RenderFrame)
        ));
    }

    #[test]
    fn element_action_result_preserves_the_action_only_when_deferred() {
        assert!(matches!(
            element_action_result(AutomationFrame::Ready(()), UiAction::SnapshotSemantics),
            ActionResult::Applied(UiActionOutput::Applied)
        ));
        assert!(matches!(
            element_action_result(AutomationFrame::Deferred, UiAction::SnapshotSemantics),
            ActionResult::Deferred(UiAction::SnapshotSemantics)
        ));
    }
}
