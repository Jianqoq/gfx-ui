use crate::input::{ElementState, Key, ModifiersState, NamedKey};
use cosmic_text::{Action, Cursor, Edit, Editor, Motion, Selection};

use super::input::KeyInput;

pub trait KeyboardHandler: Clone + Send + Sync + 'static {
    fn on_keyboard_input(
        editor: &mut Editor,
        font_system: &mut cosmic_text::FontSystem,
        start_cursor: Option<Cursor>,
        end_cursor: Cursor,
        key_event: &KeyInput,
        modifiers: ModifiersState,
    ) -> anyhow::Result<(Option<Cursor>, Cursor)>;
}

/// Editing operation shared by native editing keys and focused input commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextEditCommand {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

#[derive(Clone, Copy)]
pub struct DefaultKeyboardHandler;

impl KeyboardHandler for DefaultKeyboardHandler {
    fn on_keyboard_input(
        editor: &mut Editor,
        font_system: &mut cosmic_text::FontSystem,
        start_cursor: Option<Cursor>,
        end_cursor: Cursor,
        key_event: &KeyInput,
        modifiers: ModifiersState,
    ) -> anyhow::Result<(Option<Cursor>, Cursor)> {
        if key_event.state != ElementState::Pressed {
            return Ok((start_cursor, end_cursor));
        }
        if modifiers.alt_graph_key() && key_event.text.is_none() {
            return Ok((start_cursor, end_cursor));
        }
        editor.set_cursor(end_cursor);
        apply_external_selection(editor, start_cursor, end_cursor);

        let modifier_state = modifiers;
        let has_shortcut_modifier = modifier_state.super_key()
            || (modifier_state.control_key() && !modifier_state.alt_key());

        // 快捷键按下时优先走命令分支，避免把字符本身写入文本
        if !has_shortcut_modifier
            && let Some(text) = &key_event.text
            && !text
                .chars()
                .any(|c| c.is_control() && c != '\t' && c != '\n' && c != '\r')
        {
            for c in text.chars() {
                editor.action(font_system, Action::Insert(c));
            }
            return Ok(selection_state(editor));
        }

        match &key_event.logical_key {
            Key::Named(named_key) => match named_key {
                NamedKey::Enter => {
                    editor.action(font_system, Action::Enter);
                    Ok(selection_state(editor))
                }
                NamedKey::Tab => {
                    if modifier_state.shift_key() {
                        editor.action(font_system, Action::Unindent);
                    } else {
                        editor.action(font_system, Action::Indent);
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::Space => {
                    editor.action(font_system, Action::Insert(' '));
                    Ok(selection_state(editor))
                }
                NamedKey::ArrowDown => {
                    move_cursor(
                        editor,
                        font_system,
                        Motion::Down,
                        modifier_state.shift_key(),
                    );
                    Ok(selection_state(editor))
                }
                NamedKey::ArrowLeft => {
                    if modifier_state.control_key() {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::PreviousWord,
                            modifier_state.shift_key(),
                        );
                    } else {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::Left,
                            modifier_state.shift_key(),
                        );
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::ArrowRight => {
                    if modifier_state.control_key() {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::NextWord,
                            modifier_state.shift_key(),
                        );
                    } else {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::Right,
                            modifier_state.shift_key(),
                        );
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::ArrowUp => {
                    move_cursor(editor, font_system, Motion::Up, modifier_state.shift_key());
                    Ok(selection_state(editor))
                }
                NamedKey::End => {
                    if modifier_state.control_key() {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::BufferEnd,
                            modifier_state.shift_key(),
                        );
                    } else {
                        move_cursor(editor, font_system, Motion::End, modifier_state.shift_key());
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::Home => {
                    if modifier_state.control_key() {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::BufferStart,
                            modifier_state.shift_key(),
                        );
                    } else {
                        move_cursor(
                            editor,
                            font_system,
                            Motion::Home,
                            modifier_state.shift_key(),
                        );
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::PageDown => {
                    move_cursor(
                        editor,
                        font_system,
                        Motion::PageDown,
                        modifier_state.shift_key(),
                    );
                    Ok(selection_state(editor))
                }
                NamedKey::PageUp => {
                    move_cursor(
                        editor,
                        font_system,
                        Motion::PageUp,
                        modifier_state.shift_key(),
                    );
                    Ok(selection_state(editor))
                }
                NamedKey::Backspace => {
                    if modifier_state.control_key() {
                        editor.action(font_system, Action::Backspace);
                    } else {
                        if let Some(start_cursor) = start_cursor {
                            if start_cursor > end_cursor {
                                editor.delete_range(end_cursor, start_cursor);
                                return Ok((Some(end_cursor), end_cursor));
                            } else if start_cursor == end_cursor {
                                editor.action(font_system, Action::Backspace);
                            } else {
                                editor.delete_range(start_cursor, end_cursor);
                                return Ok((Some(start_cursor), start_cursor));
                            }
                        } else {
                            editor.action(font_system, Action::Backspace);
                        }
                    }
                    Ok(selection_state(editor))
                }
                NamedKey::Delete => {
                    editor.action(font_system, Action::Delete);
                    Ok(selection_state(editor))
                }
                NamedKey::Copy => {
                    apply_text_edit_command(editor, font_system, TextEditCommand::Copy)
                }
                NamedKey::Cut => apply_text_edit_command(editor, font_system, TextEditCommand::Cut),
                NamedKey::Paste => {
                    apply_text_edit_command(editor, font_system, TextEditCommand::Paste)
                }
                NamedKey::Escape => {
                    editor.action(font_system, Action::Escape);
                    Ok(selection_state(editor))
                }
                _ => Ok(selection_state(editor)),
            },
            Key::Character(value) => {
                if has_shortcut_modifier {
                    return match value.to_lowercase().as_str() {
                        "c" => apply_text_edit_command(editor, font_system, TextEditCommand::Copy),
                        "x" => apply_text_edit_command(editor, font_system, TextEditCommand::Cut),
                        "v" => apply_text_edit_command(editor, font_system, TextEditCommand::Paste),
                        "a" => {
                            apply_text_edit_command(editor, font_system, TextEditCommand::SelectAll)
                        }
                        _ => Ok(selection_state(editor)),
                    };
                }
                // Native key-down identifies the layout-resolved key, while WM_CHAR/IME carries
                // committed text. Inserting a bare Character here would process printable keys
                // twice and bypass composition; callers that want text use KeyInput::text.
                Ok(selection_state(editor))
            }
            Key::Unidentified(_) | Key::Dead(_) => Ok(selection_state(editor)),
        }
    }
}

/// Apply a standard editing operation and return the resulting selection.
///
/// This is the canonical path used by both raw platform editing keys and higher-level commands.
pub fn apply_text_edit_command(
    editor: &mut Editor,
    font_system: &mut cosmic_text::FontSystem,
    command: TextEditCommand,
) -> anyhow::Result<(Option<Cursor>, Cursor)> {
    apply_text_edit_command_with_clipboard(
        editor,
        font_system,
        command,
        crate::clipboard::get_text,
        crate::clipboard::set_text,
    )
}

fn apply_text_edit_command_with_clipboard(
    editor: &mut Editor,
    font_system: &mut cosmic_text::FontSystem,
    command: TextEditCommand,
    read: impl FnOnce() -> anyhow::Result<String>,
    write: impl FnOnce(String) -> anyhow::Result<()>,
) -> anyhow::Result<(Option<Cursor>, Cursor)> {
    match command {
        TextEditCommand::Copy | TextEditCommand::Cut => {
            if let Some(text) = editor.copy_selection() {
                // Clipboard ownership must commit before Cut can destroy the only selected copy.
                write(text)?;
                if command == TextEditCommand::Cut {
                    editor.delete_selection();
                }
            }
        }
        TextEditCommand::Paste => {
            let text = read()?;
            if !text.is_empty() {
                editor.insert_string(&text, None);
            }
        }
        TextEditCommand::SelectAll => {
            editor.action(font_system, Action::Motion(Motion::BufferStart));
            let selection_start = editor.cursor();
            editor.action(font_system, Action::Motion(Motion::BufferEnd));
            editor.set_selection(Selection::Normal(selection_start));
        }
    }
    Ok(selection_state(editor))
}

fn selection_state(editor: &Editor) -> (Option<Cursor>, Cursor) {
    let start = match editor.selection() {
        Selection::Normal(anchor) | Selection::Line(anchor) | Selection::Word(anchor) => {
            Some(anchor)
        }
        Selection::None => None,
    };
    (start, editor.cursor())
}

fn apply_external_selection(editor: &mut Editor, start_cursor: Option<Cursor>, end_cursor: Cursor) {
    if let Some(start) = start_cursor
        && start != end_cursor
    {
        editor.set_selection(Selection::Normal(start));
        return;
    }
    editor.set_selection(Selection::None);
}

fn move_cursor(
    editor: &mut Editor,
    font_system: &mut cosmic_text::FontSystem,
    motion: Motion,
    keep_selection: bool,
) {
    let selection_anchor = if keep_selection {
        match editor.selection() {
            Selection::Normal(anchor) | Selection::Line(anchor) | Selection::Word(anchor) => {
                Some(anchor)
            }
            Selection::None => Some(editor.cursor()),
        }
    } else {
        None
    };

    editor.action(font_system, Action::Motion(motion));
    if let Some(anchor) = selection_anchor {
        editor.set_selection(Selection::Normal(anchor));
    } else {
        editor.set_selection(Selection::None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::{Attrs, Buffer, Metrics, Shaping};

    fn make_editor(text: &str) -> (cosmic_text::FontSystem, Buffer) {
        let mut font_system = cosmic_text::FontSystem::new();
        let mut buffer = Buffer::new(&mut font_system, Metrics::new(16.0, 20.0));
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        (font_system, buffer)
    }

    fn cursor(line: usize, index: usize) -> Cursor {
        Cursor::new(line, index)
    }

    #[test]
    fn test_apply_external_selection_enables_copy_selection() {
        let (_font_system, mut buffer) = make_editor("hello");
        let mut editor = Editor::new(&mut buffer);
        let start = cursor(0, 1);
        let end = cursor(0, 4);
        editor.set_cursor(end);

        apply_external_selection(&mut editor, Some(start), end);

        let copied = editor.copy_selection();
        assert_eq!(copied.as_deref(), Some("ell"));
    }

    #[test]
    fn test_move_cursor_with_shift_extends_selection() {
        let (mut font_system, mut buffer) = make_editor("hello");
        let mut editor = Editor::new(&mut buffer);
        editor.set_cursor(cursor(0, 0));
        editor.set_selection(Selection::None);

        move_cursor(&mut editor, &mut font_system, Motion::Right, true);

        assert_eq!(editor.cursor(), cursor(0, 1));
        let copied = editor.copy_selection();
        assert_eq!(copied.as_deref(), Some("h"));
    }

    #[test]
    fn native_printable_key_and_committed_text_insert_once() {
        let (mut font_system, mut buffer) = make_editor("");
        let mut editor = Editor::new(&mut buffer);
        let key_down = KeyInput::pressed(Key::Character(" ".into()));

        let (start, end) = DefaultKeyboardHandler::on_keyboard_input(
            &mut editor,
            &mut font_system,
            None,
            cursor(0, 0),
            &key_down,
            ModifiersState::empty(),
        )
        .unwrap();
        DefaultKeyboardHandler::on_keyboard_input(
            &mut editor,
            &mut font_system,
            start,
            end,
            &KeyInput::text(" "),
            ModifiersState::empty(),
        )
        .unwrap();

        drop(editor);
        assert_eq!(buffer.lines[0].text(), " ");
    }

    #[test]
    fn alt_graph_identity_is_ignored_before_its_committed_text() {
        let (mut font_system, mut buffer) = make_editor("");
        let mut editor = Editor::new(&mut buffer);
        let (start, end) = DefaultKeyboardHandler::on_keyboard_input(
            &mut editor,
            &mut font_system,
            None,
            cursor(0, 0),
            &KeyInput::pressed(Key::Named(NamedKey::Space)),
            ModifiersState::ALT_GRAPH,
        )
        .unwrap();
        DefaultKeyboardHandler::on_keyboard_input(
            &mut editor,
            &mut font_system,
            start,
            end,
            &KeyInput::text("\u{a0}"),
            ModifiersState::ALT_GRAPH,
        )
        .unwrap();

        drop(editor);
        assert_eq!(buffer.lines[0].text(), "\u{a0}");
    }

    #[test]
    fn layout_resolved_character_drives_control_shortcuts() {
        let (mut font_system, mut buffer) = make_editor("hello");
        let mut editor = Editor::new(&mut buffer);

        DefaultKeyboardHandler::on_keyboard_input(
            &mut editor,
            &mut font_system,
            None,
            cursor(0, 2),
            &KeyInput::pressed(Key::Character("a".into())),
            ModifiersState::CONTROL,
        )
        .unwrap();

        assert_eq!(editor.copy_selection().as_deref(), Some("hello"));
    }

    #[test]
    fn shared_select_all_command_uses_the_complete_buffer() {
        let (mut font_system, mut buffer) = make_editor("hello world");
        let mut editor = Editor::new(&mut buffer);
        editor.set_cursor(cursor(0, 5));

        let (start, end) =
            apply_text_edit_command(&mut editor, &mut font_system, TextEditCommand::SelectAll)
                .unwrap();

        assert_eq!(start, Some(cursor(0, 0)));
        assert_eq!(end, cursor(0, 11));
        assert_eq!(editor.copy_selection().as_deref(), Some("hello world"));
    }

    #[test]
    fn shared_cut_command_deletes_only_the_selection() {
        let (mut font_system, mut buffer) = make_editor("hello");
        let mut editor = Editor::new(&mut buffer);
        editor.set_cursor(cursor(0, 1));
        editor.set_selection(Selection::Normal(cursor(0, 4)));

        // Exercise a backward selection without taking ownership of the desktop clipboard.
        let mut copied = None;
        let (start, end) = apply_text_edit_command_with_clipboard(
            &mut editor,
            &mut font_system,
            TextEditCommand::Cut,
            || panic!("Cut must not read the clipboard"),
            |text| {
                copied = Some(text);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(copied.as_deref(), Some("ell"));

        drop(editor);
        assert_eq!(buffer.lines[0].text(), "ho");
        assert_eq!(start, None);
        assert_eq!(end, cursor(0, 1));
    }
}

#[cfg(test)]
mod clipboard_tests;
