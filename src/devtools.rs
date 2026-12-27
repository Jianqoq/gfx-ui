//! Runtime UI inspection support.
//!
//! The runner owns the session only while Devtools is open. The renderer supplies the
//! detached UI; this module exposes inspection values and application-controlled lifecycle.

mod enum_schema;
mod host;
mod layout_overrides;
mod layout_schema;
mod layout_snapshot;
mod model;
mod primitive_schema;
mod session;
mod style_traversal;
mod target;
mod tree;
mod widgets;

pub use enum_schema::{
    DEVTOOLS_LAYOUT_ENUM_PROPERTIES, DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT,
    DevtoolsLayoutEnumProperty,
};
pub(crate) use host::DevtoolsHost;
pub use host::{DevtoolsWindow, DevtoolsWindowRegistration};
pub use layout_schema::{
    DEVTOOLS_LAYOUT_EDITOR_PROPERTIES, DEVTOOLS_LAYOUT_PROPERTY_COUNT, DevtoolsLayoutProperty,
    DevtoolsLayoutUnit, DevtoolsLayoutValue,
};
pub use layout_snapshot::{DevtoolsComputedStyle, DevtoolsLayoutReading};
pub use model::{
    DevtoolsElementKey, DevtoolsOverrideError, DevtoolsSelection, DevtoolsSource, DevtoolsTraceKey,
};
pub use primitive_schema::{
    DEVTOOLS_STYLE_PROPERTIES, DEVTOOLS_STYLE_PROPERTY_COUNT, DevtoolsStyleProperty,
    DevtoolsStyleSnapshot,
};
pub use session::DevtoolsSession;
pub use style_traversal::DevtoolsStyleTraversal;
pub(crate) use target::DevtoolsTargetState;
pub use tree::{DevtoolsTreeElement, DevtoolsTreeSnapshot};

use crate::{
    build::{Widget, WidgetTraceCollect},
    window::multi_window::AppVisitor,
};

/// Application-controlled lifecycle request for the built-in Devtools window.
///
/// Send this value through the normal [`MessageSender`](crate::message::MessageSender) from the
/// menu item, button, command palette, or shortcut chosen by the application. `gfx_ui` does not
/// reserve a global shortcut for Devtools.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DevtoolsCommand {
    Open,
    Close,
    Toggle,
}

/// Attaches the active runner-owned session to every application window.
pub(crate) struct AttachDevtoolsVisitor {
    session: DevtoolsSession,
}

impl AttachDevtoolsVisitor {
    pub(crate) fn new(session: DevtoolsSession) -> Self {
        Self { session }
    }
}

impl AppVisitor for AttachDevtoolsVisitor {
    fn visit<W: Widget + crate::elements::build::WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut crate::window::window::Window<W>,
    ) -> crate::errors::Result<()> {
        slot.attach_devtools(self.session.clone());
        Ok(())
    }
}

/// Restores authored state and removes the dormant Devtools target from every application window.
#[derive(Default)]
pub(crate) struct DetachDevtoolsVisitor {
    errors: crate::errors::TeardownErrors,
}

impl DetachDevtoolsVisitor {
    pub(crate) fn finish(self) -> crate::errors::Result<()> {
        self.errors.finish()
    }
}

impl AppVisitor for DetachDevtoolsVisitor {
    fn visit<W: Widget + crate::elements::build::WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut crate::window::window::Window<W>,
    ) -> crate::errors::Result<()> {
        self.errors.record(slot.detach_devtools());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
