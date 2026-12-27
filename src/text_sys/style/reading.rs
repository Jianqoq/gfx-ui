//! One cached native ancestry/subscription protocol for inherited style projections.
use super::{StyleRevision, TextStyle, registry::OwnerLayers};
use crate::{
    build::BuildContext,
    ids::ElementId,
    layout::LayoutTreeScope,
    var::{State, WatchHandle},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// Which native declarations contribute to an inherited text style reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStyleScope {
    /// Exclude the owner's declaration, avoiding feedback into its own computed style.
    Ancestors,
    /// Include the owner's declaration as well as all real native ancestors.
    SelfAndAncestors,
}

impl From<TextStyleScope> for OwnerLayers {
    fn from(scope: TextStyleScope) -> Self {
        match scope {
            TextStyleScope::Ancestors => Self::Excluded,
            TextStyleScope::SelfAndAncestors => Self::All,
        }
    }
}

#[derive(Default)]
struct Cache {
    observed: StyleRevision,
    topology: Option<u64>,
    sources: Vec<State<TextStyle>>,
    watchers: Vec<WatchHandle>,
}
type Resolve<T> = fn(&[State<TextStyle>]) -> anyhow::Result<T>;
struct Inner<T> {
    alive: Cell<bool>,
    changed: Cell<bool>,
    epoch: Cell<u64>,
    cache: RefCell<Cache>,
    registry: Rc<Cell<StyleRevision>>,
    value: State<T>,
    redraw: Rc<Cell<bool>>,
    resolve: Resolve<T>,
}
impl<T: Clone + PartialEq + 'static> Inner<T> {
    fn retire(&self) {
        if !self.alive.replace(false) {
            return;
        }
        self.epoch.set(self.epoch.get().wrapping_add(1));
        self.changed.set(false);
        let (sources, watchers) = {
            let mut cache = self.cache.borrow_mut();
            (
                std::mem::take(&mut cache.sources),
                std::mem::take(&mut cache.watchers),
            )
        };
        drop(watchers);
        drop(sources);
    }
    fn source_changed(&self, epoch: u64) {
        if !self.alive.get() || self.epoch.get() != epoch {
            return;
        }
        let cache = self.cache.borrow();
        // An unresolved/error state still needs a recovery frame when the source returns
        // to the last publication. Equality suppresses work only for settled observations.
        if !self.changed.get()
            && cache.observed == self.registry.get()
            && let Ok(value) = (self.resolve)(&cache.sources)
            && value == *self.value.get_ref()
        {
            return;
        }
        drop(cache);
        self.changed.set(true);
        self.redraw.set(true);
    }
}
struct Owner<T: Clone + PartialEq + 'static>(Weak<Inner<T>>);
impl<T: Clone + PartialEq + 'static> Drop for Owner<T> {
    fn drop(&mut self) {
        if let Some(inner) = self.0.upgrade() {
            inner.retire();
        }
    }
}
pub(super) struct Reading<T: Clone + PartialEq + 'static> {
    owner: ElementId,
    window: LayoutTreeScope,
    scope: OwnerLayers,
    inner: Rc<Inner<T>>,
}
impl<T: Clone + Default + PartialEq + 'static> Reading<T> {
    pub(super) fn new(
        ctx: &mut BuildContext,
        owner: ElementId,
        scope: OwnerLayers,
        resolve: Resolve<T>,
    ) -> anyhow::Result<Self> {
        ctx.tree.node(owner)?;
        ctx.tree.validate_candidate_owner(owner)?;
        let reading = Self {
            owner,
            window: ctx.tree.scope().clone(),
            scope,
            inner: Rc::new(Inner {
                alive: Cell::new(true),
                changed: Cell::new(true),
                epoch: Cell::new(0),
                cache: RefCell::default(),
                registry: ctx.scene.text_styles.revision.clone(),
                value: State::new(T::default()),
                redraw: ctx.redraw_signal.clone(),
                resolve,
            }),
        };
        let lease = Owner(Rc::downgrade(&reading.inner));
        reading.prepare(ctx)?;
        ctx.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(reading)
    }
    pub(super) fn source(&self) -> State<T> {
        self.inner.value.clone()
    }
    pub(super) fn is_alive(&self) -> bool {
        self.inner.alive.get()
    }
    pub(super) fn prepare(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        // Publications may update an observed declaration. Settle reentrant feedback before
        // returning, but bound application cycles so they cannot block the native UI thread.
        for _ in 0..64 {
            self.prepare_once(ctx)?;
            if !self.is_pending()
                && self.inner.cache.borrow().topology == Some(ctx.tree.structure_generation())
            {
                return Ok(());
            }
        }
        anyhow::bail!("text style dependencies did not stabilize within one preparation")
    }
    fn prepare_once(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.is_alive() && &self.window == ctx.tree.scope() && ctx.tree.has_node(self.owner),
            "text style reading belongs to another window or has retired"
        );
        let revision = self.inner.registry.get();
        let topology = ctx.tree.structure_generation();
        let rebuild = {
            let cache = self.inner.cache.borrow();
            cache.observed != revision || cache.topology != Some(topology)
        };
        if rebuild {
            let sources = if revision.has_scopes {
                ctx.scene
                    .text_styles
                    .scoped_sources(ctx.tree, self.owner, self.scope)?
            } else {
                Vec::new()
            };
            let changed = {
                let cache = self.inner.cache.borrow();
                cache.sources.len() != sources.len()
                    || cache
                        .sources
                        .iter()
                        .zip(&sources)
                        .any(|(old, new)| !Rc::ptr_eq(&old.get(), &new.get()))
            };
            if changed {
                let epoch = self.inner.epoch.get().wrapping_add(1);
                self.inner.epoch.set(epoch);
                let watchers = sources
                    .iter()
                    .map(|source| {
                        let weak = Rc::downgrade(&self.inner);
                        source.watch(move || {
                            if let Some(inner) = weak.upgrade() {
                                inner.source_changed(epoch);
                            }
                        })
                    })
                    .collect();
                let retired = {
                    let mut cache = self.inner.cache.borrow_mut();
                    cache.sources = sources;
                    std::mem::replace(&mut cache.watchers, watchers)
                };
                drop(retired);
                self.inner.changed.set(true);
            }
            let mut cache = self.inner.cache.borrow_mut();
            cache.observed = revision;
            cache.topology = Some(topology);
        }
        if self.inner.changed.get() {
            let value = (self.inner.resolve)(&self.inner.cache.borrow().sources)?;
            // Release cache/source borrows before notifying application-owned dependants.
            // Failed validation leaves the prior publication and the pending retry intact.
            self.inner.changed.set(false);
            self.inner.value.set_if_changed(value);
        }
        Ok(())
    }
    pub(super) fn suspend(&self) {
        self.inner.epoch.set(self.inner.epoch.get().wrapping_add(1));
        let retired = self.inner.cache.take();
        self.inner.changed.set(true);
        drop(retired);
        self.inner.value.set_if_changed(T::default());
    }
    pub(super) fn is_pending(&self) -> bool {
        !self.is_alive()
            || self.inner.changed.get()
            || self.inner.cache.borrow().observed != self.inner.registry.get()
    }
    #[cfg(test)]
    pub(super) fn epoch(&self) -> u64 {
        self.inner.epoch.get()
    }
}
impl<T: Clone + PartialEq + 'static> Drop for Reading<T> {
    fn drop(&mut self) {
        self.inner.retire();
    }
}
