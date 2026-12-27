use crate::{
    command::{Command, CommandId, CommandInvoked, CommandSource, Shortcut},
    ids::ElementId,
    input::{ElementState, KeyCode, KeyInput, ModifiersState, PhysicalKey},
    scene::scene::{cancel_interaction_requests_on_error, drain_interaction_requests},
    utils::async_executor::AsyncExecutor,
};

use super::UI;

impl<W: crate::build::Widget> UI<W> {
    pub(super) fn resolve_shortcut(
        &self,
        input: &KeyInput,
        modifiers: ModifiersState,
        focused: Option<ElementId>,
    ) -> Option<(Command, Shortcut)> {
        let (target, boundary) = self.scene.command_route(&self.tree, focused)?;
        self.command_registry
            .resolve_shortcut(input, modifiers, &self.tree, target, boundary, |owner| {
                self.scene.command_owner_is_available(&self.tree, owner)
            })
            .filter(|(command, _)| {
                command.shortcut_available_for_text_input(
                    self.scene.focus_is_text_input(&self.tree, focused),
                )
            })
    }

    pub(super) fn dispatch_command(
        &mut self,
        command: Command,
        source: CommandSource,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<bool> {
        let event = CommandInvoked {
            id: command.id().clone(),
            source,
        };
        let result = command.dispatch(&mut self.event_context(event, (0.0, 0.0), async_executor));
        cancel_interaction_requests_on_error(&mut self.scene, result).and_then(|invoked| {
            drain_interaction_requests(self, async_executor)?;
            Ok(invoked)
        })
    }

    pub(crate) fn invoke_command(
        &mut self,
        id: &CommandId,
        source: CommandSource,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<bool> {
        let focused = self.raw_input_target(async_executor)?;
        let result = self
            .event_context((), (0.0, 0.0), async_executor)
            .invoke_command_from(id, source, focused);
        cancel_interaction_requests_on_error(&mut self.scene, result).and_then(|invoked| {
            drain_interaction_requests(self, async_executor)?;
            Ok(invoked)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveShortcutAction {
    Consume,
    Finish,
    Restart,
}

/// A routed key-down transaction. Physical identity is retained separately from the configured
/// binding because modifier release can change a later key-up event's logical character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActiveShortcut {
    shortcut: Shortcut,
    physical_key: Option<KeyCode>,
}

impl ActiveShortcut {
    pub(crate) fn new(shortcut: Shortcut, input: &KeyInput) -> Self {
        Self {
            shortcut,
            physical_key: match input.physical_key {
                PhysicalKey::Code(code) => Some(code),
                PhysicalKey::Unidentified(_) => None,
            },
        }
    }

    fn matches_key(&self, input: &KeyInput) -> bool {
        self.physical_key.map_or_else(
            || self.shortcut.matches_key(input),
            |code| input.physical_key == PhysicalKey::Code(code),
        )
    }
}

fn active_shortcut_action(input: &KeyInput) -> ActiveShortcutAction {
    match (input.state, input.repeat) {
        (ElementState::Released, _) => ActiveShortcutAction::Finish,
        (ElementState::Pressed, true) => ActiveShortcutAction::Consume,
        // A fresh press means the release was lost while this window did not own input.
        (ElementState::Pressed, false) => ActiveShortcutAction::Restart,
    }
}

pub(crate) fn consume_active_shortcut(active: &mut Vec<ActiveShortcut>, input: &KeyInput) -> bool {
    if !active.iter().any(|shortcut| shortcut.matches_key(input)) {
        return false;
    }
    match active_shortcut_action(input) {
        ActiveShortcutAction::Consume => true,
        ActiveShortcutAction::Finish => {
            active.retain(|shortcut| !shortcut.matches_key(input));
            true
        }
        ActiveShortcutAction::Restart => {
            // Retire only this stale transaction. Other concurrently held command keys retain
            // ownership of their own repeat/release events.
            active.retain(|shortcut| !shortcut.matches_key(input));
            false
        }
    }
}

pub(super) fn cancel_active_shortcuts(active: &mut Vec<ActiveShortcut>) {
    active.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    fn active(shortcut: Shortcut, input: KeyInput) -> ActiveShortcut {
        ActiveShortcut::new(shortcut, &input)
    }

    #[test]
    fn active_shortcut_owns_repeat_and_release_but_recovers_from_a_lost_release() {
        assert_eq!(
            active_shortcut_action(&KeyInput::pressed(Key::Character("s".into())).repeat(true)),
            ActiveShortcutAction::Consume
        );
        assert_eq!(
            active_shortcut_action(&KeyInput::released(Key::Character("s".into()))),
            ActiveShortcutAction::Finish
        );
        assert_eq!(
            active_shortcut_action(&KeyInput::pressed(Key::Character("s".into()))),
            ActiveShortcutAction::Restart
        );
    }

    #[test]
    fn overlapping_shortcuts_retain_independent_key_transactions() {
        let save = Shortcut::new(Key::Character("s".into())).control();
        let print = Shortcut::new(Key::Character("p".into())).control();
        let mut active = vec![
            active(save, KeyInput::pressed(Key::Character("s".into()))),
            active(print, KeyInput::pressed(Key::Character("p".into()))),
        ];

        assert!(consume_active_shortcut(
            &mut active,
            &KeyInput::released(Key::Character("s".into()))
        ));
        assert_eq!(active.len(), 1);
        assert!(consume_active_shortcut(
            &mut active,
            &KeyInput::pressed(Key::Character("p".into())).repeat(true)
        ));
        assert_eq!(active.len(), 1);
        assert!(consume_active_shortcut(
            &mut active,
            &KeyInput::released(Key::Character("p".into()))
        ));
        assert!(active.is_empty());
    }

    #[test]
    fn cancellation_releases_every_active_shortcut_transaction() {
        let mut active = vec![
            active(
                Shortcut::new(Key::Character("s".into())).control(),
                KeyInput::pressed(Key::Character("s".into())),
            ),
            active(
                Shortcut::new(Key::Character("p".into())).control(),
                KeyInput::pressed(Key::Character("p".into())),
            ),
        ];

        cancel_active_shortcuts(&mut active);

        assert!(active.is_empty());
        assert!(!consume_active_shortcut(
            &mut active,
            &KeyInput::pressed(Key::Character("s".into())).repeat(true)
        ));
    }

    #[test]
    fn physical_press_identity_finishes_a_shifted_logical_shortcut() {
        let press = KeyInput::pressed(Key::Character("!".into()))
            .with_physical_key(PhysicalKey::Code(KeyCode::Digit1));
        let mut active = vec![ActiveShortcut::new(
            Shortcut::new(Key::Character("!".into())).shift(),
            &press,
        )];
        let release = KeyInput::released(Key::Character("1".into()))
            .with_physical_key(PhysicalKey::Code(KeyCode::Digit1));

        assert!(consume_active_shortcut(&mut active, &release));
        assert!(active.is_empty());
    }
}
