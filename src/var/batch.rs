//! Explicit, synchronous notification transactions. Source values are written immediately;
//! dependency propagation and UI invalidation settle at the outermost batch boundary.
use super::watch::{NotificationNode, Watcher};
use indexmap::IndexMap;
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
};

mod job;
use job::BindingJob;

#[derive(Default)]
struct Scheduler {
    depth: usize,
    flushing: bool,
    pending: IndexMap<usize, Rc<NotificationNode>, rustc_hash::FxBuildHasher>,
    observers: FxHashMap<usize, ObserverEvent>,
    observer_order: VecDeque<usize>,
    deferred_flags: Vec<Rc<Cell<bool>>>,
}
struct ObserverEvent {
    node: Rc<NotificationNode>,
    snapshot: Rc<[Watcher]>,
}
thread_local! { static SCHEDULER: RefCell<Scheduler> = RefCell::new(Scheduler::default()); }

/// Apply related writes with one notification per affected state at the outer boundary.
///
/// Source reads inside the closure see new values immediately. Derived values and bound element
/// dirty flags settle when the outermost batch ends; do not render or read derived outputs as a
/// transaction result inside the closure. Nested batches return their closure result normally.
/// All ready derived bindings run before ordinary observers, including after a reentrant observer
/// writes more state. Separate `bind_*` callbacks retain their individual meaning; `computed`
/// shares one recompute across all its inputs. Binding closures must be pure and list all inputs.
///
/// This is notification batching, not rollback. If the body panics, committed writes still flush
/// before the panic resumes. A callback panic interrupts delivery and resets scheduler ownership;
/// subsequent updates remain usable, as with an ordinary synchronous watcher panic.
pub fn batch<R>(update: impl FnOnce() -> R) -> R {
    SCHEDULER.with(|scheduler| scheduler.borrow_mut().depth += 1);
    let result = catch_unwind(AssertUnwindSafe(update));
    let should_flush = SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        scheduler.depth -= 1;
        scheduler.depth == 0 && !scheduler.flushing
    });
    let flushed = if should_flush {
        catch_unwind(AssertUnwindSafe(flush))
    } else {
        Ok(())
    };
    match result {
        Ok(value) => {
            if let Err(panic) = flushed {
                resume_unwind(panic);
            }
            value
        }
        Err(panic) => {
            drop(flushed);
            resume_unwind(panic)
        }
    }
}

pub(super) fn enqueue(node: &Rc<NotificationNode>) -> bool {
    SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        if scheduler.depth == 0 && !scheduler.flushing {
            return false;
        }
        scheduler
            .pending
            .entry(node.id())
            .or_insert_with(|| node.clone());
        true
    })
}

/// Domain operations may finish inside an enclosing batch. Keep their publication marker until
/// all deferred observers run, and release it on unwind too, without running arbitrary cleanup.
pub(crate) fn defer_flag_reset(flag: &Rc<Cell<bool>>) {
    SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        if (scheduler.depth != 0 || scheduler.flushing) && !flag.replace(true) {
            scheduler.deferred_flags.push(flag.clone());
        }
    });
}
pub(crate) fn is_batch_flushing() -> bool {
    SCHEDULER.with(|scheduler| scheduler.borrow().flushing)
}

struct FlushGuard;
impl Drop for FlushGuard {
    fn drop(&mut self) {
        let retired = SCHEDULER.with(|scheduler| {
            let mut scheduler = scheduler.borrow_mut();
            scheduler.flushing = false;
            scheduler.observer_order.clear();
            (
                std::mem::take(&mut scheduler.pending),
                std::mem::take(&mut scheduler.observers),
                std::mem::take(&mut scheduler.deferred_flags),
            )
        });
        // User captures may own WatchHandles or write state when dropped. Never drop them while
        // holding the thread-local scheduler borrow, including on callback unwind.
        for flag in retired.2 {
            flag.set(false);
        }
        drop((retired.0, retired.1));
    }
}

