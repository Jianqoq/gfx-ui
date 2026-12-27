//! One projection owner serializes source replacement and incremental node edits.
use super::TreeNode;
use crate::devtools::widgets::tree_view::flatten::{
    FlatRow, append_flat_rows, node_by_path, rebuild_flat_rows,
};
use gfx_ui::{
    errors::FrameErrorReporter,
    var::{KeyedList, State, StateCell, WatchHandle, batch},
};
use rustc_hash::FxHashSet;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) type TreeSource<T> = Rc<RefCell<Option<State<Vec<TreeNode<T>>>>>>;
pub(super) type FlatRows = KeyedList<Rc<str>, FlatRow>;

#[derive(Default)]
struct NodeWatches {
    generation: Rc<()>,
    handles: Vec<WatchHandle>,
}

pub(super) struct TreeProjection<T: 'static> {
    pub items_source: TreeSource<T>,
    pub flat_rows: FlatRows,
    pub row_height: Rc<Cell<f32>>,
    pub highlighted: StateCell<Option<usize>>,
    pub errors: FrameErrorReporter,
    source_watch: RefCell<Option<WatchHandle>>,
    source_generation: RefCell<Option<Rc<()>>>,
    node_watches: RefCell<NodeWatches>,
    refreshing: Cell<bool>,
    pending_source: RefCell<Option<State<Vec<TreeNode<T>>>>>,
}

struct RefreshGuard<'a>(&'a Cell<bool>);
impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

enum ProjectionUpdate {
    Source,
    Node(Rc<str>, NodeEdit),
}

impl<T: 'static> TreeProjection<T> {
    pub fn new(errors: FrameErrorReporter, height: f32) -> Rc<Self> {
        Rc::new(Self {
            items_source: Rc::new(RefCell::new(None)),
            flat_rows: FlatRows::default(),
            row_height: Rc::new(Cell::new(height)),
            highlighted: StateCell::new(None),
            errors,
            source_watch: RefCell::new(None),
            source_generation: RefCell::new(Some(Rc::new(()))),
            node_watches: RefCell::new(NodeWatches::default()),
            refreshing: Cell::new(false),
            pending_source: RefCell::new(None),
        })
    }

    pub fn bind_source(self: &Rc<Self>, items: &State<Vec<TreeNode<T>>>) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.source_generation.borrow().is_some(),
            "removed virtual tree cannot bind a source"
        );
        validate_ids(items.get_ref().as_slice())?;
        let generation = Rc::new(());
        *self.source_generation.borrow_mut() = Some(generation.clone());
        self.items_source.replace(Some(items.clone()));
        let owner = Rc::downgrade(self);
        let watched_items = items.clone();
        let watch = items.watch(move || {
            let Some(owner) = owner.upgrade() else {
                return;
            };
            let current = owner
                .source_generation
                .borrow()
                .as_ref()
                .is_some_and(|current| Rc::ptr_eq(current, &generation));
            if current {
                owner.update(watched_items.clone(), ProjectionUpdate::Source);
            }
        });
        self.source_watch.replace(Some(watch));
        // Subscribe before publication: a row observer may replace the source immediately.
        self.update(items.clone(), ProjectionUpdate::Source);
        self.errors.check()?;
        Ok(())
    }

    pub fn retire(&self) {
        // Invalidate dispatch generations before detaching subscriptions. Retained widgets and
        // callbacks from an older notification snapshot must not resurrect a removed projection.
        self.source_generation.take();
        self.node_watches.replace(NodeWatches::default());
        self.source_watch.take();
        self.pending_source.take();
        self.items_source.take();
        self.errors.clear();
    }

    pub fn set_row_height(self: &Rc<Self>, height: f32) -> anyhow::Result<()> {
        content_extent(self.flat_rows.get_ref().len(), height)?;
        self.row_height.set(height);
        if self.errors.check().is_err() {
            let items = self.items_source.borrow().clone();
            if let Some(items) = items {
                self.update(items, ProjectionUpdate::Source);
            }
        }
        Ok(())
    }

    fn update(self: &Rc<Self>, mut items: State<Vec<TreeNode<T>>>, mut update: ProjectionUpdate) {
        if self.refreshing.replace(true) {
            self.pending_source.replace(Some(items));
            return;
        }
        let guard = RefreshGuard(&self.refreshing);
        let result = loop {
            let result = match update {
                ProjectionUpdate::Source => self.refresh_source(&items),
                ProjectionUpdate::Node(key, edit) => update_node(
                    &items,
                    self.row_height.get(),
                    &self.flat_rows,
                    &self.highlighted,
                    &key,
                    edit,
                ),
            };
            let pending = self.pending_source.take();
            if let Some(pending) = pending {
                items = pending;
                update = ProjectionUpdate::Source;
            } else {
                break result;
            }
        };
        if result.is_err() {
            // Retire stale paths, preserving the last accepted projection for explicit recovery.
            self.node_watches.replace(NodeWatches::default());
        }
        drop(guard);
        match result {
            Ok(()) => self.errors.clear(),
            Err(error) => self.errors.report(error),
        }
    }

    fn refresh_source(self: &Rc<Self>, items: &State<Vec<TreeNode<T>>>) -> anyhow::Result<()> {
        validate_ids(items.get_ref().as_slice())?;
        let previous_index = self.highlighted.get_val();
        let previous_rows = self.flat_rows.get_ref();
        let previous =
            previous_index.and_then(|index| previous_rows.get(index).map(|row| (index, row)));
        let previous_id = previous.map(|(_, row)| row.node_id.clone());
        let mut ancestor_ids = Vec::new();
        if let Some((index, previous)) = previous {
            let mut depth = previous.meta.depth;
            for row in previous_rows[..index].iter().rev() {
                if row.meta.depth < depth {
                    ancestor_ids.push(row.node_id.clone());
                    depth = row.meta.depth;
                }
            }
        }
        drop(previous_rows);
        let mut projection = Vec::new();
        rebuild_flat_rows(
            items.get_ref().as_slice(),
            self.row_height.get(),
            &mut projection,
        );
        content_extent(projection.len(), self.row_height.get())?;
        let next_highlight = if projection.is_empty() {
            None
        } else {
            previous_id
                .iter()
                .chain(ancestor_ids.iter())
                .find_map(|id| projection.iter().position(|row| &row.node_id == id))
                .or_else(|| previous_index.map(|index| index.min(projection.len() - 1)))
        };
        let mut watches = NodeWatches::default();
        install_node_watches(items.get_ref().as_slice(), items, self, &mut watches);
        // Retire callbacks' generation before publishing the new source. A callback already queued
        // by a reactive batch must never apply its old source/path to a newly bound tree.
        *self.node_watches.borrow_mut() = watches;
        batch(|| -> anyhow::Result<()> {
            let len = self.flat_rows.get_ref().len();
            self.flat_rows.splice(
                0..len,
                projection
                    .into_iter()
                    .map(|row| (Rc::from(row.node_id.as_str()), row)),
            )?;
            self.highlighted.set_if_changed(next_highlight);
            Ok(())
        })
    }
}

