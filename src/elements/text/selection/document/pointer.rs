//! One native observer pair; only an accepted primary selection gesture enables moves.
use super::*;
use crate::{input::MouseButton, interaction::PointerButtonChange};
pub(super) fn install(ctx: &mut BuildContext, core: &Rc<Core>) -> anyhow::Result<()> {
    let last = Rc::new(Cell::new(None::<(ElementId, bool)>));
    let current = last.clone();
    let moving = core.clone();
    let moves = ctx.pointer_observer(core.root, move |pointer| {
        let Some((previous, preserve_click)) = current.get() else {
            return Ok(());
        };
        let Some((member, extent)) = moving.drag_hit(pointer.target, previous, pointer.modifiers)
        else {
            return Ok(());
        };
        if moving.selection.pointer_moved_with_extent(
            member,
            pointer.position.0,
            pointer.position.1,
            extent,
        )? {
            current.set(Some((member, preserve_click)));
            // A native caption can select text and still forward the same completed click.
            if !preserve_click && moving.selection.has_selection() {
                pointer.suppress_primary_click();
            }
        }
        Ok(())
    })?;
    let core = core.clone();
    let buttons = ctx.pointer_button_observer(core.root, move |event| {
        match event.change {
            PointerButtonChange::Pressed {
                button: MouseButton::Left,
                ..
            } => {
                last.set(None);
                moves.set_enabled(false);
                if event.pointer.is_within(core.root)
                    && let Some(id) = event.pointer.target
                    && let Some(hit) =
                        core.press_hit(id, event.pointer.position, event.pointer.modifiers)
                    && core.selection.pointer_pressed_with_extent(
                        hit.member,
                        event.pointer.position.0,
                        event.pointer.position.1,
                        event.pointer.modifiers,
                        hit.extent,
                    )?
                {
                    last.set(Some((hit.member, hit.preserve_click)));
                    moves.set_enabled(true);
                } else {
                    core.selection.pointer_cancelled();
                }
            }
            PointerButtonChange::Released {
                button: MouseButton::Left,
                ..
            } => {
                last.set(None);
                moves.set_enabled(false);
                core.selection.pointer_released_at(event.pointer.position)?;
            }
            PointerButtonChange::Cancelled {
                button: None | Some(MouseButton::Left),
            } => {
                core.selection.pointer_cancelled();
                last.set(None);
                moves.set_enabled(false);
            }
            _ => {}
        }
        Ok(())
    })?;
    buttons.set_enabled(true);
    Ok(())
}
