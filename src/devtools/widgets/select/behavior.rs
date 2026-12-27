use gfx_ui::{
    input::{ElementState, Key, KeyInput, ModifiersState, NamedKey},
    var::StateCell,
};

use crate::devtools::widgets::linear_navigation::{LinearMove, find_linear_target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SelectKeyCommand {
    Move(LinearMove),
    Typeahead(String),
}

pub(super) fn select_key_command(
    input: &KeyInput,
    modifiers: ModifiersState,
) -> Option<SelectKeyCommand> {
    if input.state != ElementState::Pressed
        || modifiers.control_key()
        || modifiers.alt_key()
        || modifiers.super_key()
        || modifiers.alt_graph_key()
    {
        return None;
    }
    match &input.logical_key {
        Key::Named(NamedKey::ArrowDown) if !modifiers.shift_key() => {
            Some(SelectKeyCommand::Move(LinearMove::Next))
        }
        Key::Named(NamedKey::ArrowUp) if !modifiers.shift_key() => {
            Some(SelectKeyCommand::Move(LinearMove::Previous))
        }
        Key::Named(NamedKey::Home) if !modifiers.shift_key() => {
            Some(SelectKeyCommand::Move(LinearMove::First))
        }
        Key::Named(NamedKey::End) if !modifiers.shift_key() => {
            Some(SelectKeyCommand::Move(LinearMove::Last))
        }
        Key::Character(text) if text.chars().any(|character| !character.is_whitespace()) => {
            Some(SelectKeyCommand::Typeahead(text.clone()))
        }
        _ => None,
    }
}

pub(super) fn find_select_target(
    movement: LinearMove,
    current: Option<usize>,
    count: usize,
    is_enabled: impl FnMut(usize) -> bool,
) -> Option<usize> {
    find_linear_target(movement, current, count, is_enabled)
}

pub(super) fn preferred_open_highlight(
    selected: Option<usize>,
    count: usize,
    mut is_enabled: impl FnMut(usize) -> bool,
) -> Option<usize> {
    selected
        .filter(|index| *index < count && is_enabled(*index))
        .or_else(|| find_select_target(LinearMove::First, None, count, is_enabled))
}

pub(super) fn apply_select_selection(
    index: usize,
    values: &[String],
    mut is_enabled: impl FnMut(usize) -> bool,
    highlighted: &StateCell<Option<usize>>,
    selected: &StateCell<Option<usize>>,
) -> Option<String> {
    if index >= values.len() || !is_enabled(index) {
        return None;
    }
    let value = values[index].clone();
    highlighted.set(Some(index));
    selected.set(Some(index));
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_accepts_shifted_text_and_rejects_command_chords_and_releases() {
        assert_eq!(
            select_key_command(
                &KeyInput::pressed(Key::Character("A".into())),
                ModifiersState::SHIFT,
            ),
            Some(SelectKeyCommand::Typeahead("A".into()))
        );
        assert_eq!(
            select_key_command(
                &KeyInput::pressed(Key::Character("a".into())),
                ModifiersState::CONTROL,
            ),
            None
        );
        assert_eq!(
            select_key_command(
                &KeyInput::pressed(Key::Named(NamedKey::Home)),
                ModifiersState::ALT_GRAPH,
            ),
            None
        );
        assert_eq!(
            select_key_command(
                &KeyInput::released(Key::Named(NamedKey::ArrowDown)),
                ModifiersState::empty(),
            ),
            None
        );
        assert_eq!(
            select_key_command(
                &KeyInput::pressed(Key::Named(NamedKey::Home)),
                ModifiersState::empty(),
            ),
            Some(SelectKeyCommand::Move(LinearMove::First))
        );
        assert_eq!(
            select_key_command(
                &KeyInput::pressed(Key::Named(NamedKey::Home)),
                ModifiersState::SHIFT,
            ),
            None
        );
    }

    #[test]
    fn selection_rejects_disabled_and_out_of_bounds_options_without_mutation() {
        let values = vec!["A".to_string(), "B".to_string()];
        let availability = [true, false];
        let highlighted = StateCell::new(Some(0));
        let selected = StateCell::new(Some(0));

        assert_eq!(
            apply_select_selection(
                1,
                &values,
                |index| availability[index],
                &highlighted,
                &selected,
            ),
            None
        );
        assert_eq!(
            apply_select_selection(2, &values, |_| false, &highlighted, &selected,),
            None
        );
        assert_eq!(selected.get_val(), Some(0));
    }

    #[test]
    fn preferred_highlight_skips_an_invalid_or_disabled_selection() {
        let availability = [false, true, true];
        assert_eq!(
            preferred_open_highlight(Some(0), availability.len(), |index| availability[index]),
            Some(1)
        );
        assert_eq!(
            preferred_open_highlight(Some(2), availability.len(), |index| availability[index]),
            Some(2)
        );
        assert_eq!(
            preferred_open_highlight(Some(9), availability.len(), |index| availability[index]),
            Some(1)
        );
        assert_eq!(preferred_open_highlight(None, 0, |_| true), None);
        assert_eq!(preferred_open_highlight(None, 2, |_| false), None);
    }
}
