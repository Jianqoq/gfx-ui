//! Window-local document selection over prepared native Text owners.
mod hit;
mod pointer;
mod policy;
mod policy_reader;
pub use policy_reader::TextSelectionPolicyReading;
mod reading;
mod registry;
#[cfg(test)]
mod tests;
pub use policy::{TextSelectionHost, TextSelectionPolicy, TextSelectionStyle, TextUserSelect};
pub(crate) use reading::Reading;
pub(crate) use registry::Registry;

use super::{TextSelectionGroup, TextSelectionHandle};
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    layout::LayoutTree,
};
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Member {
    selection: TextSelectionHandle,
    policy: policy::Resolved,
}
struct Core {
    root: ElementId,
    alive: Cell<bool>,
    selection: TextSelectionGroup,
    members: RefCell<FxHashMap<ElementId, Member>>,
    containers: RefCell<FxHashMap<ElementId, hit::Container>>,
    surface_order: RefCell<Vec<ElementId>>,
    membership_revision: Cell<u64>,
    prepared: Cell<Option<(registry::Revision, u64)>>,
    changed_text: RefCell<Vec<ElementId>>,
}
impl Core {
    fn submit(
        &self,
        id: ElementId,
        selection: TextSelectionHandle,
        policy: &policy::Resolved,
        content_changed: bool,
    ) {
        let (membership_changed, policy_changed) = {
            let mut members = self.members.borrow_mut();
            let previous = members.get(&id);
            let membership_changed =
                previous.is_none_or(|entry| entry.policy.separator != policy.separator);
            let policy_changed = previous.is_some_and(|entry| entry.policy != *policy);
            if previous.is_none_or(|entry| entry.policy != *policy) {
                members.insert(
                    id,
                    Member {
                        selection,
                        policy: policy.clone(),
                    },
                );
            }
            (membership_changed, policy_changed)
        };
        if membership_changed {
            self.membership_revision
                .set(self.membership_revision.get().wrapping_add(1));
        }
        if policy_changed {
            self.selection.pointer_cancelled();
        }
        if content_changed {
            self.changed_text.borrow_mut().push(id);
        }
    }
    fn remove(&self, id: ElementId) {
        let removed = self.members.borrow_mut().remove(&id).is_some();
        if removed {
            self.membership_revision
                .set(self.membership_revision.get().wrapping_add(1));
            self.changed_text
                .borrow_mut()
                .retain(|member| *member != id);
            // Publish outside registry borrows; selection observers can remove another member.
            self.selection.remove_member(id);
        }
    }
    fn prepare(&self, tree: &LayoutTree, registry: &Registry) -> anyhow::Result<()> {
        if !self.alive.get() {
            return Ok(());
        }
        let key = (registry.revision_for(tree), self.membership_revision.get());
        if self.prepared.get() != Some(key) {
            let (next, containers) = hit::collect(
                tree,
                self.root,
                registry,
                &self.members.borrow(),
                &mut self.surface_order.borrow_mut(),
            )?;
            if self.containers.replace(containers) != *self.containers.borrow() {
                self.selection.pointer_cancelled();
            }
            self.prepared.set(Some(key));
            self.selection.replace_members(next)?;
        }
        let mut changed = std::mem::take(&mut *self.changed_text.borrow_mut());
        if !changed.is_empty() {
            self.selection.reconcile_members(changed.iter().copied());
            changed.clear();
            // Keep the source-update capacity; stable and single-label updates do not create
            // another hash table on every frame. Reentrant updates keep their own pending IDs.
            let mut pending = self.changed_text.borrow_mut();
            if pending.is_empty() && pending.capacity() < changed.capacity() {
                std::mem::swap(&mut *pending, &mut changed);
            }
        }
        Ok(())
    }

    fn retire(&self) {
        if self.alive.replace(false) {
            self.members.borrow_mut().clear();
            self.containers.borrow_mut().clear();
            self.surface_order.borrow_mut().clear();
            self.changed_text.borrow_mut().clear();
            self.selection.pointer_cancelled();
            self.selection
                .replace_members(Vec::new())
                .expect("an empty document has no invalid members");
        }
    }
}

/// One document selection authority for a native window subtree.
///
/// Install on the actual application root. Ordinary prepared Text joins automatically, in
/// authored tree order. Editable handles and explicitly standalone selectable Text retain their
/// separate selection authority. This adds no layout, hit or focus surface.
#[derive(Clone)]
pub struct TextSelectionDocument(Rc<Core>);
impl TextSelectionDocument {
    pub fn new(ctx: &mut BuildContext, root: &impl Widget) -> anyhow::Result<Self> {
        anyhow::ensure!(
            Rc::ptr_eq(&root.get_base().get_redraw_signal(), ctx.redraw_signal),
            "Text selection document belongs to another window"
        );
        ctx.validate_owner(root.id())?;
        if let Some(existing) = &ctx.scene.text_documents.document {
            anyhow::ensure!(
                existing.root == root.id(),
                "This window already has a text selection document"
            );
            return Ok(Self(existing.clone()));
        }
        let core = Rc::new(Core {
            root: root.id(),
            alive: Cell::new(true),
            selection: TextSelectionGroup::default(),
            members: RefCell::default(),
            containers: RefCell::default(),
            surface_order: RefCell::default(),
            membership_revision: Cell::new(0),
            prepared: Cell::new(None),
            changed_text: RefCell::default(),
        });
        let owner = root.id();
        let commands = core.selection.commands();
        ctx.command_registry
            .register_fallback_batch(owner, &[commands.copy, commands.select_all])?;
        let lease = Rc::downgrade(&core);
        ctx.on_unmount(owner, move |ctx| {
            if let Some(retired) = lease.upgrade() {
                // A failed or retired lease cannot take a later document's authority.
                let same = ctx
                    .scene
                    .text_documents
                    .document
                    .as_ref()
                    .is_some_and(|current| Rc::ptr_eq(current, &retired));
                if same {
                    ctx.scene.text_documents.document.take();
                    ctx.scene.text_documents.advance();
                }
                retired.retire();
            }
            Ok(())
        })?;
        let prepared = core.clone();
        ctx.on_layout_inputs_prepared(owner, move |ctx| {
            prepared.prepare(ctx.tree, &ctx.scene.text_documents)?;
            Ok(false)
        })?;
        pointer::install(ctx, &core)?;
        ctx.scene.text_documents.document = Some(core.clone());
        ctx.scene.text_documents.advance();
        ctx.redraw_signal.set(true);
        Ok(Self(core))
    }
    /// The same native range model and stable commands used by the document input adapter.
    pub fn selection(&self) -> TextSelectionGroup {
        self.0.selection.clone()
    }
    pub fn is_alive(&self) -> bool {
        self.0.alive.get()
    }
}
