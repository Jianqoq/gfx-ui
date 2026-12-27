//! Keyed native subtrees survive logical removal until their descendant exits finish.
use super::{
    Motion,
    membership::{Member, Membership},
    registry::Registry,
};
use crate::{
    build::{BuildContext, Widget, WidgetTraceNode},
    elements::{DynChildId, DynChildren, DynMutationBatch, DynMutationOutcome, DynMutationTicket},
    layout::StyleExt,
    scene::scene::RetainedPresentation,
};
pub use gfx_motion::presence::PresenceMode;
use std::collections::BTreeMap;

type Mount = Box<dyn FnOnce(&mut DynMutationBatch, Member) -> anyhow::Result<DynChildId>>;
/// An owned, typed factory. Existing keys retain their original widget and state.
pub struct PresenceChild {
    mount: Mount,
    exit_presentation: RetainedPresentation,
}
impl PresenceChild {
    pub fn new<W: Widget + StyleExt + WidgetTraceNode + 'static>(
        setup: impl for<'a> FnOnce(&mut Motion<W>, &mut BuildContext<'a>) -> crate::errors::Result<()>
        + 'static,
    ) -> Self {
        let mount = Box::new(move |batch: &mut DynMutationBatch, signal: Member| {
            Ok(batch.push_with::<Motion<W>, _>(move |widget, ctx| {
                signal.0.borrow_mut().root = Some(widget.id());
                signal.0.borrow_mut().redraw = std::rc::Rc::downgrade(ctx.redraw_signal);
                widget.controller().0.borrow_mut().exit_group =
                    Some(signal.0.borrow().group.clone());
                widget.membership = Some(Membership::new(signal.clone()));
                let weak = std::rc::Rc::downgrade(&signal.0);
                ctx.on_unmount(widget.id(), move |_| {
                    if let Some(member) = weak.upgrade() {
                        member.borrow_mut().root = None;
                    }
                    Ok(())
                })?;
                setup(widget, ctx)?;
                Ok(())
            })?)
        });
        Self {
            mount,
            exit_presentation: RetainedPresentation::PaintOnly,
        }
    }

    /// Keep the painted root's static accessibility role and name through its exit.
    /// Static roles such as images and labels qualify. Descendants, focus and actions
    /// retire at exit start. The opt-in belongs to the originally mounted key.
    pub fn retain_exit_semantics(mut self) -> Self {
        self.exit_presentation = RetainedPresentation::PassiveSemanticRoot;
        self
    }
}
mod registration;
pub use registration::{ExitCompletion, PresenceHandle, PresenceRegistration};
#[derive(Clone)]
struct Mounted {
    id: DynChildId,
    member: Member,
}
struct Pending<K: Ord + Clone> {
    ticket: DynMutationTicket,
    model: gfx_motion::presence::Presence<K>,
    mounted: BTreeMap<K, Mounted>,
}
/// A real native dynamic host with keyed sync, wait and pop-layout exit retention.
///
/// `reconcile` accepts owned factories; factories for retained keys are discarded. Preparation
/// commits through DynChildren's normal safe-phase transaction and candidate rollback.
pub struct AnimatePresence<K: Ord + Clone + 'static> {
    view: Box<DynChildren>,
    scope: crate::layout::LayoutTreeScope,
    alive: bool,
    dirty: bool,
    model: gfx_motion::presence::Presence<K>,
    requested: Vec<K>,
    factories: BTreeMap<K, PresenceChild>,
    mounted: BTreeMap<K, Mounted>,
    pending: Option<Pending<K>>,
}
impl<K: Ord + Clone + 'static> AnimatePresence<K> {
    pub fn surface(&self) -> &crate::elements::Rect {
        self.view.surface()
    }
    pub fn surface_mut(&mut self) -> &mut crate::elements::Rect {
        self.view.surface_mut()
    }
    pub fn mode(&mut self, mode: PresenceMode) -> anyhow::Result<&mut Self> {
        anyhow::ensure!(self.alive, "presence host was removed");
        anyhow::ensure!(
            self.mounted.is_empty() && self.pending.is_none() && self.requested.is_empty(),
            "set presence mode before adding children"
        );
        self.model = gfx_motion::presence::Presence::new(mode);
        Ok(self)
    }
    pub fn reconcile(
        &mut self,
        children: impl IntoIterator<Item = (K, PresenceChild)>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(self.alive, "presence host was removed");
        let children: Vec<_> = children.into_iter().collect();
        let keys: Vec<_> = children.iter().map(|(key, _)| key.clone()).collect();
        self.model.clone().reconcile(keys.clone())?;
        // A completed exit is not an unmount until the structural batch commits. Superseding
        // that batch preserves the same native identity when a key reopens in between.
        if let Some(pending) = self.pending.take()
            && !self.view.handle().cancel_pending(&pending.ticket)
        {
            self.accept(pending)?;
        }
        self.requested = keys;
        self.dirty = true;
        self.factories = children
            .into_iter()
            .filter(|(key, _)| !self.mounted.contains_key(key))
            .collect();
        self.view.get_base().request_redraw();
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.mounted.len()
    }
    pub fn is_empty(&self) -> bool {
        self.mounted.is_empty()
    }
    pub fn element(&self, key: &K) -> Option<crate::ids::ElementId> {
        self.mounted
            .get(key)
            .and_then(|item| item.member.0.borrow().root)
    }
    fn accept(&mut self, pending: Pending<K>) -> anyhow::Result<bool> {
        match pending.ticket.outcome() {
            DynMutationOutcome::Pending => {
                self.pending = Some(pending);
                return Ok(false);
            }
            DynMutationOutcome::Committed { .. } => {
                self.model = pending.model;
                self.mounted = pending.mounted;
                self.publish();
            }
            DynMutationOutcome::Rejected { error } => {
                self.requested = self
                    .model
                    .children()
                    .iter()
                    .filter(|child| child.present)
                    .map(|child| child.key.clone())
                    .collect();
                self.factories.clear();
                return Err(error.into());
            }
        }
        Ok(true)
    }
    fn poll(&mut self) -> anyhow::Result<bool> {
        match self.pending.take() {
            Some(pending) => self.accept(pending),
            None => Ok(false),
        }
    }
    fn publish(&self) {
        for child in self.model.children() {
            self.mounted[&child.key].member.update(
                child.generation,
                child.present,
                child.pop_layout,
            );
        }
        self.view.get_base().request_redraw();
    }
    fn plan(&mut self, ctx: &mut BuildContext<'_>) -> anyhow::Result<()> {
        if self.pending.is_some()
            || !self.dirty && self.model.children().iter().all(|child| child.present)
        {
            return Ok(());
        }
        self.dirty = false;
        let mut model = self.model.clone();
        model.reconcile(self.requested.clone())?;
        let registry = Registry::get(ctx);
        for child in self.model.children().iter().filter(|child| !child.present) {
            let state = self.mounted[&child.key].member.0.borrow();
            if state.applied
                && !state.present
                && state.generation == child.generation
                && let Some(root) = state.root
                && registry.settled(ctx.tree, root)?
            {
                model.complete(&child.key, child.generation);
            }
        }
        let old_keys: Vec<_> = self
            .model
            .children()
            .iter()
            .map(|child| &child.key)
            .collect();
        let new_keys: Vec<_> = model.children().iter().map(|child| &child.key).collect();
        if old_keys == new_keys {
            let changed = self.model.children() != model.children();
            self.model = model;
            if changed {
                self.publish();
            }
            return Ok(());
        }
        let handle = self.view.handle();
        let mut batch = handle.batch();
        let mut mounted = self.mounted.clone();
        for (key, item) in &self.mounted {
            if !new_keys.contains(&key) {
                batch.remove(item.id)?;
                mounted.remove(key);
            }
        }
        for (index, child) in model.children().iter().enumerate() {
            if !mounted.contains_key(&child.key) {
                let factory = self
                    .factories
                    .remove(&child.key)
                    .ok_or_else(|| anyhow::anyhow!("missing factory for new presence key"))?;
                let member = Member::new(child.generation, factory.exit_presentation);
                let id = (factory.mount)(&mut batch, member.clone())?;
                mounted.insert(child.key.clone(), Mounted { id, member });
            }
            batch.move_child(mounted[&child.key].id, index)?;
        }
        self.pending = Some(Pending {
            ticket: handle.submit(batch)?,
            model,
            mounted,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
mod widget;
