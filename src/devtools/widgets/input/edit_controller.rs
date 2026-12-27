use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::{
    elements::{TextSelection, TextSelectionHandle},
    input::{KeyInput, ModifiersState},
    interaction::keyboard::handler::{
        DefaultKeyboardHandler, KeyboardHandler, TextEditCommand, apply_text_edit_command,
    },
    lib::cosmic_text::{self, Buffer, Cursor, Edit, Editor, Selection},
    var::{State, StateCell, WatchHandle},
};

use super::{
    InputCandidateFilter, InputChangeHandler,
    editor::{buffer_to_string, set_buffer_text},
    history::{EditHistory, EditSnapshot},
};

#[derive(Clone)]
pub(super) struct EditAvailability {
    pub(super) owner: StateCell<bool>,
    pub(super) undo: StateCell<bool>,
    pub(super) redo: StateCell<bool>,
    pub(super) cut: StateCell<bool>,
    pub(super) copy: StateCell<bool>,
    pub(super) paste: StateCell<bool>,
    pub(super) select_all: StateCell<bool>,
}

impl Default for EditAvailability {
    fn default() -> Self {
        Self {
            owner: StateCell::new(true),
            undo: StateCell::new(false),
            redo: StateCell::new(false),
            cut: StateCell::new(false),
            copy: StateCell::new(false),
            paste: StateCell::new(false),
            select_all: StateCell::new(false),
        }
    }
}

#[derive(Clone)]
pub(super) struct EditController {
    buffer: State<Buffer>,
    buffer_dirty: StateCell<bool>,
    pub(super) value: State<String>,
    pub(super) selection: TextSelectionHandle,
    pub(super) preedit: State<Option<String>>,
    validation_error: State<Option<String>>,
    history: Rc<RefCell<EditHistory>>,
    on_change: Rc<RefCell<Option<InputChangeHandler>>>,
    candidate_filter: Rc<RefCell<Option<InputCandidateFilter>>>,
    pending_internal_value: Rc<RefCell<Option<String>>>,
    availability_epoch: Rc<Cell<u64>>,
    pub(super) availability: EditAvailability,
    password: StateCell<bool>,
}

impl EditController {
    pub(super) fn new(
        buffer: &State<Buffer>,
        buffer_dirty: &StateCell<bool>,
        value: &State<String>,
        selection: &TextSelectionHandle,
        preedit: &State<Option<String>>,
        validation_error: &State<Option<String>>,
    ) -> Self {
        Self {
            buffer: buffer.clone(),
            buffer_dirty: buffer_dirty.clone(),
            value: value.clone(),
            selection: selection.clone(),
            preedit: preedit.clone(),
            validation_error: validation_error.clone(),
            history: Rc::new(RefCell::new(EditHistory::default())),
            on_change: Rc::new(RefCell::new(None)),
            candidate_filter: Rc::new(RefCell::new(None)),
            pending_internal_value: Rc::new(RefCell::new(None)),
            availability_epoch: Rc::new(Cell::new(0)),
            availability: EditAvailability::default(),
            password: StateCell::new(false),
        }
    }

    pub(super) fn bind_password(&mut self, password: &StateCell<bool>) {
        self.password = password.clone();
    }

    #[cfg(test)]
    pub(super) fn set_password(&self, password: bool) {
        self.history.borrow_mut().clear();
        self.password.set_if_changed(password);
        self.selection.clear();
        self.preedit.set_if_changed(None);
        self.refresh_availability();
    }

    fn edit_buffer<T>(
        &self,
        before: &EditSnapshot,
        edit: impl FnOnce(&mut Buffer) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        if self.password.get_val() {
            // Only the local transaction sees raw text; the retained display/shaping buffer
            // always contains masks. Cursor conversion preserves Unicode scalar boundaries.
            let mut buffer = self.buffer.get_ref().clone();
            set_buffer_text(&mut buffer, &before.text);
            let result = edit(&mut buffer)?;
            // The ordinary single-line extractor flattens line endings. Validate the raw
            // password transaction first so a pasted newline cannot silently change a secret.
            anyhow::ensure!(
                buffer.lines.len() <= 1
                    && buffer
                        .lines
                        .iter()
                        .all(|line| super::password::valid_text(line.text())),
                "Password input requires single-line text"
            );
            Ok(result)
        } else {
            self.buffer.try_update(edit)
        }
    }

