use crate::{
    command::CommandId,
    input::{Ime, Key, ModifiersState},
    interaction::{keyboard::input::KeyInput, mouse_handler::MouseButton},
};

use super::{UiAutomation, UiAutomationError};
use crate::window::automation::UiAction;

impl UiAutomation {
    pub async fn replay(
        &self,
        actions: impl IntoIterator<Item = UiAction>,
    ) -> Result<(), UiAutomationError> {
        for action in actions {
            self.perform(action).await?;
        }
        Ok(())
    }

    pub async fn move_mouse(&self, position: (f32, f32)) -> Result<(), UiAutomationError> {
        self.applied(UiAction::MoveMouse { position }).await
    }

    pub async fn mouse_down(&self, button: MouseButton) -> Result<(), UiAutomationError> {
        self.applied(UiAction::MouseDown { button }).await
    }

    pub async fn mouse_up(&self, button: MouseButton) -> Result<(), UiAutomationError> {
        self.applied(UiAction::MouseUp { button }).await
    }

    /// Press at one logical position in a single UI-thread action.
    pub async fn mouse_down_at(
        &self,
        position: (f32, f32),
        button: MouseButton,
    ) -> Result<(), UiAutomationError> {
        self.applied(UiAction::MouseDownAt { position, button })
            .await
    }

    /// Release at one logical position in a single UI-thread action.
    pub async fn mouse_up_at(
        &self,
        position: (f32, f32),
        button: MouseButton,
    ) -> Result<(), UiAutomationError> {
        self.applied(UiAction::MouseUpAt { position, button }).await
    }

    pub async fn click(
        &self,
        position: (f32, f32),
        button: MouseButton,
    ) -> Result<(), UiAutomationError> {
        self.applied(UiAction::Click { position, button }).await
    }

    /// Drag through `steps` evenly spaced move events.
    ///
    /// The complete gesture runs atomically on the UI thread. Failed intermediate moves cancel
    /// the owned press without converting it into a click or activation.
    pub async fn drag(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        steps: usize,
    ) -> Result<(), UiAutomationError> {
        self.applied(UiAction::Drag { from, to, steps }).await
    }

    pub async fn scroll(&self, delta_x: f32, delta_y: f32) -> Result<(), UiAutomationError> {
        self.applied(UiAction::Scroll { delta_x, delta_y }).await
    }

    pub async fn set_modifiers(&self, modifiers: ModifiersState) -> Result<(), UiAutomationError> {
        self.applied(UiAction::ModifiersChanged(modifiers)).await
    }

    pub async fn key(&self, input: KeyInput) -> Result<(), UiAutomationError> {
        self.applied(UiAction::Key(input)).await
    }

    pub async fn ime(&self, input: Ime) -> Result<(), UiAutomationError> {
        self.applied(UiAction::Ime(input)).await
    }

    /// Invoke a registered command through the same scoped route as its keyboard shortcut.
    pub async fn invoke_command(&self, id: impl Into<CommandId>) -> Result<(), UiAutomationError> {
        self.applied(UiAction::InvokeCommand { id: id.into() })
            .await
    }

    pub async fn press_key(&self, logical_key: Key) -> Result<(), UiAutomationError> {
        self.applied(UiAction::PressKey { logical_key }).await
    }

    pub async fn type_text(&self, text: impl Into<String>) -> Result<(), UiAutomationError> {
        let text = text.into();
        if text.is_empty() {
            return Ok(());
        }
        self.applied(UiAction::TypeText { text }).await
    }

    /// Cancel unfinished synthetic presses and modifiers after an aborted scenario step.
    pub async fn reset_input(&self) -> Result<(), UiAutomationError> {
        self.applied(UiAction::ResetInput).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::{ElementState, NamedKey},
        window::{
            app_event::AppEvent,
            automation::{UiActionOutput, UiActionRequestParts},
            platform_event_loop::NativeEventLoop,
            platform_window::PlatformWindowId,
        },
    };

    #[test]
    fn released_key_clears_text_and_state() {
        let pressed = KeyInput::text("x");
        let released = pressed.released_version();
        assert_eq!(released.state, ElementState::Released);
        assert_eq!(released.text, None);
    }

    #[test]
    fn composite_input_has_one_atomic_action_per_public_operation() {
        let actions = [
            UiAction::Click {
                position: (20.0, 30.0),
                button: MouseButton::Left,
            },
            UiAction::Drag {
                from: (0.0, 0.0),
                to: (100.0, 50.0),
                steps: 4,
            },
            UiAction::PressKey {
                logical_key: Key::Named(NamedKey::Space),
            },
            UiAction::TypeText {
                text: String::from("hello"),
            },
        ];

        assert!(actions.iter().all(|action| action.validate().is_ok()));
    }

    #[test]
    fn high_level_click_queues_one_atomic_request() {
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = crate::window::automation::AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let task =
            runtime.spawn(async move { automation.click((12.0, 24.0), MouseButton::Left).await });
        runtime.block_on(tokio::task::yield_now());

        let AppEvent::UiAction(request) = event_loop.try_user_event().unwrap() else {
            panic!("expected one atomic UI action");
        };
        let UiActionRequestParts {
            target: actual_target,
            action,
            completion,
            ..
        } = request.into_parts();
        assert_eq!(actual_target, target);
        assert_eq!(
            action,
            UiAction::Click {
                position: (12.0, 24.0),
                button: MouseButton::Left,
            }
        );
        completion
            .unwrap()
            .send(Ok(UiActionOutput::Applied))
            .unwrap();
        runtime.block_on(task).unwrap().unwrap();
        assert!(event_loop.try_user_event().is_none());
    }
    #[test]
    fn element_focus_queues_the_explicit_affordance_independently_of_programmatic_origin() {
        use crate::window::automation::{AutomationElement, AutomationSelector};
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = crate::window::automation::AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let selector = AutomationSelector::by_id("link");
        for visibility in [None, Some(false), Some(true)] {
            let element = AutomationElement::new(automation.clone(), selector.clone());
            let task = runtime.spawn(async move {
                match visibility {
                    Some(visible) => element.focus_with_visibility(visible).await,
                    None => element.focus().await,
                }
            });
            runtime.block_on(tokio::task::yield_now());
            let AppEvent::UiAction(request) = event_loop.try_user_event().unwrap() else {
                panic!("focus must use the normal atomic action route");
            };
            let UiActionRequestParts {
                target: actual_target,
                action,
                completion,
                ..
            } = request.into_parts();
            assert_eq!(actual_target, target);
            assert_eq!(
                action,
                UiAction::FocusElement {
                    selector: selector.clone(),
                    focus_visible: visibility.unwrap_or(true),
                }
            );
            assert!(action.validate().is_ok());
            completion
                .unwrap()
                .send(Ok(UiActionOutput::Applied))
                .unwrap();
            runtime.block_on(task).unwrap().unwrap();
            assert!(event_loop.try_user_event().is_none());
        }
    }
}
