//! Reusable application commands and keyboard shortcuts.
//!
//! A [`Command`] owns one action and its live presentation state. Controls invoke that same
//! action, while [`BuildContext::register_command`](crate::build::BuildContext::register_command)
//! installs its shortcuts at a layout-tree scope.

use std::{fmt, rc::Rc, sync::Arc};

use rustc_hash::FxHashMap;

use crate::{
    scene::event_ctx::EventCtx,
    var::{State, StateCell},
};

mod keymap;
mod profile;
mod registry;
mod shortcut;
#[cfg(test)]
mod tests;

pub use keymap::Keymap;
pub use profile::{KeymapError, KeymapOverride, KeymapProfile};
pub(crate) use registry::CommandRegistry;
pub use shortcut::{Shortcut, ShortcutKey};

/// Stable application identity for a command.
#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
#[serde(transparent)]
pub struct CommandId(Arc<str>);

impl CommandId {
    pub fn new(id: impl Into<Arc<str>>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn is_valid(&self) -> bool {
        !self.0.trim().is_empty()
    }
}

impl fmt::Display for CommandId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<&str> for CommandId {
    fn from(value: &str) -> Self {
        Self::new(Arc::<str>::from(value))
    }
}

impl From<String> for CommandId {
    fn from(value: String) -> Self {
        Self::new(Arc::<str>::from(value))
    }
}

impl From<&CommandId> for CommandId {
    fn from(value: &CommandId) -> Self {
        value.clone()
    }
}

/// Where a command invocation originated.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandSource {
    Shortcut,
    Control,
    Automation,
    Programmatic,
}

/// Event supplied to a command handler.
#[derive(Clone, Debug)]
pub struct CommandInvoked {
    pub id: CommandId,
    pub source: CommandSource,
}

type CommandHandler = Rc<dyn Fn(&mut EventCtx<CommandInvoked>) -> anyhow::Result<()>>;

/// Cloneable action shared by controls, shortcuts, and automation.
#[derive(Clone)]
pub struct Command {
    id: CommandId,
    label: State<String>,
    enabled: StateCell<bool>,
    checked: Option<StateCell<bool>>,
    shortcuts: Vec<Shortcut>,
    allow_text_input_shortcuts: bool,
    group: Option<Arc<str>>,
    search_keywords: Vec<Arc<str>>,
    pub(crate) handler: CommandHandler,
}

/// One command plus the shortcut bindings effective in the catalog's window.
#[derive(Clone)]
pub struct CommandCatalogEntry {
    command: Command,
    effective_shortcuts: Vec<Shortcut>,
}

impl CommandCatalogEntry {
    pub fn new(command: Command, effective_shortcuts: impl IntoIterator<Item = Shortcut>) -> Self {
        Self {
            command,
            effective_shortcuts: deduplicated_shortcuts(effective_shortcuts),
        }
    }

    pub fn from_command_defaults(command: Command) -> Self {
        let effective_shortcuts = command.shortcut_bindings().to_vec();
        Self {
            command,
            effective_shortcuts,
        }
    }

    pub fn command(&self) -> &Command {
        &self.command
    }

    pub fn primary_shortcut(&self) -> Option<&Shortcut> {
        self.effective_shortcuts.first()
    }

    pub fn shortcut_bindings(&self) -> &[Shortcut] {
        &self.effective_shortcuts
    }
}

/// Snapshot of the commands visible through one focus/modal route.
///
/// The snapshot keeps disabled commands discoverable while resolving duplicate IDs exactly as
/// invocation does within a priority layer: the nearest enabled definition wins, falling back to
/// the nearest disabled definition when no enabled definition exists. Window-provided default
/// actions enter the catalog only for IDs with no authored definition on the active route.
#[derive(Clone, Default)]
pub struct CommandCatalog {
    entries: Vec<CommandCatalogEntry>,
}

