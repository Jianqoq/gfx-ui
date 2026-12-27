//! Paint/hit projections never change structural, semantic or keyboard order.
mod layers;
use super::*;
use crate::var::{State, WatchHandle};
pub(super) use layers::LayerOrder;
enum Source {
    Single(StateCell<Option<DynChildId>>),
    Multiple {
        source: State<Vec<DynChildId>>,
        cached: RefCell<Option<Projection>>,
    },
}
struct Projection {
    key: (u64, u64),
    indices: Rc<[usize]>,
}
pub(super) struct ForegroundChild {
    source: Source,
    active: Rc<Cell<bool>>,
    _watch: WatchHandle,
}
impl ForegroundChild {
    pub(super) fn new(source: &StateCell<Option<DynChildId>>, redraw: Rc<Cell<bool>>) -> Self {
        let active = Rc::new(Cell::new(true));
        let live = active.clone();
        let watch = source.watch(move |_| {
            if live.get() {
                redraw.set(true);
            }
        });
        Self {
            source: Source::Single(source.clone()),
            active,
            _watch: watch,
        }
    }
    pub(super) fn multiple(source: &State<Vec<DynChildId>>, redraw: Rc<Cell<bool>>) -> Self {
        let active = Rc::new(Cell::new(true));
        let live = active.clone();
        let watch = source.watch(move || {
            if live.get() {
                redraw.set(true);
            }
        });
        Self {
            source: Source::Multiple {
                source: source.clone(),
                cached: RefCell::new(None),
            },
            active,
            _watch: watch,
        }
    }
    pub(super) fn single(&self) -> Option<DynChildId> {
        match &self.source {
            Source::Single(source) => source.get_val(),
            Source::Multiple { .. } => None,
        }
    }
    pub(super) fn indices(
        &self,
        children: &[super::host::MountedChild],
        order_revision: u64,
    ) -> Option<Rc<[usize]>> {
        let Source::Multiple { source, cached } = &self.source else {
            return None;
        };
        // Source revisions advance before observer delivery, including inside notification batches.
        // Copy the cached Rc before calling any child: reentrant publications cannot invalidate
        // the current traversal or leave a RefCell borrow across application widget code.
        let key = (order_revision, source.revision());
        if let Some(projection) = cached.borrow().as_ref().filter(|p| p.key == key) {
            return Some(projection.indices.clone());
        }
        let positions: FxHashMap<_, _> = children
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        let mut selected = FxHashSet::default();
        let mut foreground = Vec::new();
        for id in source.get_ref().iter() {
            if let Some(&index) = positions.get(id)
                && selected.insert(index)
            {
                foreground.push(index);
            }
        }
        let indices: Rc<[usize]> = (0..children.len())
            .filter(|i| !selected.contains(i))
            .chain(foreground)
            .collect::<Vec<_>>()
            .into();
        cached.replace(Some(Projection {
            key,
            indices: indices.clone(),
        }));
        Some(indices)
    }
}
impl Drop for ForegroundChild {
    fn drop(&mut self) {
        self.active.set(false);
    }
}
