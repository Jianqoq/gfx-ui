use super::EventCtx;
use crate::{Command, var::WatchHandle};

/// Owns live label, enabled and checked bindings for a native Help menu.
pub struct NativeMenuBinding {
    _watchers: Vec<WatchHandle>,
}
impl<E> EventCtx<'_, E> {
    /// Publish commands in macOS's system Help menu. Register commands at the containing
    /// application scope first: native activation uses the same focus/modal route as shortcuts.
    /// Keep the returned binding alive. This API is available only on macOS.
    pub fn bind_native_help_menu(
        &self,
        title: &str,
        commands: &[Command],
    ) -> anyhow::Result<NativeMenuBinding> {
        anyhow::ensure!(
            commands.iter().all(|c| !c.id().as_str().contains('\0')),
            "native command ID contains NUL"
        );
        Ok(NativeMenuBinding {
            _watchers: self.window.bind_help_menu(title, commands),
        })
    }
}
