use super::BuildContext;
use crate::{ids::ElementId, scene::scroll::ScrollParent};
impl BuildContext<'_> {
    /// Change a subtree's scroll continuation without changing its layout/semantic parent.
    pub fn set_scroll_parent(
        &mut self,
        owner: ElementId,
        parent: ScrollParent,
    ) -> crate::errors::Result<()> {
        self.tree.node(owner)?;
        self.scene.set_scroll_parent(owner, parent);
        Ok(())
    }
    /// Lock user-driven scrolling at the window root for this logical owner. Multiple owners
    /// compose independently; actual owner removal retires the lock, not popup animation/remount.
    pub fn set_document_scroll_lock(
        &mut self,
        owner: ElementId,
        locked: bool,
    ) -> crate::errors::Result<()> {
        self.tree.node(owner)?;
        self.scene.set_document_scroll_lock(owner, locked);
        Ok(())
    }
}
