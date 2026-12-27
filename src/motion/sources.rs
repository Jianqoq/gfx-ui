//! Window-owned frame inputs. Dirty sources run before the shared value graph, without a timer.
use crate::ids::ElementId;
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
};

#[derive(Clone, Copy)]
pub(crate) struct FrameTime {
    pub frame: u64,
    pub time: f64,
}
type Update = Box<dyn FnMut(FrameTime) -> anyhow::Result<bool>>;
struct Data {
    update: Update,
    resources: Vec<Box<dyn std::any::Any>>,
}
struct Registry {
    next: Cell<u64>,
    frame: Cell<u64>,
    nodes: RefCell<BTreeMap<u64, Weak<Source>>>,
    owned: RefCell<BTreeMap<u64, Rc<Source>>>,
    owners: RefCell<FxHashMap<ElementId, BTreeSet<u64>>>,
    dirty: [RefCell<BTreeSet<u64>>; 2],
    redraw: Rc<Cell<bool>>,
}
pub(crate) struct Sources(Rc<Registry>);
pub(crate) struct Source {
    id: u64,
    owner: ElementId,
    alive: Cell<bool>,
    output: bool,
    registry: Weak<Registry>,
    data: RefCell<Option<Data>>,
}
impl Sources {
    pub fn new(redraw: Rc<Cell<bool>>) -> Self {
        Self(Rc::new(Registry {
            next: Cell::new(0),
            frame: Cell::new(0),
            nodes: RefCell::default(),
            owned: RefCell::default(),
            owners: RefCell::default(),
            dirty: Default::default(),
            redraw,
        }))
    }
    pub fn register(
        &self,
        owner: ElementId,
        update: impl FnMut(FrameTime) -> anyhow::Result<bool> + 'static,
    ) -> Rc<Source> {
        self.register_phase(owner, false, update)
    }
    pub fn register_output(
        &self,
        owner: ElementId,
        update: impl FnMut(FrameTime) -> anyhow::Result<bool> + 'static,
    ) -> Rc<Source> {
        self.register_phase(owner, true, update)
    }
    fn register_phase(
        &self,
        owner: ElementId,
        output: bool,
        update: impl FnMut(FrameTime) -> anyhow::Result<bool> + 'static,
    ) -> Rc<Source> {
        let id = self.0.next.get();
        self.0
            .next
            .set(id.checked_add(1).expect("motion source identity exhausted"));
        let source = Rc::new(Source {
            id,
            owner,
            alive: Cell::new(true),
            output,
            registry: Rc::downgrade(&self.0),
            data: RefCell::new(Some(Data {
                update: Box::new(update),
                resources: Vec::new(),
            })),
        });
        self.0.nodes.borrow_mut().insert(id, Rc::downgrade(&source));
        self.0
            .owners
            .borrow_mut()
            .entry(owner)
            .or_default()
            .insert(id);
        source.dirty();
        source
    }
    pub fn own(&self, source: &Rc<Source>) {
        self.0.owned.borrow_mut().insert(source.id, source.clone());
    }
    pub fn begin_frame(&self) {
        self.0.frame.set(
            self.0
                .frame
                .get()
                .checked_add(1)
                .expect("motion source frame identity exhausted"),
        );
    }
    pub fn update_inputs(&self, time: f64) -> anyhow::Result<bool> {
        self.update(time, false)
    }
    pub fn update_outputs(&self, time: f64) -> anyhow::Result<bool> {
        self.update(time, true)
    }
    fn update(&self, time: f64, output: bool) -> anyhow::Result<bool> {
        let pending = std::mem::take(&mut *self.0.dirty[usize::from(output)].borrow_mut());
        let mut changed = false;
        let mut errors = crate::errors::TeardownErrors::default();
        for id in pending {
            let source = self.0.nodes.borrow().get(&id).and_then(Weak::upgrade);
            if let Some(source) = source {
                errors.record(
                    source
                        .update(FrameTime {
                            frame: self.0.frame.get(),
                            time,
                        })
                        .map(|value| changed |= value),
                );
            }
        }
        errors.finish()?;
        Ok(changed)
    }
    pub fn has_pending(&self) -> bool {
        self.0.dirty.iter().any(|dirty| !dirty.borrow().is_empty())
    }
    pub fn retire(&self, owner: ElementId) {
        let ids = self
            .0
            .owners
            .borrow_mut()
            .remove(&owner)
            .unwrap_or_default();
        for id in ids {
            let source = self.0.nodes.borrow().get(&id).and_then(Weak::upgrade);
            if let Some(source) = source {
                source.retire();
            }
        }
    }
}
impl Drop for Sources {
    fn drop(&mut self) {
        let sources = self
            .0
            .nodes
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect::<Vec<_>>();
        for source in sources {
            source.retire();
        }
    }
}
impl Source {
    pub fn is_alive(&self) -> bool {
        self.alive.get()
    }
    pub fn dirty(&self) {
        if self.alive.get()
            && let Some(registry) = self.registry.upgrade()
        {
            registry.dirty[usize::from(self.output)]
                .borrow_mut()
                .insert(self.id);
            registry.redraw.set(true);
        }
    }
    pub fn retain(&self, resource: impl std::any::Any) {
        let mut resource = Some(Box::new(resource) as Box<dyn std::any::Any>);
        {
            let mut data = self.data.borrow_mut();
            if let Some(data) = data.as_mut() {
                data.resources.push(resource.take().unwrap());
            }
        }
        drop(resource);
    }
    fn update(&self, time: FrameTime) -> anyhow::Result<bool> {
        let Some(mut data) = self.data.borrow_mut().take() else {
            self.dirty();
            return Ok(false);
        };
        let result = (data.update)(time);
        if self.alive.get() {
            *self.data.borrow_mut() = Some(data);
            if result.is_err() {
                self.dirty();
            }
        }
        result
    }
    pub fn retire(&self) {
        if !self.alive.replace(false) {
            return;
        }
        let mut retired_owner = None;
        if let Some(registry) = self.registry.upgrade() {
            registry.nodes.borrow_mut().remove(&self.id);
            registry.dirty[usize::from(self.output)]
                .borrow_mut()
                .remove(&self.id);
            retired_owner = registry.owned.borrow_mut().remove(&self.id);
            let mut owners = registry.owners.borrow_mut();
            if let Some(ids) = owners.get_mut(&self.owner) {
                ids.remove(&self.id);
                if ids.is_empty() {
                    owners.remove(&self.owner);
                }
            }
        }
        let data = self.data.borrow_mut().take();
        drop(data);
        drop(retired_owner);
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        self.retire();
    }
}

#[cfg(test)]
mod tests;
