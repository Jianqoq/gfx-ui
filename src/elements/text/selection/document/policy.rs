//! Authored native host and fragment policies; ARIA roles do not infer rendering behavior.
use super::super::TextSelectionSeparator;
use super::*;
use crate::input::ModifiersState;

/// An absent declaration inherits. Explicit Text can override an ancestor's None.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUserSelect {
    Text,
    None,
    /// Pointer selection treats the authored subtree as one indivisible range.
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSelectionHost {
    Button,
    Link,
    /// A native caption can keep its click eligible while its text is selected.
    Label,
    /// A separate editing/selection authority, excluded from document ranges.
    Isolate,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextSelectionStyle {
    pub user_select: Option<TextUserSelect>,
    /// Rendered text-fragment boundary; defaults to LF for native blockified text.
    /// Inline continuations use an empty literal; atomic trailing boundaries use AfterText.
    pub separator_before: Option<TextSelectionSeparator>,
}
/// The inherited native input policy, independent of semantic roles and document membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSelectionPolicy {
    selectable: bool,
    explicit_text: bool,
    button: bool,
    link: bool,
    isolated: bool,
}
impl TextSelectionPolicy {
    /// A local text input/selection surface may own focus and hits. Native buttons use passive
    /// text by default; an authored user-select: text declaration explicitly permits that surface.
    /// Link navigation remains independent and adds its Alt rule in permits_pointer.
    pub fn allows_text_surface(self) -> bool {
        self.selectable && !self.isolated && (!self.button || self.explicit_text)
    }
    pub fn permits_pointer(self, modifiers: ModifiersState) -> bool {
        self.allows_text_surface() && (!self.link || modifiers.alt_key())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PointerPolicy {
    interaction: TextSelectionPolicy,
    label: bool,
    pub atomic_owner: Option<ElementId>,
}
impl Default for PointerPolicy {
    fn default() -> Self {
        Self {
            interaction: TextSelectionPolicy {
                selectable: true,
                explicit_text: false,
                button: false,
                link: false,
                isolated: false,
            },
            label: false,
            atomic_owner: None,
        }
    }
}
impl PointerPolicy {
    pub(super) fn include_host(&mut self, host: Option<TextSelectionHost>) {
        match host {
            Some(TextSelectionHost::Button) => self.interaction.button = true,
            Some(TextSelectionHost::Link) => self.interaction.link = true,
            Some(TextSelectionHost::Label) => self.label = true,
            Some(TextSelectionHost::Isolate) => self.interaction.isolated = true,
            None => {}
        }
    }

    pub(super) fn set_user_select(&mut self, declaration: Option<TextUserSelect>) {
        self.interaction.selectable = declaration != Some(TextUserSelect::None);
        self.interaction.explicit_text = matches!(
            declaration,
            Some(TextUserSelect::Text | TextUserSelect::All)
        );
    }

    pub(super) fn participates(self) -> bool {
        self.interaction.selectable && !self.interaction.isolated
    }

    pub(super) fn permits_pointer(self, modifiers: ModifiersState) -> bool {
        self.interaction.permits_pointer(modifiers)
            || (self.participates() && self.atomic_owner.is_some())
    }

    pub(super) fn selection_owner(self, modifiers: ModifiersState) -> Option<ElementId> {
        // Alt inside a link is a native character gesture even under All.
        if !self.participates() || (self.interaction.link && modifiers.alt_key()) {
            return None;
        }
        self.atomic_owner
    }

    pub(super) fn preserves_pointer_click(self) -> bool {
        self.label && !self.interaction.button && !self.interaction.link
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Resolved {
    pub pointer: PointerPolicy,
    pub separator: TextSelectionSeparator,
}
impl Resolved {
    pub fn interaction_policy(&self) -> TextSelectionPolicy {
        self.pointer.interaction
    }

    pub fn permits_pointer(&self, modifiers: ModifiersState) -> bool {
        self.pointer.permits_pointer(modifiers)
    }
}
impl BuildContext<'_> {
    /// Record the actual native host independently of authored selection style. None clears
    /// that native kind (for example, a link becoming a non-navigable placeholder).
    pub fn provide_text_selection_host(
        &mut self,
        owner: ElementId,
        host: Option<TextSelectionHost>,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        if self.scene.text_documents.hosts.get(&owner) == Some(&host) {
            return Ok(());
        }
        if !self.scene.text_documents.hosts.contains_key(&owner) {
            self.on_unmount(owner, move |ctx| {
                if ctx.scene.text_documents.hosts.remove(&owner).is_some() {
                    ctx.scene.text_documents.advance();
                }
                Ok(())
            })?;
        }
        self.scene.text_documents.hosts.insert(owner, host);
        self.scene.text_documents.advance();
        self.redraw_signal.set(true);
        Ok(())
    }

    /// Declare native document selection policy on a live actual owner. Unspecified fields
    /// inherit independently. Replacing an unchanged declaration does not invalidate descendants.
    pub fn provide_text_selection_style(
        &mut self,
        owner: ElementId,
        style: TextSelectionStyle,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        if self.scene.text_documents.styles.get(&owner) == Some(&style) {
            return Ok(());
        }
        if !self.scene.text_documents.styles.contains_key(&owner) {
            self.on_unmount(owner, move |ctx| {
                if ctx.scene.text_documents.styles.remove(&owner).is_some() {
                    ctx.scene.text_documents.advance();
                }
                Ok(())
            })?;
        }
        self.scene.text_documents.styles.insert(owner, style);
        self.scene.text_documents.advance();
        self.redraw_signal.set(true);
        Ok(())
    }
}
