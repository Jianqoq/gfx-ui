//! Owner-scoped currentColor reads; share real ancestry with Text without observing font metrics.
use super::{StyleRevision, TextStyle};
use crate::{
    Brush,
    build::BuildContext,
    ids::ElementId,
    layout::LayoutTreeScope,
    var::{State, WatchHandle},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// Which declarations contribute to a native currentColor reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextColorScope {
    /// Exclude the owner: useful when the owner paints an animated color of its own.
    Ancestors,
    /// Include the owner's declaration, as an SVG's CSS currentColor does.
    SelfAndAncestors,
}
#[derive(Default)]
struct Cache {
    observed: StyleRevision,
    topology: Option<u64>,
    sources: Vec<State<TextStyle>>,
    watchers: Vec<WatchHandle>,
}
struct Inner {
    alive: Cell<bool>,
    changed: Cell<bool>,
    epoch: Cell<u64>,
    cache: RefCell<Cache>,
    registry: Rc<Cell<StyleRevision>>,
    value: State<Option<Brush>>,
    redraw: Rc<Cell<bool>>,
}
impl Inner {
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
        if cache.observed == self.registry.get() && resolve(&cache.sources) == *self.value.get_ref()
        {
            return;
        }
        drop(cache);
        self.changed.set(true);
        self.redraw.set(true);
    }
}
fn resolve(sources: &[State<TextStyle>]) -> Option<Brush> {
    sources
        .iter()
        .find_map(|source| source.get_ref().color.clone())
}
struct Owner(Weak<Inner>);
impl Drop for Owner {
    fn drop(&mut self) {
        if let Some(inner) = self.0.upgrade() {
            inner.retire();
        }
    }
}

/// A live native color source. Call prepare before using it in each widget preparation.
/// Stable preparation does not walk ancestors or replace subscriptions. Sources update on prepare;
/// changed declarations request a real frame. Dropping this reading or its owner retires observation.
/// None means no native ancestor declared a color; the consumer keeps its own normal default.
pub struct TextColorReading {
    owner: ElementId,
    window: LayoutTreeScope,
    scope: TextColorScope,
    inner: Rc<Inner>,
}
impl TextColorReading {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        owner: ElementId,
        scope: TextColorScope,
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
                value: State::new(None),
                redraw: ctx.redraw_signal.clone(),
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
    pub fn source(&self) -> State<Option<Brush>> {
        self.inner.value.clone()
    }
    pub fn is_alive(&self) -> bool {
        self.inner.alive.get()
    }
    pub fn prepare(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        // Publishing the resolved color can update a dependant declaration. Settle that value
        // before painting; cap application feedback so a cycle cannot block the native UI thread.
        for _ in 0..64 {
            self.prepare_once(ctx)?;
            if !self.is_pending()
                && self.inner.cache.borrow().topology == Some(ctx.tree.structure_generation())
            {
                return Ok(());
            }
        }
        anyhow::bail!("text color dependencies did not stabilize within one preparation")
    }
    fn prepare_once(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.is_alive() && &self.window == ctx.tree.scope() && ctx.tree.has_node(self.owner),
            "text color reading belongs to another window or has retired"
        );
        let revision = self.inner.registry.get();
        let topology = ctx.tree.structure_generation();
        let rebuild = {
            let cache = self.inner.cache.borrow();
            cache.observed != revision || cache.topology != Some(topology)
        };
        if rebuild {
            let sources = if revision.has_scopes {
                ctx.scene.text_styles.scoped_sources(
                    ctx.tree,
                    self.owner,
                    self.scope == TextColorScope::SelfAndAncestors,
                )?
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
        if self.inner.changed.replace(false) {
            let value = resolve(&self.inner.cache.borrow().sources);
            // Release cache/source borrows before notifying application-owned dependants.
            self.inner.value.set_if_changed(value);
        }
        Ok(())
    }
    pub(crate) fn is_pending(&self) -> bool {
        !self.is_alive()
            || self.inner.changed.get()
            || self.inner.cache.borrow().observed != self.inner.registry.get()
    }
}
impl Drop for TextColorReading {
    fn drop(&mut self) {
        self.inner.retire();
    }
}
#[cfg(test)]
mod tests;
