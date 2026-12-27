//! Password projection keeps raw text out of retained shaping and semantic buffers.
use gfx_ui::{
    elements::TextSelection,
    lib::cosmic_text::Cursor,
    var::{Derived, State, StateCell},
};

pub(super) fn derive_value(value: &State<String>, password: &StateCell<bool>) -> Derived<String> {
    let projected = Derived::new(String::new());
    projected.bind_state(value, {
        let password = password.clone();
        move |value| {
            if password.get_val() {
                mask(value)
            } else {
                value.clone()
            }
        }
    });
    projected.bind_cell(password, {
        let value = value.clone();
        move |password| {
            if password {
                mask(&value.get_ref())
            } else {
                value.get_ref().clone()
            }
        }
    });
    projected
}

fn mask(value: &str) -> String {
    "•".repeat(value.chars().count())
}

fn map_selection(
    selection: TextSelection,
    map: impl Fn(Cursor) -> anyhow::Result<Cursor>,
) -> anyhow::Result<TextSelection> {
    Ok(TextSelection::new(
        selection.anchor().map(&map).transpose()?,
        selection.active().map(map).transpose()?,
    ))
}

pub(super) fn to_value_selection(
    value: &str,
    selection: TextSelection,
) -> anyhow::Result<TextSelection> {
    anyhow::ensure!(
        valid_text(value),
        "Password input requires single-line text"
    );
    let characters = value.chars().count();
    map_selection(selection, |cursor| {
        anyhow::ensure!(
            cursor.line == 0
                && cursor.index.is_multiple_of("•".len())
                && cursor.index / "•".len() <= characters,
            "Invalid password display selection"
        );
        let character = cursor.index / "•".len();
        let index = if character == characters {
            value.len()
        } else {
            value
                .char_indices()
                .nth(character)
                .expect("validated character index")
                .0
        };
        Ok(Cursor::new(0, index))
    })
}

pub(super) fn to_display_selection(
    value: &str,
    selection: TextSelection,
) -> anyhow::Result<TextSelection> {
    map_selection(selection, |cursor| {
        anyhow::ensure!(
            cursor.line == 0 && value.is_char_boundary(cursor.index),
            "Invalid password value selection"
        );
        Ok(Cursor::new(
            0,
            value[..cursor.index].chars().count() * "•".len(),
        ))
    })
}

/// Input is single-line; reject line breaks rather than losing raw cursor line identity.
pub(super) fn valid_text(text: &str) -> bool {
    !text.contains(['\n', '\r', '\0'])
}