    fn set_edit_selection(&self, text: &str, selection: TextSelection) -> anyhow::Result<()> {
        self.selection.set(if self.password.get_val() {
            super::password::to_display_selection(text, selection)?
        } else {
            selection
        });
        Ok(())
    }

    pub(super) fn is_password(&self) -> bool {
        self.password.get_val()
    }

    pub(super) fn set_on_change(&self, on_change: Option<InputChangeHandler>) {
        *self.on_change.borrow_mut() = on_change;
    }

    pub(super) fn set_candidate_filter(&self, filter: Option<InputCandidateFilter>) {
        *self.candidate_filter.borrow_mut() = filter;
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.availability.owner.set_if_changed(enabled);
        self.refresh_availability();
    }

    pub(super) fn bind_enabled(&self, enabled: &StateCell<bool>) -> WatchHandle {
        self.set_enabled(enabled.get_val());
        let controller = self.clone();
        enabled.watch(move |enabled| controller.set_enabled(enabled))
    }

    pub(super) fn bindings(&self) -> Vec<WatchHandle> {
        let mut bindings = Vec::with_capacity(2);
        let controller = self.clone();
        bindings.push(
            self.selection
                .watch(move |_| controller.refresh_availability()),
        );
        let controller = self.clone();
        bindings.push(self.value.watch(move || controller.value_changed()));
        self.refresh_availability();
        bindings
    }

    pub(super) fn keyboard_input(
        &self,
        font_system: &mut cosmic_text::FontSystem,
        input: &KeyInput,
        modifiers: ModifiersState,
    ) -> anyhow::Result<String> {
        if self.password.get_val()
            && input.logical_key == gfx_ui::input::Key::Named(gfx_ui::input::NamedKey::Enter)
        {
            return Ok(self.value.get_ref().clone());
        }
        if self.password.get_val()
            && (matches!(
                &input.logical_key,
                gfx_ui::input::Key::Named(
                    gfx_ui::input::NamedKey::Copy | gfx_ui::input::NamedKey::Cut
                )
            ) || (modifiers.control_key() || modifiers.super_key())
                && matches!(&input.logical_key, gfx_ui::input::Key::Character(key) if key.eq_ignore_ascii_case("c") || key.eq_ignore_ascii_case("x")))
        {
            return Ok(self.value.get_ref().clone());
        }
        self.selection.reset_pointer_sequence();
        let before = self.edit_snapshot()?;
        let value_is_empty = before.text.is_empty();
        let (new_start, new_end, text) = self.edit_buffer(&before, |buffer| {
            if value_is_empty {
                set_buffer_text(buffer, "");
            }
            let (end, start) = selection_for_edit(before.selection, value_is_empty);
            let (start, end) = {
                let mut editor = Editor::new(&mut *buffer);
                DefaultKeyboardHandler::on_keyboard_input(
                    &mut editor,
                    font_system,
                    start,
                    end,
                    input,
                    modifiers,
                )?
            };
            Ok::<_, anyhow::Error>((start, end, buffer_to_string(buffer)))
        })?;
        self.finish_edit(before, text, TextSelection::new(new_start, Some(new_end)))
    }

