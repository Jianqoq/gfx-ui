use gfx_ui::{
    Command, Shortcut, input::Key, interaction::keyboard::handler::TextEditCommand,
    scene::event_ctx::EventCtx,
};

use super::edit_controller::EditController;

/// Standard commands owned by one text input.
///
/// They can be shown by a Button or ActionMenu without duplicating editing behavior or
/// availability state. Keyboard routing still reaches them only through this Input's focus scope.
#[derive(Clone)]
pub struct InputCommands {
    pub undo: Command,
    pub redo: Command,
    pub cut: Command,
    pub copy: Command,
    pub paste: Command,
    pub select_all: Command,
}

impl InputCommands {
    pub const UNDO_ID: &'static str = "edit.undo";
    pub const REDO_ID: &'static str = "edit.redo";
    pub const CUT_ID: &'static str = "edit.cut";
    pub const COPY_ID: &'static str = "edit.copy";
    pub const PASTE_ID: &'static str = "edit.paste";
    pub const SELECT_ALL_ID: &'static str = "edit.select_all";

    pub(super) fn new(controller: &EditController) -> Self {
        let availability = &controller.availability;
        Self {
            undo: history_command(
                Self::UNDO_ID,
                "Undo",
                primary_shortcut("z"),
                controller,
                HistoryDirection::Undo,
            )
            .with_enabled_state(&availability.undo),
            redo: history_command(
                Self::REDO_ID,
                "Redo",
                redo_shortcut(),
                controller,
                HistoryDirection::Redo,
            )
            .shortcuts(alternate_redo_shortcuts())
            .with_enabled_state(&availability.redo),
            cut: text_command(
                Self::CUT_ID,
                "Cut",
                primary_shortcut("x"),
                controller,
                TextEditCommand::Cut,
            )
            .with_enabled_state(&availability.cut),
            copy: text_command(
                Self::COPY_ID,
                "Copy",
                primary_shortcut("c"),
                controller,
                TextEditCommand::Copy,
            )
            .with_enabled_state(&availability.copy),
            paste: text_command(
                Self::PASTE_ID,
                "Paste",
                primary_shortcut("v"),
                controller,
                TextEditCommand::Paste,
            )
            .with_enabled_state(&availability.paste),
            select_all: text_command(
                Self::SELECT_ALL_ID,
                "Select all",
                primary_shortcut("a"),
                controller,
                TextEditCommand::SelectAll,
            )
            .with_enabled_state(&availability.select_all),
        }
    }

    pub(super) fn register(
        &self,
        owner: &mut impl gfx_ui::build::Widget,
        ctx: &mut gfx_ui::build::BuildContext,
    ) -> anyhow::Result<()> {
        for command in [
            &self.undo,
            &self.redo,
            &self.cut,
            &self.copy,
            &self.paste,
            &self.select_all,
        ] {
            owner.register_command(ctx, command)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum HistoryDirection {
    Undo,
    Redo,
}

fn history_command(
    id: &'static str,
    label: &'static str,
    shortcut: Shortcut,
    controller: &EditController,
    direction: HistoryDirection,
) -> Command {
    let controller = controller.clone();
    Command::new(id, label, move |ctx| {
        ctx.cancel_ime_composition()?;
        match direction {
            HistoryDirection::Undo => controller.undo(),
            HistoryDirection::Redo => controller.redo(),
        }
        ctx.request_redraw();
        Ok(())
    })
    .shortcut(shortcut)
}

fn text_command(
    id: &'static str,
    label: &'static str,
    shortcut: Shortcut,
    controller: &EditController,
    command: TextEditCommand,
) -> Command {
    let controller = controller.clone();
    Command::new(id, label, move |ctx: &mut EventCtx<_>| {
        ctx.cancel_ime_composition()?;
        controller.invoke_text_command(ctx.font_system, command)?;
        ctx.request_redraw();
        Ok(())
    })
    .shortcut(shortcut)
}

#[cfg(target_os = "macos")]
fn primary_shortcut(key: &str) -> Shortcut {
    Shortcut::new(Key::Character(key.into())).super_key()
}

#[cfg(not(target_os = "macos"))]
fn primary_shortcut(key: &str) -> Shortcut {
    Shortcut::new(Key::Character(key.into())).control()
}

#[cfg(target_os = "macos")]
fn redo_shortcut() -> Shortcut {
    primary_shortcut("z").shift()
}

#[cfg(not(target_os = "macos"))]
fn redo_shortcut() -> Shortcut {
    primary_shortcut("y")
}

#[cfg(target_os = "macos")]
fn alternate_redo_shortcuts() -> [Shortcut; 0] {
    []
}

#[cfg(not(target_os = "macos"))]
fn alternate_redo_shortcuts() -> [Shortcut; 1] {
    [primary_shortcut("z").shift()]
}

#[cfg(test)]
mod tests;
