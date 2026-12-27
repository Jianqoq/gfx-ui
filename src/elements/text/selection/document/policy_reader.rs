//! Read inherited host/selection policy without taking document or local input authority.
use super::policy::TextSelectionPolicy;
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    layout::LayoutTreeScope,
};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

type Cached = (super::registry::Revision, TextSelectionPolicy);

/// An owner-bound policy reading for composites that provide their own local text surface.
/// Stable reads reuse the native tree/selection registry revision; this owns no input handlers.
pub struct TextSelectionPolicyReading {
    owner: ElementId,
    scope: LayoutTreeScope,
    window: Weak<Cell<bool>>,
    cached: Cell<Option<Cached>>,
}
impl TextSelectionPolicyReading {
    pub fn new(ctx: &BuildContext, owner: &impl Widget) -> anyhow::Result<Self> {
        ctx.validate_widget_owner(owner)?;
        Ok(Self {
            owner: owner.id(),
            scope: ctx.tree.scope().clone(),
            window: Rc::downgrade(ctx.redraw_signal),
            cached: Cell::new(None),
        })
    }
    /// Resolve current declarations through actual native ancestry, independently of document
    /// membership. Never returns a cached value for a foreign window or retired native owner.
    pub fn read(&self, ctx: &BuildContext) -> anyhow::Result<TextSelectionPolicy> {
        anyhow::ensure!(
            self.scope == *ctx.tree.scope()
                && std::ptr::eq(self.window.as_ptr(), Rc::as_ptr(ctx.redraw_signal)),
            "Text selection policy belongs to another window"
        );
        ctx.validate_owner(self.owner)?;
        let key = ctx.scene.text_documents.revision_for(ctx.tree);
        if let Some((previous, policy)) = self.cached.get()
            && previous == key
        {
            return Ok(policy);
        }
        let policy = ctx
            .scene
            .text_documents
            .inherited_policy(ctx.tree, self.owner, None)?
            .expect("unbounded native ancestry always resolves a default policy")
            .interaction_policy();
        self.cached.set(Some((key, policy)));
        Ok(policy)
    }
}
#[cfg(test)]
mod tests;