impl CommandCatalog {
    /// Build a unique-ID snapshot from highest to lowest precedence.
    ///
    /// The first occurrence fixes presentation order. A later enabled entry replaces an earlier
    /// disabled entry for that ID without moving its position.
    pub fn from_entries(entries: impl IntoIterator<Item = CommandCatalogEntry>) -> Self {
        let mut normalized = Vec::<CommandCatalogEntry>::new();
        let mut indices = FxHashMap::<CommandId, usize>::default();
        for entry in entries {
            match indices.get(entry.command().id()).copied() {
                None => {
                    indices.insert(entry.command().id().clone(), normalized.len());
                    normalized.push(entry);
                }
                Some(index)
                    if !normalized[index].command().is_enabled()
                        && entry.command().is_enabled() =>
                {
                    normalized[index] = entry;
                }
                Some(_) => {}
            }
        }
        Self {
            entries: normalized,
        }
    }

    /// Build a precedence-ordered catalog using each Command's application-default shortcuts.
    pub fn from_commands(commands: impl IntoIterator<Item = Command>) -> Self {
        Self::from_entries(
            commands
                .into_iter()
                .map(CommandCatalogEntry::from_command_defaults),
        )
    }

    pub fn entries(&self) -> &[CommandCatalogEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn into_entries(self) -> Vec<CommandCatalogEntry> {
        self.entries
    }
}

impl Command {
    pub fn new(
        id: impl Into<CommandId>,
        label: impl Into<String>,
        handler: impl Fn(&mut EventCtx<CommandInvoked>) -> anyhow::Result<()> + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: State::new(label.into()),
            enabled: StateCell::new(true),
            checked: None,
            shortcuts: Vec::new(),
            allow_text_input_shortcuts: true,
            group: None,
            search_keywords: Vec::new(),
            handler: Rc::new(handler),
        }
    }