pub(super) fn content_extent(count: usize, height: f32) -> anyhow::Result<f32> {
    anyhow::ensure!(
        height.is_finite() && height >= 1.0,
        "virtual tree row height must be finite and at least one pixel"
    );
    let extent = count as f64 * f64::from(height);
    anyhow::ensure!(
        extent <= f64::from(f32::MAX),
        "virtual tree content extent exceeds f32 coordinates"
    );
    Ok(extent as f32)
}

pub(super) fn bound_node_state<T: 'static>(
    index: Option<usize>,
    flat_rows: &FlatRows,
    items_source: &TreeSource<T>,
) -> Option<(String, bool, StateCell<bool>)> {
    let path = flat_rows.get_ref().get(index?)?.path.clone();
    let items = items_source.borrow().clone()?;
    let items = items.get_ref();
    let node = node_by_path(items.as_slice(), &path)?;
    Some((node.id.clone(), node.is_branch(), node.expanded.clone()))
}

pub(super) fn validate_ids<T>(nodes: &[TreeNode<T>]) -> anyhow::Result<()> {
    fn visit<'a, T>(nodes: &'a [TreeNode<T>], ids: &mut FxHashSet<&'a str>) -> anyhow::Result<()> {
        for node in nodes {
            anyhow::ensure!(ids.insert(&node.id), "duplicate tree node ID: {}", node.id);
            visit(&node.children, ids)?;
        }
        Ok(())
    }
    visit(nodes, &mut FxHashSet::default())
}

#[derive(Clone, Copy)]
enum NodeEdit {
    Expansion,
    Guide,
}