    pub(super) fn commit_ime_text(&self, text: &str) -> anyhow::Result<()> {
        self.selection.reset_pointer_sequence();
        let before = self.edit_snapshot()?;
        let value_is_empty = before.text.is_empty();
        let (current_text, cursor) = self.edit_buffer(&before, |buffer| {
            if value_is_empty {
                set_buffer_text(buffer, "");
            }
            let (end, start) = selection_for_edit(before.selection, value_is_empty);
            let cursor = {
                let mut editor = Editor::new(&mut *buffer);
                editor.set_cursor(end);
                apply_selection(&mut editor, start, end);
                editor.insert_string(text, None);
                editor.cursor()
            };
            Ok::<_, anyhow::Error>((buffer_to_string(buffer), cursor))
        })?;
        self.finish_edit(before, current_text, TextSelection::new(None, Some(cursor)))?;
        Ok(())
    }

    pub(super) fn invoke_text_command(
        &self,
        font_system: &mut cosmic_text::FontSystem,
        command: TextEditCommand,
    ) -> anyhow::Result<()> {
        if self.password.get_val()
            && matches!(command, TextEditCommand::Copy | TextEditCommand::Cut)
        {
            return Ok(());
        }
        self.selection.reset_pointer_sequence();
        // Explicit editing replaces the active IME transaction even when the operation is a
        // no-op (for example Copy without a selection).
        self.preedit.set_if_changed(None);
        let before = self.edit_snapshot()?;
        let value_is_empty = before.text.is_empty();
        let (new_start, new_end, text) = self.edit_buffer(&before, |buffer| {
            if value_is_empty {
                set_buffer_text(buffer, "");
            }
            let (end, start) = selection_for_edit(before.selection, value_is_empty);
            let (start, end) = {
                let mut editor = Editor::new(&mut *buffer);
                editor.set_cursor(end);
                apply_selection(&mut editor, start, end);
                apply_text_edit_command(&mut editor, font_system, command)?
            };
            Ok::<_, anyhow::Error>((start, end, buffer_to_string(buffer)))
        })?;
        self.finish_edit(before, text, TextSelection::new(new_start, Some(new_end)))?;
        Ok(())
    }

    pub(super) fn undo(&self) {
        if self.password.get_val() {
            return;
        }
        self.selection.reset_pointer_sequence();
        self.preedit.set_if_changed(None);
        let current = self.snapshot();
        let snapshot = self.history.borrow_mut().undo(current);
        if let Some(snapshot) = snapshot {
            self.apply_snapshot(snapshot);
        }
        self.refresh_availability();
    }

    pub(super) fn redo(&self) {
        if self.password.get_val() {
            return;
        }
        self.selection.reset_pointer_sequence();
        self.preedit.set_if_changed(None);
        let current = self.snapshot();
        let snapshot = self.history.borrow_mut().redo(current);
        if let Some(snapshot) = snapshot {
            self.apply_snapshot(snapshot);
        }
        self.refresh_availability();
    }

    fn finish_edit(
        &self,
        before: EditSnapshot,
        text: String,
        selection: TextSelection,
    ) -> anyhow::Result<String> {
        self.set_edit_selection(&text, selection)?;
        self.commit_edit(before, text)
    }

    fn commit_edit(&self, before: EditSnapshot, text: String) -> anyhow::Result<String> {
        if text == before.text {
            self.refresh_availability();
            return Ok(text);
        }
        let candidate_filter = self.candidate_filter.borrow().clone();
        if candidate_filter.is_some_and(|filter| !filter(&text)) {
            // A filter rejection is not a validation error or an edit transaction. Restore both
            // the buffer and caret so a skipped character behaves exactly like no input.
            if !self.password.get_val() {
                self.buffer
                    .update(|buffer| set_buffer_text(buffer, &before.text));
                self.buffer_dirty.set(true);
            }
            self.set_edit_selection(&before.text, before.selection)?;
            self.refresh_availability();
            return Ok(before.text);
        }
        if !self.password.get_val() {
            self.history.borrow_mut().record(before);
        }
        self.buffer_dirty.set(true);
        self.commit_value(text.clone());
        self.refresh_availability();
        Ok(text)
    }