    /// Add terms used by command discovery surfaces in addition to the label and stable ID.
    pub fn keywords<T, I>(mut self, keywords: I) -> Self
    where
        T: AsRef<str>,
        I: IntoIterator<Item = T>,
    {
        for keyword in keywords {
            let keyword = keyword.as_ref().trim();
            if !keyword.is_empty()
                && !self
                    .search_keywords
                    .iter()
                    .any(|existing| existing.as_ref() == keyword)
            {
                self.search_keywords.push(Arc::from(keyword));
            }
        }
        self
    }

    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        if !self.shortcuts.contains(&shortcut) {
            self.shortcuts.push(shortcut);
        }
        self
    }

    /// Keep a page shortcut from intercepting keys while a text field or editable combo box owns focus.
    /// Explicit control, automation and programmatic invocation are unaffected.
    pub fn allow_shortcuts_in_text_inputs(mut self, allow: bool) -> Self {
        self.allow_text_input_shortcuts = allow;
        self
    }

    pub(crate) fn shortcut_available_for_text_input(&self, editing: bool) -> bool {
        self.allow_text_input_shortcuts || !editing
    }

    /// Place this command in a named discovery group such as `File`, `Edit`, or `View`.
    pub fn group(mut self, group: impl AsRef<str>) -> Self {
        let group = group.as_ref().trim();
        self.group = (!group.is_empty()).then(|| Arc::from(group));
        self
    }

    /// Add multiple equivalent keyboard gestures in presentation order.
    ///
    /// The first gesture is the primary shortcut shown by controls such as an ActionMenu row.
    pub fn shortcuts(mut self, shortcuts: impl IntoIterator<Item = Shortcut>) -> Self {
        self.shortcuts.extend(shortcuts);
        self.shortcuts = deduplicated_shortcuts(std::mem::take(&mut self.shortcuts));
        self
    }

    /// Use an application-owned reactive presentation label.
    pub fn with_label_state(mut self, label: &State<String>) -> Self {
        self.label = label.clone();
        self
    }

    /// Use an application-owned reactive availability state.
    pub fn with_enabled_state(mut self, enabled: &StateCell<bool>) -> Self {
        self.enabled = enabled.clone();
        self
    }

    pub fn checkable(mut self, checked: bool) -> Self {
        self.checked = Some(StateCell::new(checked));
        self
    }

    /// Use an application-owned reactive checked state.
    pub fn with_checked_state(mut self, checked: &StateCell<bool>) -> Self {
        self.checked = Some(checked.clone());
        self
    }

    pub fn id(&self) -> &CommandId {
        &self.id
    }

    pub fn label(&self) -> &State<String> {
        &self.label
    }

    pub fn set_label(&self, label: impl Into<String>) {
        self.label.set_if_changed(label.into());
    }

    pub fn enabled(&self) -> &StateCell<bool> {
        &self.enabled
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.get_val()
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.set_if_changed(enabled);
    }

    pub fn checked(&self) -> Option<&StateCell<bool>> {
        self.checked.as_ref()
    }

    pub fn set_checked(&self, checked: bool) -> bool {
        let Some(state) = &self.checked else {
            return false;
        };
        state.set_if_changed(checked);
        true
    }

    /// The shortcut shown by controls that present one gesture.
    pub fn primary_shortcut(&self) -> Option<&Shortcut> {
        self.shortcuts.first()
    }

    /// All keyboard gestures that invoke this command, in presentation order.
    pub fn shortcut_bindings(&self) -> &[Shortcut] {
        &self.shortcuts
    }

    pub fn search_keywords(&self) -> &[Arc<str>] {
        &self.search_keywords
    }

    /// Optional discovery group assigned by [`Self::group`].
    pub fn group_name(&self) -> Option<&str> {
        self.group.as_deref()
    }

    pub(crate) fn shares_definition_with(&self, other: &Self) -> bool {
        self.id == other.id
            && self.shortcuts == other.shortcuts
            && self.allow_text_input_shortcuts == other.allow_text_input_shortcuts
            && self.group == other.group
            && self.search_keywords == other.search_keywords
            && Rc::ptr_eq(&self.handler, &other.handler)
            && Rc::ptr_eq(&self.label.get(), &other.label.get())
            && Rc::ptr_eq(&self.enabled.get(), &other.enabled.get())
            && match (&self.checked, &other.checked) {
                (Some(left), Some(right)) => Rc::ptr_eq(&left.get(), &right.get()),
                (None, None) => true,
                _ => false,
            }
    }

    /// Invoke through the same handler used by shortcut and automation routing.
    pub fn invoke<Event>(
        &self,
        ctx: &mut EventCtx<Event>,
        source: CommandSource,
    ) -> anyhow::Result<bool> {
        self.run_invocation(|| {
            let mut command_ctx = ctx.reborrow(CommandInvoked {
                id: self.id.clone(),
                source,
            });
            (self.handler)(&mut command_ctx)
        })
    }

    pub(crate) fn dispatch(&self, ctx: &mut EventCtx<CommandInvoked>) -> anyhow::Result<bool> {
        self.run_invocation(|| (self.handler)(ctx))
    }

    fn run_invocation(&self, invoke: impl FnOnce() -> anyhow::Result<()>) -> anyhow::Result<bool> {
        if !self.is_enabled() {
            return Ok(false);
        }
        let previous_checked = self.checked.as_ref().map(StateCell::get_val);
        if let (Some(checked), Some(previous)) = (&self.checked, previous_checked) {
            checked.set(!previous);
        }
        if let Err(error) = invoke() {
            // Checked state is part of the command transaction. A failed action must not leave
            // controls presenting a state that the application did not successfully apply.
            if let (Some(checked), Some(previous)) = (&self.checked, previous_checked) {
                checked.set(previous);
            }
            return Err(error);
        }
        Ok(true)
    }
}

fn deduplicated_shortcuts(shortcuts: impl IntoIterator<Item = Shortcut>) -> Vec<Shortcut> {
    let mut normalized = Vec::new();
    for shortcut in shortcuts.into_iter().map(Shortcut::normalized) {
        if !normalized.contains(&shortcut) {
            normalized.push(shortcut);
        }
    }
    normalized
}
