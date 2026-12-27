//! Buffer-sharing edit operations for independent native input surfaces.
use super::{Text, TextContentAuthority, TextSelection, TextSelectionHandle, buffer_text};
use crate::{
    build::Widget,
    utils::flags::{common::CommonFlag, flag::Flag},
};
use cosmic_text::{
    Action, Attrs, AttrsOwned, Buffer, Cursor, Edit, Editor, FontSystem, Motion, Selection, Shaping,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Shared access to the owning Text's buffer, layout invalidation and selection.
///
/// This is an editing primitive, not an input widget: callers own validation, input routing,
/// clipboard policy, history and IME transactions. No second buffer or editor is retained.
#[derive(Clone)]
pub struct TextEditHandle {
    buffer: Rc<RefCell<Buffer>>,
    authority: Rc<Cell<TextContentAuthority>>,
    dirty: Rc<Cell<Flag>>,
    common_dirty: Rc<Cell<CommonFlag>>,
    redraw: Rc<Cell<bool>>,
    selection: TextSelectionHandle,
    preferred_x: Rc<Cell<Option<i32>>>,
    last_selection: Rc<Cell<TextSelection>>,
}
fn clamped(buffer: &Buffer, cursor: Option<Cursor>) -> Cursor {
    let mut cursor = cursor.unwrap_or_default();
    cursor.line = cursor.line.min(buffer.lines.len().saturating_sub(1));
    let Some(line) = buffer.lines.get(cursor.line) else {
        return Cursor::default();
    };
    cursor.index = cursor.index.min(line.text().len());
    while !line.text().is_char_boundary(cursor.index) {
        cursor.index -= 1;
    }
    cursor
}
impl TextEditHandle {
    pub(super) fn new(text: &Text, selection: TextSelectionHandle) -> Self {
        Self {
            buffer: text.buffer.clone(),
            authority: text.content_authority.clone(),
            dirty: text.get_base().get_dirty(),
            common_dirty: text.get_base().get_common_dirty(),
            redraw: text.get_base().get_redraw_signal(),
            last_selection: Rc::new(Cell::new(selection.get())),
            selection,
            preferred_x: Rc::default(),
        }
    }
    /// Exact current contents, including empty lines and their original line endings.
    pub fn text(&self) -> String {
        buffer_text(&self.buffer.borrow())
    }
    /// Prepared default line-box height from the same buffer as editing and caret geometry.
    /// Individual shaped lines retain their own metrics. This read does not resolve fonts,
    /// reshape content or allocate; before preparation it reports the buffer's initial metrics.
    pub fn line_height(&self) -> f32 {
        self.buffer.borrow().metrics().line_height
    }
    /// The same selection model painted and hit-tested by the Text element.
    pub fn selection(&self) -> TextSelectionHandle {
        self.selection.clone()
    }
    /// Replace application-owned content without losing paragraph metrics or allocating a buffer.
    /// An identical replacement is a no-op and retains its selection.
    pub fn replace(&self, value: &str) -> bool {
        let mut buffer = self.buffer.borrow_mut();
        let mut remaining = value;
        let equal = buffer.lines.iter().all(|line| {
            if let Some(next) = remaining
                .strip_prefix(line.text())
                .and_then(|v| v.strip_prefix(line.ending().as_str()))
            {
                remaining = next;
                true
            } else {
                false
            }
        }) && remaining.is_empty();
        if equal {
            return false;
        }
        let attrs = AttrsOwned::new(
            &buffer
                .lines
                .first()
                .map(|line| line.attrs_list().defaults())
                .unwrap_or_else(Attrs::new),
        );
        let align = buffer.lines.first().and_then(|line| line.align());
        buffer.set_text(value, &attrs.as_attrs(), Shaping::Advanced, align);
        drop(buffer);
        self.mark_content_changed();
        self.selection.clear();
        self.preferred_x.set(None);
        self.last_selection.set(self.selection.get());
        true
    }
    /// Insert at the caret, replacing its current selection. Returns whether content changed.
    pub fn insert(&self, value: &str) -> bool {
        self.edit(|editor| editor.insert_string(value, None))
    }
    /// Apply Cosmic Text's Unicode editing action. Motion moves the active endpoint and collapses
    /// selection; use move_cursor for Shift-style extension. No edit clones the buffer.
    pub fn action(&self, font_system: &mut FontSystem, action: Action) -> bool {
        if let Action::Motion(motion) = action {
            self.move_cursor(font_system, motion, false);
            return false;
        }
        self.edit(|editor| editor.action(font_system, action))
    }
    /// Move using the shaped buffer's visual and bidirectional layout. Vertical moves retain their
    /// preferred x position until another edit or an external selection change resets it.
    pub fn move_cursor(&self, font_system: &mut FontSystem, motion: Motion, extend: bool) {
        let selection = self.selection.get();
        if selection != self.last_selection.get() {
            self.preferred_x.set(None);
        }
        let mut buffer = self.buffer.borrow_mut();
        let active = clamped(&buffer, selection.active().or(selection.anchor()));
        let anchor = clamped(&buffer, selection.anchor().or(Some(active)));
        let Some((cursor, preferred_x)) =
            buffer.cursor_motion(font_system, active, self.preferred_x.get(), motion)
        else {
            return;
        };
        drop(buffer);
        let next = if extend {
            TextSelection::new(Some(anchor), Some(cursor))
        } else {
            TextSelection::collapsed(cursor)
        };
        self.preferred_x.set(preferred_x);
        self.selection.set(next);
        self.last_selection.set(next);
    }
    fn edit(&self, operation: impl FnOnce(&mut Editor<'_>)) -> bool {
        let mut buffer = self.buffer.borrow_mut();
        let selection = self.selection.get();
        let active = clamped(&buffer, selection.active().or(selection.anchor()));
        let anchor = clamped(&buffer, selection.anchor().or(Some(active)));
        let mut editor = Editor::new(&mut *buffer);
        editor.set_cursor(active);
        editor.set_selection(if anchor == active {
            Selection::None
        } else {
            Selection::Normal(anchor)
        });
        editor.start_change();
        operation(&mut editor);
        let changed = editor
            .finish_change()
            .is_some_and(|change| !change.items.is_empty());
        let cursor = editor.cursor();
        let next = match editor.selection() {
            Selection::Normal(anchor) => TextSelection::new(Some(anchor), Some(cursor)),
            _ => editor
                .selection_bounds()
                .map_or(TextSelection::collapsed(cursor), |(start, end)| {
                    TextSelection::new(Some(start), Some(end))
                }),
        };
        drop(editor);
        drop(buffer);
        if changed {
            self.mark_content_changed();
        } else {
            self.dirty.set(self.dirty.get() | Text::PAINT_DIRTY);
            self.redraw.set(true);
        }
        self.selection.reset_pointer_sequence();
        self.selection.set(next);
        self.last_selection.set(next);
        self.preferred_x.set(None);
        changed
    }
    fn mark_content_changed(&self) {
        let mut dirty = self.dirty.get();
        dirty.remove(Text::CONTENT_DIRTY);
        dirty.add(Text::BUFFER_EDITED | Text::PAINT_DIRTY);
        self.dirty.set(dirty);
        self.common_dirty
            .set(self.common_dirty.get() | CommonFlag::LAYOUT_DIRTY);
        self.authority.set(TextContentAuthority::Buffer);
        self.redraw.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Widget, testing::with_build_context, var::State};
    #[test]
    fn edit_handles_materialize_initial_properties_and_share_the_original_buffer() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("Initial".to_owned());
            let handle = text.editing_handle();
            let clone = handle.clone();
            assert!(Rc::ptr_eq(&text.buffer, &handle.buffer));
            handle.move_cursor(ctx.font_system, Motion::BufferEnd, false);
            assert!(clone.insert(" value"));
            text.before_compute_layout(ctx, true).unwrap();
            assert_eq!(handle.text(), "Initial value");
            assert_eq!(buffer_text(&text.buffer.borrow()), "Initial value");
            assert_eq!(text.content_authority.get(), TextContentAuthority::Buffer);
            text.font_size(18.0);
            text.before_compute_layout(ctx, true).unwrap();
            assert_eq!(handle.text(), "Initial value");
        });
    }
    #[test]
    fn materializing_a_later_property_keeps_measurement_and_paint_invalidation() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.before_compute_layout(ctx, true).unwrap();
            text.props.base.remove_dirty(Text::PAINT_DIRTY);
            text.text("New property".to_owned());
            let handle = text.editing_handle();
            assert_eq!(handle.text(), "New property");
            assert!(text.props.base.is_dirty(Text::BUFFER_EDITED));
            assert!(text.props.base.is_dirty(Text::PAINT_DIRTY));
            assert_eq!(text.content_authority.get(), TextContentAuthority::Property);
        });
    }

    #[test]
    fn editing_preserves_utf8_codepoints_and_original_line_endings() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            let handle = text.editing_handle();
            assert!(handle.insert("e\u{301}😀"));
            assert!(handle.action(ctx.font_system, Action::Backspace));
            assert_eq!(handle.text(), "e\u{301}");
            assert!(handle.action(ctx.font_system, Action::Backspace));
            assert_eq!(handle.text(), "e");
            assert!(handle.action(ctx.font_system, Action::Backspace));
            assert_eq!(handle.text(), "");
            assert!(!handle.action(ctx.font_system, Action::Backspace));
            assert!(handle.replace("\r\n\n"));
            assert_eq!(handle.text(), "\r\n\n");
            handle.move_cursor(ctx.font_system, Motion::BufferEnd, false);
            handle.action(ctx.font_system, Action::Enter);
            text.font_size(22.0);
            text.before_compute_layout(ctx, true).unwrap();
            assert!(handle.text().starts_with("\r\n\n"));
        });
    }
    #[test]
    fn moving_and_extending_selection_do_not_invalidate_layout() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text("hello".to_owned());
            let handle = text.editing_handle();
            text.before_compute_layout(ctx, true).unwrap();
            text.props.base.remove_common_dirty(Text::LAYOUT_DIRTY);
            text.props.base.remove_dirty(Text::BUFFER_EDITED);
            handle.move_cursor(ctx.font_system, Motion::BufferEnd, true);
            assert_eq!(handle.selection.selected_text().as_deref(), Some("hello"));
            assert!(!text.props.base.is_common_dirty(Text::LAYOUT_DIRTY));
            assert!(!text.props.base.is_dirty(Text::BUFFER_EDITED));
            assert!(handle.insert("new"));
            assert_eq!(handle.text(), "new");
            assert!(text.props.base.is_common_dirty(Text::LAYOUT_DIRTY));
        });
    }
    #[test]
    fn identical_replacement_retains_selection_and_later_properties_take_authority() {
        with_build_context(|ctx| {
            let source = State::new("first".to_owned());
            let mut text = Text::build(ctx).unwrap();
            text.text(&source);
            let handle = text.editing_handle();
            handle.move_cursor(ctx.font_system, Motion::BufferEnd, false);
            let selected = handle.selection.get();
            assert!(!handle.replace("first"));
            assert_eq!(handle.selection.get(), selected);
            handle.insert(" edit");
            source.set("external".to_owned());
            text.before_compute_layout(ctx, true).unwrap();
            assert_eq!(handle.text(), "external");
            assert_eq!(text.content_authority.get(), TextContentAuthority::Property);
        });
    }
    #[test]
    fn stale_or_nonboundary_cursors_are_clamped_before_editing() {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            let handle = text.editing_handle();
            handle.replace("é");
            handle
                .selection
                .set(TextSelection::collapsed(Cursor::new(0, 1)));
            assert!(handle.insert("A"));
            assert_eq!(handle.text(), "Aé");
            handle.selection.set(TextSelection::collapsed(Cursor::new(
                usize::MAX,
                usize::MAX,
            )));
            assert!(handle.insert("Z"));
            assert_eq!(handle.text(), "AéZ");
        });
    }
}
