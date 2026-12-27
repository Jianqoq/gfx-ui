use super::*;
use cosmic_text::{Attrs, Buffer, Metrics, Shaping};

fn editor_buffer(text: &str) -> (cosmic_text::FontSystem, Buffer) {
    let mut fonts = cosmic_text::FontSystem::new();
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(16.0, 20.0));
    buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
    (fonts, buffer)
}

#[test]
fn rejected_clipboard_write_preserves_cut_text_and_selection() {
    let (mut fonts, mut buffer) = editor_buffer("hello");
    let mut editor = Editor::new(&mut buffer);
    let end = Cursor::new(0, 4);
    let anchor = Cursor::new(0, 1);
    editor.set_cursor(end);
    editor.set_selection(Selection::Normal(anchor));
    let error = apply_text_edit_command_with_clipboard(
        &mut editor,
        &mut fonts,
        TextEditCommand::Cut,
        || panic!("Cut must not read the clipboard"),
        |text| {
            assert_eq!(text, "ell");
            Err(
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "clipboard denied")
                    .into(),
            )
        },
    )
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(editor.cursor(), end);
    assert_eq!(editor.copy_selection().as_deref(), Some("ell"));
    drop(editor);
    assert_eq!(buffer.lines[0].text(), "hello");
}

#[test]
fn rejected_clipboard_read_does_not_replace_selected_text() {
    let (mut fonts, mut buffer) = editor_buffer("hello");
    let mut editor = Editor::new(&mut buffer);
    editor.set_cursor(Cursor::new(0, 4));
    editor.set_selection(Selection::Normal(Cursor::new(0, 1)));
    assert!(
        apply_text_edit_command_with_clipboard(
            &mut editor,
            &mut fonts,
            TextEditCommand::Paste,
            || anyhow::bail!("clipboard unreadable"),
            |_| panic!("Paste must not write the clipboard")
        )
        .is_err()
    );
    assert_eq!(editor.copy_selection().as_deref(), Some("ell"));
    drop(editor);
    assert_eq!(buffer.lines[0].text(), "hello");
}

#[test]
fn empty_paste_and_cut_without_selection_do_not_modify_content() {
    let (mut fonts, mut buffer) = editor_buffer("hello");
    let mut editor = Editor::new(&mut buffer);
    editor.set_cursor(Cursor::new(0, 2));
    apply_text_edit_command_with_clipboard(
        &mut editor,
        &mut fonts,
        TextEditCommand::Cut,
        || panic!("Cut must not read"),
        |_| panic!("Cut without selection must not write"),
    )
    .unwrap();
    apply_text_edit_command_with_clipboard(
        &mut editor,
        &mut fonts,
        TextEditCommand::Paste,
        || Ok(String::new()),
        |_| panic!("Paste must not write"),
    )
    .unwrap();
    assert_eq!(editor.cursor(), Cursor::new(0, 2));
    drop(editor);
    assert_eq!(buffer.lines[0].text(), "hello");
}

#[test]
fn successful_cut_writes_before_deleting_and_copy_does_not_delete() {
    let (mut fonts, mut buffer) = editor_buffer("hello");
    let mut editor = Editor::new(&mut buffer);
    editor.set_cursor(Cursor::new(0, 4));
    editor.set_selection(Selection::Normal(Cursor::new(0, 1)));
    let (_, end) = apply_text_edit_command_with_clipboard(
        &mut editor,
        &mut fonts,
        TextEditCommand::Copy,
        || panic!("Copy must not read"),
        |text| {
            assert_eq!(text, "ell");
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(end, Cursor::new(0, 4));
    assert_eq!(editor.copy_selection().as_deref(), Some("ell"));
    let (start, end) = apply_text_edit_command_with_clipboard(
        &mut editor,
        &mut fonts,
        TextEditCommand::Cut,
        || panic!("Cut must not read"),
        |text| {
            assert_eq!(text, "ell");
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(start, None);
    assert_eq!(end, Cursor::new(0, 1));
    drop(editor);
    assert_eq!(buffer.lines[0].text(), "ho");
}
