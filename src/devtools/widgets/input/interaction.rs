use gfx_ui::{
    build::{BuildContext, Widget},
    input::{ElementState, Ime, Key, NamedKey},
    interaction::keyboard::handler::TextEditCommand,
    interaction::mouse_handler::MouseButton,
};

use super::selection_drag::{extend_selection_drag, start_selection_drag};
use super::{Input, InputEventArgs, InputSubmitHandler, editor::apply_semantic_text_value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NamedEditAction {
    Undo,
    Redo,
    Text(TextEditCommand),
}

fn named_edit_action(key: &Key) -> Option<NamedEditAction> {
    match key {
        Key::Named(NamedKey::Undo) => Some(NamedEditAction::Undo),
        Key::Named(NamedKey::Redo) => Some(NamedEditAction::Redo),
        Key::Named(NamedKey::Cut) => Some(NamedEditAction::Text(TextEditCommand::Cut)),
        Key::Named(NamedKey::Copy) => Some(NamedEditAction::Text(TextEditCommand::Copy)),
        Key::Named(NamedKey::Paste) => Some(NamedEditAction::Text(TextEditCommand::Paste)),
        _ => None,
    }
}

fn submit_text(on_submit: Option<&InputSubmitHandler>, text: &str) -> anyhow::Result<()> {
    if let Some(on_submit) = on_submit {
        on_submit(text).map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

pub(super) fn wire_input_events(
    input: &mut Box<Input>,
    ctx: &mut BuildContext,
    args: InputEventArgs,
) -> gfx_ui::errors::Result<()> {
    input.edit_controller.set_on_change(args.on_change.clone());
    input.commands.register(input.bg.as_mut(), ctx)?;
    input.scroll_v.install_scroll_target(input.bg.as_mut(), ctx);
    input.scroll_h.install_scroll_target(input.bg.as_mut(), ctx);
    let focused = input.focused.clone();
    let selection = input.selection.clone();
    input.bg.on_focused(ctx, move |event_ctx| {
        focused.set(true);
        selection.set_visible(true);
        event_ctx.restart_caret_blink();
        event_ctx.set_ime_allowed(true)?;
        Ok(())
    });

    let focused = input.focused.clone();
    let selection = input.selection.clone();
    let preedit = input.preedit.clone();
    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input.bg.on_blurred(ctx, move |event_ctx| {
        selection_auto_scroll.stop(event_ctx);
        focused.set(false);
        selection.set_visible(false);
        selection.reset_pointer_sequence();
        preedit.set(None);
        event_ctx.set_ime_allowed(false)?;
        event_ctx.request_redraw();
        Ok(())
    });

    let selection = input.selection.clone();
    let value = input.value.clone();
    let preedit = input.preedit.clone();
    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input
        .bg
        .on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
            selection_auto_scroll.stop(event_ctx);
            event_ctx.restart_caret_blink();
            // Clicking replaces an unfinished IME composition; the platform dismisses its UI.
            preedit.set(None);

            if value.get_ref().is_empty() {
                selection.reset_pointer_sequence();
                selection.collapse_to_start();
                event_ctx.request_redraw();
                return Ok(());
            }

            selection.pointer_pressed(event_ctx.event.x, event_ctx.event.y)?;
            event_ctx.request_redraw();
            Ok(())
        });

    let selection = input.selection.clone();
    let value = input.value.clone();
    let preedit = input.preedit.clone();
    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input.bg.on_drag_started(ctx, move |event_ctx| {
        if value.get_ref().is_empty() {
            preedit.set(None);
            selection_auto_scroll.stop(event_ctx);
            selection.collapse_to_start();
            event_ctx.request_redraw();
            return Ok(());
        }

        let position = (event_ctx.event.x, event_ctx.event.y);
        start_selection_drag(
            &selection,
            &preedit,
            (event_ctx.event.start_x, event_ctx.event.start_y),
            position,
            || selection_auto_scroll.update(event_ctx, position),
        )?;
        event_ctx.request_redraw();
        Ok(())
    });

    let selection = input.selection.clone();
    let value = input.value.clone();
    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input.bg.on_drag(ctx, move |event_ctx| {
        if value.get_ref().is_empty() {
            selection_auto_scroll.stop(event_ctx);
            selection.collapse_to_start();
            event_ctx.request_redraw();
            return Ok(());
        }

        let position = (event_ctx.event.x, event_ctx.event.y);
        extend_selection_drag(&selection, position, || {
            selection_auto_scroll.update(event_ctx, position)
        })?;
        event_ctx.request_redraw();
        Ok(())
    });

    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input
        .bg
        .on_mouse_up(ctx, MouseButton::Left, move |event_ctx| {
            selection_auto_scroll.stop(event_ctx);
            Ok(())
        });

    let selection_auto_scroll = input.selection_auto_scroll.clone();
    input.bg.on_drag_ended(ctx, move |event_ctx| {
        selection_auto_scroll.stop(event_ctx);
        Ok(())
    });

    let edit_controller = input.edit_controller.clone();
    let preedit = input.preedit.clone();
    let selection = input.selection.clone();
    let on_submit = args.on_submit.clone();
    input
        .bg
        .on_keyboard_input(ctx, move |event_ctx, modifiers| {
            if event_ctx.event.state != ElementState::Pressed {
                return Ok(());
            }
            if event_ctx.event.logical_key == Key::Named(NamedKey::Tab) {
                // Plain Input never owns focus traversal, and a composite may capture Tab for its
                // own navigation. In neither case may cosmic-text insert indentation into the
                // single-line value before the composite handler runs.
                return Ok(());
            }
            selection.reset_pointer_sequence();
            event_ctx.restart_caret_blink();
            if let Some(action) = named_edit_action(&event_ctx.event.logical_key) {
                if !event_ctx.event.repeat {
                    event_ctx.cancel_ime_composition()?;
                    match action {
                        NamedEditAction::Undo => edit_controller.undo(),
                        NamedEditAction::Redo => edit_controller.redo(),
                        NamedEditAction::Text(command) => {
                            edit_controller.invoke_text_command(event_ctx.font_system, command)?
                        }
                    }
                    event_ctx.request_redraw();
                }
                return Ok(());
            }
            // Raw text remains owned by IME until commit. Native edit keys above and registered
            // Commands use the same controller and explicitly supersede composition.
            if preedit.get_ref().is_some() {
                return Ok(());
            }
            let current_text = edit_controller.keyboard_input(
                event_ctx.font_system,
                &event_ctx.event,
                modifiers,
            )?;

            if event_ctx.event.logical_key == Key::Named(NamedKey::Enter) {
                submit_text(on_submit.as_ref(), &current_text)?;
            }

            event_ctx.request_redraw();
            Ok(())
        });

    let preedit = input.preedit.clone();
    let edit_controller = input.edit_controller.clone();
    let selection = input.selection.clone();
    let caret_pos = input.caret_pos.clone();
    input.bg.on_ime_input(ctx, move |event_ctx| {
        match &event_ctx.event.clone() {
            Ime::Preedit(text, _cursor_range) => {
                selection.reset_pointer_sequence();
                if text.is_empty() {
                    preedit.set(None);
                } else {
                    preedit.set(Some(text.clone()));
                    if let Some(pos) = caret_pos.get_val() {
                        use gfx_ui::platform::{PhysicalPosition, PhysicalSize};
                        event_ctx.set_ime_cursor_area(
                            PhysicalPosition::new((pos.0 + pos.2) as f64, pos.1 as f64),
                            PhysicalSize::new(pos.2.max(1.0) as f64, pos.3.max(1.0) as f64),
                        )?;
                    }
                }
                event_ctx.request_redraw();
            }
            Ime::Commit(text) => {
                selection.reset_pointer_sequence();
                preedit.set(None);
                edit_controller.commit_ime_text(text)?;
                event_ctx.request_redraw();
            }
            Ime::Enabled => {}
            Ime::Disabled => {
                if preedit.get_ref().is_some() {
                    preedit.set(None);
                    event_ctx.request_redraw();
                }
            }
        }
        Ok(())
    });

    let value = input.value.clone();
    let validation_error = input.validation_error.clone();
    let preedit = input.preedit.clone();
    let selection = input.selection.clone();
    let selection_auto_scroll = input.selection_auto_scroll.clone();
    let on_change = args.on_change;
    let editor = input.edit_controller.clone();
    input.bg.on_set_value_requested(ctx, move |event_ctx| {
        if editor.is_password()
            && let gfx_ui::semantics::AutomationValue::Text(text) = &event_ctx.event.value
        {
            anyhow::ensure!(
                super::password::valid_text(text),
                "Password input requires single-line text"
            );
        }
        if apply_semantic_text_value(
            &value,
            &validation_error,
            on_change.as_ref(),
            &event_ctx.event.value,
        )? {
            // Commit before discarding editing state so rejection is transactional and a no-op
            // SetValue does not disturb an in-progress user edit.
            selection_auto_scroll.stop(event_ctx);
            preedit.set(None);
            selection.reset_pointer_sequence();
            selection.clear();
            event_ctx.request_redraw();
        }
        Ok(())
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn submit_forwards_the_current_text_and_propagates_rejection() {
        let submitted = Rc::new(std::cell::RefCell::new(String::new()));
        let captured = submitted.clone();
        let accepting: InputSubmitHandler = Rc::new(move |text| {
            *captured.borrow_mut() = text.to_owned();
            Ok(())
        });
        submit_text(Some(&accepting), "current value").unwrap();
        assert_eq!(&*submitted.borrow(), "current value");

        let rejecting: InputSubmitHandler = Rc::new(|_| Err("submit rejected".to_owned()));
        assert_eq!(
            submit_text(Some(&rejecting), "ignored")
                .unwrap_err()
                .to_string(),
            "submit rejected"
        );
        assert!(submit_text(None, "ignored").is_ok());
    }

    #[test]
    fn native_edit_keys_share_the_explicit_command_path() {
        assert_eq!(
            named_edit_action(&Key::Named(NamedKey::Undo)),
            Some(NamedEditAction::Undo)
        );
        assert_eq!(
            named_edit_action(&Key::Named(NamedKey::Paste)),
            Some(NamedEditAction::Text(TextEditCommand::Paste))
        );
        assert_eq!(named_edit_action(&Key::Named(NamedKey::ArrowLeft)), None);
    }
}