    fn apply_snapshot(&self, snapshot: EditSnapshot) {
        self.buffer
            .update(|buffer| set_buffer_text(buffer, &snapshot.text));
        self.buffer_dirty.set(true);
        self.preedit.set_if_changed(None);
        self.selection.set(snapshot.selection);
        // Publish the cursor before the value. If an application watcher normalizes that value,
        // value_changed must be the final owner and clear this now-stale snapshot selection.
        self.commit_value(snapshot.text);
    }

    fn commit_value(&self, text: String) {
        if *self.value.get_ref() == text {
            return;
        }
        *self.pending_internal_value.borrow_mut() = Some(text.clone());
        self.value.set(text.clone());
        self.pending_internal_value.borrow_mut().take();
        let on_change = self.on_change.borrow().clone();
        if let Some(on_change) = on_change {
            self.validation_error.set_if_changed(on_change(&text).err());
        }
    }

    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot::new(self.value.get_ref().clone(), self.selection.get())
    }

    fn edit_snapshot(&self) -> anyhow::Result<EditSnapshot> {
        let mut snapshot = self.snapshot();
        if self.password.get_val() {
            snapshot.selection =
                super::password::to_value_selection(&snapshot.text, snapshot.selection)?;
        }
        Ok(snapshot)
    }

    fn value_changed(&self) {
        self.selection.reset_pointer_sequence();
        let current = self.value.get_ref().clone();
        let internal = self.pending_internal_value.borrow().as_ref() == Some(&current);
        self.pending_internal_value.borrow_mut().take();
        if !internal {
            // An application-owned replacement starts a new edit session. Comparing the requested
            // value also detects a reentrant watcher that normalizes an internal write.
            self.history.borrow_mut().clear();
            self.preedit.set_if_changed(None);
            self.selection.clear();
        }
        self.refresh_availability();
    }

    pub(super) fn refresh_availability(&self) {
        let epoch = self.availability_epoch.get().wrapping_add(1);
        self.availability_epoch.set(epoch);
        let owner_enabled = self.availability.owner.get_val();
        let has_selection = self.selection.has_selection() && !self.password.get_val();
        let (can_undo, can_redo) = {
            let history = self.history.borrow();
            (
                history.can_undo() && !self.password.get_val(),
                history.can_redo() && !self.password.get_val(),
            )
        };
        if !self.set_availability(epoch, &self.availability.undo, owner_enabled && can_undo) {
            return;
        }
        if !self.set_availability(epoch, &self.availability.redo, owner_enabled && can_redo) {
            return;
        }
        if !self.set_availability(
            epoch,
            &self.availability.cut,
            owner_enabled && has_selection,
        ) {
            return;
        }
        if !self.set_availability(
            epoch,
            &self.availability.copy,
            owner_enabled && has_selection,
        ) {
            return;
        }
        if !self.set_availability(epoch, &self.availability.paste, owner_enabled) {
            return;
        }
        self.set_availability(
            epoch,
            &self.availability.select_all,
            owner_enabled && !self.value.get_ref().is_empty(),
        );
    }

    fn set_availability(&self, epoch: u64, state: &StateCell<bool>, value: bool) -> bool {
        state.set_if_changed(value);
        // Public enabled states may invoke another edit synchronously. Once that happens, the
        // nested refresh owns the canonical snapshot and this stale outer pass must stop writing.
        self.availability_epoch.get() == epoch
    }
}

fn selection_for_edit(selection: TextSelection, value_is_empty: bool) -> (Cursor, Option<Cursor>) {
    if value_is_empty {
        return (Cursor::new(0, 0), None);
    }
    (
        selection
            .active()
            .or(selection.anchor())
            .unwrap_or_else(|| Cursor::new(0, 0)),
        selection.anchor(),
    )
}

fn apply_selection(editor: &mut Editor<'_>, start: Option<Cursor>, end: Cursor) {
    if let Some(start) = start
        && start != end
    {
        editor.set_selection(Selection::Normal(start));
    } else {
        editor.set_selection(Selection::None);
    }
}