fn flush() {
    SCHEDULER.with(|scheduler| scheduler.borrow_mut().flushing = true);
    let _guard = FlushGuard;
    loop {
        propagate();
        let next = SCHEDULER.with(|scheduler| {
            let mut scheduler = scheduler.borrow_mut();
            let id = scheduler.observer_order.pop_front()?;
            scheduler.observers.remove(&id)
        });
        let Some(event) = next else {
            break;
        };
        let _node = event.node;
        for watcher in event
            .snapshot
            .iter()
            .filter(|watcher| watcher.target.is_none())
        {
            (watcher.callback)();
            // An observer can normalize a value or start a nested batch. Settle those writes
            // before the next observer reads the graph, without recursive notification dispatch.
            propagate();
        }
    }
}

struct PlanNode {
    node: Rc<NotificationNode>,
    snapshot: Rc<[Watcher]>,
    edges: Vec<usize>,
    incoming: usize,
    jobs: IndexMap<usize, BindingJob, rustc_hash::FxBuildHasher>,
}
impl PlanNode {
    fn new(node: Rc<NotificationNode>) -> Self {
        let snapshot = node.watchers.borrow().dispatch();
        Self {
            node,
            snapshot,
            edges: Vec::new(),
            incoming: 0,
            jobs: IndexMap::default(),
        }
    }
}

fn propagate() {
    loop {
        let roots: Vec<_> =
            SCHEDULER.with(|scheduler| scheduler.borrow().pending.values().cloned().collect());
        if roots.is_empty() {
            return;
        }
        let mut plans = Vec::new();
        let mut positions = FxHashMap::default();
        for root in roots {
            let index = plans.len();
            positions.insert(root.id(), index);
            plans.push(PlanNode::new(root));
        }
        let mut cursor = 0;
        while cursor < plans.len() {
            let snapshot = plans[cursor].snapshot.clone();
            for watcher in snapshot.iter() {
                let Some(target) = watcher.target.as_ref().and_then(|target| target.upgrade())
                else {
                    continue;
                };
                let next = if let Some(index) = positions.get(&target.id()) {
                    *index
                } else {
                    let index = plans.len();
                    positions.insert(target.id(), index);
                    plans.push(PlanNode::new(target));
                    index
                };
                plans[cursor].edges.push(next);
                plans[next].incoming += 1;
            }
            cursor += 1;
        }
        let mut ready: VecDeque<_> = plans
            .iter()
            .enumerate()
            .filter_map(|(i, node)| (node.incoming == 0).then_some(i))
            .collect();
        while let Some(index) = ready.pop_front() {
            let jobs = std::mem::take(&mut plans[index].jobs);
            for job in jobs.into_values() {
                job.run();
            }
            let node = plans[index].node.clone();
            let dirty = SCHEDULER
                .with(|scheduler| scheduler.borrow_mut().pending.swap_remove(&node.id()))
                .is_some();
            if dirty {
                node.mark_dirty();
                let snapshot = plans[index].snapshot.clone();
                if snapshot.iter().any(|watcher| watcher.target.is_none()) {
                    let retired = SCHEDULER.with(|scheduler| {
                        let mut scheduler = scheduler.borrow_mut();
                        if !scheduler.observers.contains_key(&node.id()) {
                            scheduler.observer_order.push_back(node.id());
                        }
                        scheduler.observers.insert(
                            node.id(),
                            ObserverEvent {
                                node: node.clone(),
                                snapshot: snapshot.clone(),
                            },
                        )
                    });
                    drop(retired);
                }
                for watcher in snapshot.iter() {
                    if let Some(binding) = watcher.target.as_ref()
                        && let Some(target) = binding.upgrade()
                    {
                        let target = positions[&target.id()];
                        let id = Rc::as_ptr(&watcher.callback) as *const () as usize;
                        match plans[target].jobs.entry(id) {
                            indexmap::map::Entry::Vacant(entry) => {
                                entry.insert(BindingJob::new(
                                    watcher.callback.clone(),
                                    binding.clone(),
                                ));
                            }
                            indexmap::map::Entry::Occupied(mut entry) => {
                                entry.get_mut().include(binding.clone());
                            }
                        }
                    }
                }
            }
            for edge in std::mem::take(&mut plans[index].edges) {
                plans[edge].incoming -= 1;
                if plans[edge].incoming == 0 {
                    ready.push_back(edge);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
