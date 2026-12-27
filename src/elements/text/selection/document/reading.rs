//! Text opts in only after preparation establishes a live document and inherited policy.
use super::*;
use crate::{elements::Text, layout::StyleExt};
use std::rc::Weak;
struct Attachment {
    id: ElementId,
    core: RefCell<Weak<Core>>,
    alive: Cell<bool>,
}
impl Attachment {
    fn detach(&self) {
        let previous = self.core.replace(Weak::new());
        if let Some(previous) = previous.upgrade() {
            previous.remove(self.id);
        }
    }
}
impl Drop for Attachment {
    fn drop(&mut self) {
        self.detach();
    }
}
#[derive(Default)]
pub(crate) struct Reading {
    key: Option<registry::Revision>,
    cached: Option<(Weak<Core>, policy::Resolved)>,
    attachment: Option<Rc<Attachment>>,
    isolated: bool,
}
impl Reading {
    pub fn owns_selection(&self) -> bool {
        self.attachment.as_ref().is_some_and(|attachment| {
            attachment.core.borrow().upgrade().is_some_and(|core| {
                core.alive.get() && core.members.borrow().contains_key(&attachment.id)
            })
        })
    }
    pub fn isolate(&mut self) {
        self.isolated = true;
        self.detach();
    }
    fn detach(&self) {
        if let Some(attachment) = &self.attachment {
            attachment.detach();
        }
    }
    fn prepare(
        &mut self,
        text: &mut Text,
        ctx: &mut BuildContext,
        content_changed: bool,
    ) -> anyhow::Result<()> {
        if self.isolated {
            text.prepare_local_selection(ctx, false)?;
            self.detach();
            return Ok(());
        }
        let key = ctx.scene.text_documents.revision_for(ctx.tree);
        if self.key != Some(key) {
            self.cached = ctx
                .scene
                .text_documents
                .resolve(ctx.tree, text.id())?
                .map(|(core, policy)| (Rc::downgrade(&core), policy));
            self.key = Some(key);
        }
        let current = self
            .cached
            .as_ref()
            .and_then(|(core, policy)| core.upgrade().map(|core| (core, policy)));
        // Even text excluded by user-select:none is managed by the surrounding document.
        text.prepare_local_selection(
            ctx,
            current.as_ref().is_none_or(|(core, _)| !core.alive.get()),
        )?;
        let Some((core, policy)) = current.filter(|(core, policy)| {
            core.alive.get() && policy.pointer.participates() && text.is_visible()
        }) else {
            self.detach();
            return Ok(());
        };
        let attachment = if let Some(attachment) = &self.attachment {
            attachment.clone()
        } else {
            let attachment = Rc::new(Attachment {
                id: text.id(),
                core: RefCell::new(Weak::new()),
                alive: Cell::new(true),
            });
            let retired = attachment.clone();
            ctx.on_unmount(text.id(), move |_| {
                retired.alive.set(false);
                retired.detach();
                Ok(())
            })?;
            self.attachment = Some(attachment.clone());
            attachment
        };
        anyhow::ensure!(
            attachment.alive.get(),
            "Text document membership has retired"
        );
        let same = attachment
            .core
            .borrow()
            .upgrade()
            .is_some_and(|previous| Rc::ptr_eq(&previous, &core));
        if !same {
            attachment.detach();
            attachment.core.replace(Rc::downgrade(&core));
        }
        core.submit(text.id(), text.selection_handle(), policy, content_changed);
        Ok(())
    }
}
impl Text {
    pub(crate) fn prepare_document_selection(
        &mut self,
        ctx: &mut BuildContext,
        content_changed: bool,
    ) -> anyhow::Result<()> {
        let mut reading = std::mem::take(&mut self.document);
        let result = reading.prepare(self, ctx, content_changed);
        self.document = reading;
        result
    }
}
