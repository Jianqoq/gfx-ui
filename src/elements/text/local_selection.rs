//! Pointer and command ownership when a read-only Text supplies its own selection.
use super::{BuildContext, Cell, ElementBase, Interaction, Rc, Text, Widget};
use crate::{
    input::{CursorIcon, ElementState, Key, NamedKey},
    interaction::mouse_handler::MouseButton,
};

pub(super) struct Fallback {
    enabled: Rc<Cell<bool>>,
    capabilities: Interaction,
    supplies_cursor: bool,
}

impl Fallback {
    fn activate(&mut self, base: &mut ElementBase) {
        self.enabled.set(true);
        base.add_interaction(self.capabilities);
        self.supplies_cursor = base.get_cursor().is_none();
        if self.supplies_cursor {
            base.set_cursor_icon(CursorIcon::Text);
        }
        base.request_redraw();
    }

    pub(super) fn deactivate(&self, base: &mut ElementBase) {
        if self.enabled.replace(false) {
            base.remove_interaction(self.capabilities);
            if self.supplies_cursor && base.get_cursor() == Some(CursorIcon::Text) {
                base.clear_cursor_icon();
            }
            base.request_redraw();
        }
    }
}

// A normal standalone Text has no switch and takes the original event route directly.
#[derive(Clone)]
struct Active(Option<Rc<Cell<bool>>>);

impl Active {
    fn get(&self) -> bool {
        self.0.as_ref().is_none_or(|enabled| enabled.get())
    }
}

impl Text {
    /// Install independent pointer selection, focus, and Copy/Select All for this Text.
    /// Double press selects a word and triple press selects its logical line.
    /// Repeated calls leave the same handlers installed. Editable controls can use
    /// [`Self::selection_handle`] to route their input into the same selection model.
    pub fn selectable<'a>(
        &'a mut self,
        ctx: &mut BuildContext<'_>,
    ) -> crate::errors::Result<&'a mut Self> {
        self.install_local_selection(ctx, false)?;
        Ok(self)
    }

    /// Use document selection within a live TextSelectionDocument and local selection elsewhere.
    /// Useful for read-only component text that must also work in a window without a document.
    /// This fallback owns the native selection drag and focus capabilities it adds to this Text.
    pub fn selectable_when_standalone<'a>(
        &'a mut self,
        ctx: &mut BuildContext<'_>,
    ) -> crate::errors::Result<&'a mut Self> {
        self.install_local_selection(ctx, true)?;
        Ok(self)
    }

    fn install_local_selection(
        &mut self,
        ctx: &mut BuildContext<'_>,
        fallback: bool,
    ) -> anyhow::Result<()> {
        let selection_state = self.ensure_selection();
        if selection_state.events_installed {
            if !fallback && selection_state.fallback.is_some() {
                self.prepare_local_selection(ctx, true)?;
                self.selection.as_mut().unwrap().fallback = None;
                self.document.isolate();
                self.cursor_icon(CursorIcon::Text);
            }
            return Ok(());
        }
        let selection = selection_state.handle.clone();
        let commands = selection_state.commands.clone();
        let prior = self.get_base().get_interaction().get();
        let active = Active(fallback.then(|| Rc::new(Cell::new(false))));
        if !fallback {
            commands.register(self, ctx)?;
            // Transfer authority only after both authored actions install successfully.
            self.document.isolate();
            self.cursor_icon(CursorIcon::Text);
        }

        let focused_selection = selection.clone();
        let enabled = active.clone();
        self.on_focused(ctx, move |_| {
            if enabled.get() {
                focused_selection.set_visible(true);
            }
            Ok(())
        });
        let blurred_selection = selection.clone();
        let enabled = active.clone();
        self.on_blurred(ctx, move |_| {
            if enabled.get() {
                blurred_selection.set_visible(false);
                blurred_selection.reset_pointer_sequence();
            }
            Ok(())
        });

        let pressed_selection = selection.clone();
        let enabled = active.clone();
        self.on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
            if enabled.get() {
                pressed_selection.pointer_pressed(event_ctx.event.x, event_ctx.event.y)?;
                event_ctx.request_redraw();
            }
            Ok(())
        });

        let started_selection = selection.clone();
        let enabled = active.clone();
        self.on_drag_started(ctx, move |event_ctx| {
            if enabled.get() {
                started_selection.pointer_drag_started(
                    event_ctx.event.start_x,
                    event_ctx.event.start_y,
                    event_ctx.event.x,
                    event_ctx.event.y,
                );
                event_ctx.request_redraw();
            }
            Ok(())
        });
        let drag_selection = selection.clone();
        let enabled = active.clone();
        self.on_drag(ctx, move |event_ctx| {
            if enabled.get() {
                drag_selection.extend_to(event_ctx.event.x, event_ctx.event.y);
                event_ctx.request_redraw();
            }
            Ok(())
        });

        let local = active.clone();
        self.on_keyboard_input(ctx, move |event_ctx, _| {
            if local.get() && event_ctx.event.state == ElementState::Pressed {
                selection.reset_pointer_sequence();
                if !event_ctx.event.repeat
                    && event_ctx.event.logical_key == Key::Named(NamedKey::Copy)
                {
                    selection.copy_to_clipboard()?;
                    event_ctx.request_redraw();
                }
            }
            Ok(())
        });

        let added = Interaction(self.get_base().get_interaction().get().0 & !prior.0);
        let fallback = active.0.map(|enabled| {
            self.get_base_mut().remove_interaction(added);
            Fallback {
                enabled,
                capabilities: added,
                supplies_cursor: false,
            }
        });
        let state = self
            .selection
            .as_mut()
            .expect("selection was initialized before event registration");
        state.events_installed = true;
        state.fallback = fallback;
        Ok(())
    }

    pub(super) fn prepare_local_selection(
        &mut self,
        ctx: &mut BuildContext<'_>,
        enabled: bool,
    ) -> anyhow::Result<()> {
        let Some(state) = self.selection.as_ref() else {
            return Ok(());
        };
        let Some(fallback) = state.fallback.as_ref() else {
            return Ok(());
        };
        if fallback.enabled.get() == enabled {
            return Ok(());
        }
        let id = self.id();
        if enabled {
            state.commands.register(self, ctx)?;
        } else {
            // An inactive authored command could claim the shortcut and hide the document command.
            ctx.command_registry
                .remove_authored_batch(id, &[&state.commands.copy, &state.commands.select_all]);
        }
        let state = self.selection.as_mut().unwrap();
        let fallback = state.fallback.as_mut().unwrap();
        if enabled {
            fallback.activate(&mut self.props.base);
        } else {
            fallback.deactivate(&mut self.props.base);
        }
        state.handle.reset_pointer_sequence();
        state.handle.clear();
        state.handle.set_visible(false);
        Ok(())
    }
}