fn update_node<T: 'static>(
    items: &State<Vec<TreeNode<T>>>,
    row_height: f32,
    rows: &FlatRows,
    highlighted: &StateCell<Option<usize>>,
    key: &Rc<str>,
    edit: NodeEdit,
) -> anyhow::Result<()> {
    let Some(index) = rows.index_of(key) else {
        return Ok(());
    };
    let visible = rows.get_ref();
    let parent = &visible[index];
    let source = items.get_ref();
    // A source replacement may be queued after this node callback in one reactive batch.
    let Some(node) =
        node_by_path(source.as_slice(), &parent.path).filter(|node| node.id == key.as_ref())
    else {
        return Ok(());
    };
    let end = index
        + 1
        + visible[index + 1..]
            .iter()
            .take_while(|row| row.meta.depth > parent.meta.depth)
            .count();
    let (changed_parent, replacement) = match edit {
        NodeEdit::Expansion => {
            if parent.meta.expanded == node.is_expanded() {
                return Ok(());
            }
            let mut changed_parent = parent.clone();
            changed_parent.meta.expanded = node.is_expanded();
            let mut descendants = Vec::new();
            if node.is_expanded() {
                let mut guides = parent.meta.guide_columns.clone();
                guides.push(node.show_guide.get_val() && node.is_branch());
                append_flat_rows(
                    &node.children,
                    &mut parent.path.clone(),
                    &mut guides,
                    row_height,
                    0.0,
                    &mut descendants,
                );
            }
            (changed_parent, descendants)
        }
        NodeEdit::Guide => {
            let depth = parent.meta.depth;
            let guide = node.show_guide.get_val() && node.is_branch();
            let patches = visible[index + 1..end]
                .iter()
                .filter(|row| row.meta.guide_columns[depth] != guide)
                .map(|row| {
                    let mut row = row.clone();
                    row.meta.guide_columns[depth] = guide;
                    gfx_ui::var::ListPatch::Update {
                        key: Rc::from(row.node_id.as_str()),
                        value: row,
                    }
                })
                .collect::<Vec<_>>();
            drop(visible);
            drop(source);
            rows.apply(patches)?;
            return Ok(());
        }
    };
    let old_highlight = highlighted.get_val();
    let next_count = visible.len() - (end - index - 1) + replacement.len();
    content_extent(next_count, row_height)?;
    let next_highlight = old_highlight.map(|active| {
        let active = active.min(visible.len() - 1);
        if active > index && active < end {
            index
        } else if active >= end {
            active - (end - index - 1) + replacement.len()
        } else {
            active
        }
        .min(next_count - 1)
    });
    drop(visible);
    drop(source);
    batch(|| -> anyhow::Result<()> {
        rows.replace(key.clone(), changed_parent)?;
        rows.splice(
            index + 1..end,
            replacement
                .into_iter()
                .map(|row| (Rc::from(row.node_id.as_str()), row)),
        )?;
        highlighted.set_if_changed(next_highlight);
        Ok(())
    })
}

fn install_node_watches<T: 'static>(
    nodes: &[TreeNode<T>],
    items: &State<Vec<TreeNode<T>>>,
    owner: &Rc<TreeProjection<T>>,
    watches: &mut NodeWatches,
) {
    for node in nodes {
        let key: Rc<str> = Rc::from(node.id.as_str());
        for (state, edit) in [
            (&node.expanded, NodeEdit::Expansion),
            (&node.show_guide, NodeEdit::Guide),
        ] {
            if matches!(edit, NodeEdit::Guide) && !node.is_branch() {
                continue;
            }
            let key = key.clone();
            let generation = watches.generation.clone();
            let source_generation = owner.source_generation.borrow().clone();
            let owner = Rc::downgrade(owner);
            let items = items.clone();
            watches.handles.push(state.watch(move |_| {
                let Some(owner) = owner.upgrade() else {
                    return;
                };
                let current = Rc::ptr_eq(&owner.node_watches.borrow().generation, &generation)
                    && owner
                        .source_generation
                        .borrow()
                        .as_ref()
                        .zip(source_generation.as_ref())
                        .is_some_and(|(current, watched)| Rc::ptr_eq(current, watched));
                if current {
                    owner.update(items.clone(), ProjectionUpdate::Node(key.clone(), edit));
                }
            }));
        }
        install_node_watches(&node.children, items, owner, watches);
    }
}
