//! Height invalidation follows source journals independently of pooled-row notifications.
//! In particular a sorted grid can notify its rows without invalidating every source height.

use std::{cell::RefCell, rc::Rc};

use fxhash::FxHashMap;
use gfx_ui::var::{ListChange, ListEdit, ListModel, RowToken, State, WatchHandle};

use super::extent::VirtualExtentIndex;

pub(super) type HeightSourceFactory = Rc<dyn Fn() -> HeightSource>;
type IndexMapping = Rc<dyn Fn(usize) -> Option<usize>>;

struct HeightProjection<'a> {
    order: &'a State<Vec<usize>>,
    positions: &'a State<Vec<usize>>,
}

#[derive(Default)]
struct Changes {
    reset: bool,
    reordered: bool,
    edits: Vec<ListEdit>,
}
impl Changes {
    fn append<T>(&mut self, change: &ListChange<T>) {
        self.reset |= change.is_reset();
        self.edits.extend_from_slice(change.edits());
    }
    fn structural(&self) -> bool {
        self.reset
            || self
                .edits
                .iter()
                .any(|edit| !matches!(edit, ListEdit::Update { .. }))
    }
    fn updates(&self) -> Vec<usize> {
        let mut indices: Vec<_> = self
            .edits
            .iter()
            .filter_map(|edit| match *edit {
                ListEdit::Update { index } => Some(index),
                _ => None,
            })
            .collect();
        indices.sort_unstable();
        indices.dedup();
        indices
    }
    fn follow(&self, index: usize) -> Option<usize> {
        self.edits
            .iter()
            .try_fold(index, |index, edit| edit.remap_index(index))
    }
}

struct CachedHeight {
    token: Option<RowToken>,
    source: usize,
    view: usize,
    height: f32,
}

pub(super) struct HeightSource {
    pending: Rc<RefCell<Changes>>,
    count: Rc<dyn Fn() -> usize>,
    token: Rc<dyn Fn(usize) -> Option<RowToken>>,
    source_at: IndexMapping,
    view_of: IndexMapping,
    item_local: bool,
    // Source order remains contiguous even when the view is sorted. Sort-only changes remap
    // cached heights directly, without hashing every row or invoking application resolvers.
    precomputed: Vec<CachedHeight>,
    measured: FxHashMap<usize, CachedHeight>,
    _watches: Vec<WatchHandle>,
}

impl HeightSource {
    pub(super) fn factory<T: 'static>(items: &ListModel<T>) -> HeightSourceFactory {
        let items = items.clone();
        Rc::new(move || Self::new(&items, None))
    }

    #[cfg(test)]
    pub(super) fn projected_factory<T: 'static>(
        items: &ListModel<T>,
        order: &State<Vec<usize>>,
        positions: &State<Vec<usize>>,
    ) -> HeightSourceFactory {
        let (items, order, positions) = (items.clone(), order.clone(), positions.clone());
        Rc::new(move || {
            Self::new(
                &items,
                Some(HeightProjection {
                    order: &order,
                    positions: &positions,
                }),
            )
        })
    }

    fn new<T: 'static>(items: &ListModel<T>, projection: Option<HeightProjection<'_>>) -> Self {
        let pending = Rc::new(RefCell::new(Changes {
            reset: true,
            ..Changes::default()
        }));
        let changes = pending.clone();
        let mut watches =
            vec![items.watch_changes(move |change| changes.borrow_mut().append(change))];
        let item_local = projection.is_some();
        let (source_at, view_of): (IndexMapping, IndexMapping) =
            if let Some(HeightProjection { order, positions }) = projection {
                let changes = pending.clone();
                // Positions only notify when the permutation changes. Ordinary content updates may
                // notify the view vector while preserving this exact inverse permutation.
                watches.push(positions.watch(move || changes.borrow_mut().reordered = true));
                let (order, positions) = (order.clone(), positions.clone());
                (
                    Rc::new(move |index| order.get_ref().get(index).copied()),
                    Rc::new(move |index| {
                        positions
                            .get_ref()
                            .get(index)
                            .copied()
                            .filter(|index| *index != usize::MAX)
                    }),
                )
            } else {
                (Rc::new(Some), Rc::new(Some))
            };
        let (source, tokens) = (items.clone(), items.clone());
        Self {
            pending,
            count: Rc::new(move || source.get_ref().len()),
            token: Rc::new(move |index| tokens.row_token(index)),
            source_at,
            view_of,
            item_local,
            precomputed: Vec::new(),
            measured: FxHashMap::default(),
            _watches: watches,
        }
    }

    fn entry(&self, source: usize, height: f32) -> anyhow::Result<CachedHeight> {
        Ok(CachedHeight {
            token: (self.token)(source),
            source,
            view: (self.view_of)(source)
                .ok_or_else(|| anyhow::anyhow!("missing height view for source row {source}"))?,
            height,
        })
    }

    fn reusable(&self, old: &CachedHeight, current: &CachedHeight) -> bool {
        match (&old.token, &current.token) {
            (Some(old_token), Some(token)) if self.item_local => old_token == token,
            (Some(old_token), Some(token)) => {
                old_token == token && old.source == current.source && old.view == current.view
            }
            _ => false,
        }
    }

    pub(super) fn sync_precomputed(
        &mut self,
        extents: &VirtualExtentIndex,
        count: usize,
        resolve: &dyn Fn(usize) -> anyhow::Result<f32>,
        invalidate: bool,
    ) -> anyhow::Result<bool> {
        let changes = std::mem::take(&mut *self.pending.borrow_mut());
        let result = self.update_precomputed(extents, count, resolve, invalidate, &changes);
        self.finish_changes(changes, result.is_err());
        result
    }

    fn finish_changes(&self, mut changes: Changes, failed: bool) {
        let mut pending = self.pending.borrow_mut();
        // Resolution and index validation commit together. Retry from live identities after an
        // error, and retain any newly raised invalidation rather than clearing it on completion.
        pending.reset |= failed;
        if pending.edits.is_empty() {
            changes.edits.clear();
            std::mem::swap(&mut pending.edits, &mut changes.edits);
        }
    }

    fn update_precomputed(
        &mut self,
        extents: &VirtualExtentIndex,
        count: usize,
        resolve: &dyn Fn(usize) -> anyhow::Result<f32>,
        invalidate: bool,
        changes: &Changes,
    ) -> anyhow::Result<bool> {
        let source_count = (self.count)();
        let reconcile = invalidate
            || changes.structural()
            || self.precomputed.len() != source_count
            || (changes.reordered && !self.item_local);
        if reconcile {
            let old: FxHashMap<_, _> = if invalidate {
                FxHashMap::default()
            } else {
                self.precomputed
                    .iter()
                    .filter_map(|entry| entry.token.as_ref().map(|token| (token.identity(), entry)))
                    .collect()
            };
            let mut entries = Vec::with_capacity(source_count);
            for source in 0..source_count {
                let mut entry = self.entry(source, 0.0)?;
                entry.height = entry
                    .token
                    .as_ref()
                    .and_then(|token| old.get(&token.identity()))
                    .filter(|old| self.reusable(old, &entry))
                    .map_or_else(|| resolve(entry.view), |old| Ok(old.height))?;
                entries.push(entry);
            }
            self.rebuild(extents, count, &entries)?;
            self.precomputed = entries;
            return Ok(true);
        }
        let mut entries = Vec::new();
        for source in changes.updates() {
            let mut entry = self.entry(source, 0.0)?;
            entry.height = resolve(entry.view)?;
            entries.push(entry);
        }
        let changed = if changes.reordered {
            // Stage updates so a failed rebuild leaves both index and metadata authoritative.
            let updates: FxHashMap<_, _> = entries
                .iter()
                .map(|entry| (entry.source, entry.height))
                .collect();
            extents.rebuild_precomputed(count, |view| {
                let source = (self.source_at)(view).ok_or_else(|| {
                    anyhow::anyhow!("missing source identity for view row {view}")
                })?;
                updates
                    .get(&source)
                    .copied()
                    .or_else(|| self.precomputed.get(source).map(|entry| entry.height))
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "missing cached height for source row {source} at view row {view}"
                        )
                    })
            })?;
            true
        } else {
            extents.update_precomputed(
                &entries
                    .iter()
                    .map(|entry| (entry.view, entry.height))
                    .collect::<Vec<_>>(),
            )?
        };
        for entry in entries {
            let source = entry.source;
            self.precomputed[source] = entry;
        }
        Ok(changed)
    }

    fn rebuild(
        &self,
        extents: &VirtualExtentIndex,
        count: usize,
        entries: &[CachedHeight],
    ) -> anyhow::Result<()> {
        extents.rebuild_precomputed(count, |view| {
            let source = (self.source_at)(view)
                .ok_or_else(|| anyhow::anyhow!("missing source identity for view row {view}"))?;
            entries
                .get(source)
                .map(|entry| entry.height)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "missing cached height for source row {source} at view row {view}"
                    )
                })
        })
    }

    pub(super) fn sync_measured(
        &mut self,
        extents: &VirtualExtentIndex,
        count: usize,
        estimate: f32,
        invalidate: bool,
    ) -> anyhow::Result<bool> {
        let changes = std::mem::take(&mut *self.pending.borrow_mut());
        let result = self.update_measured(extents, count, estimate, invalidate, &changes);
        self.finish_changes(changes, result.is_err());
        result
    }

    fn update_measured(
        &mut self,
        extents: &VirtualExtentIndex,
        count: usize,
        estimate: f32,
        invalidate: bool,
        changes: &Changes,
    ) -> anyhow::Result<bool> {
        if invalidate
            || self.measured.is_empty() && (changes.structural() || extents.count() != count)
        {
            extents.reset_measured(count, estimate)?;
            self.measured.clear();
            return Ok(true);
        }
        if changes.structural() || changes.reordered || extents.count() != count {
            let identities: FxHashMap<_, _> =
                if changes.reset && self.measured.values().any(|entry| entry.token.is_some()) {
                    (0..(self.count)())
                        .filter_map(|source| {
                            (self.token)(source).map(|token| (token.identity(), source))
                        })
                        .collect()
                } else {
                    FxHashMap::default()
                };
            let mut retained = FxHashMap::default();
            for old in self.measured.values() {
                let source = if changes.reset {
                    old.token
                        .as_ref()
                        .and_then(|token| identities.get(&token.identity()).copied())
                } else {
                    changes.follow(old.source)
                };
                let Some(source) = source.filter(|source| *source < (self.count)()) else {
                    continue;
                };
                let entry = self.entry(source, old.height)?;
                if self.reusable(old, &entry) {
                    retained.insert(source, entry);
                }
            }
            let measurements: Vec<_> = retained
                .values()
                .map(|entry| (entry.view, entry.height))
                .collect();
            extents.replace_measurements(count, estimate, &measurements)?;
            self.measured = retained;
            return Ok(true);
        }
        let indices = changes.updates();
        let measurements: Vec<_> = indices
            .iter()
            .filter_map(|&source| (self.view_of)(source).map(|view| (view, estimate)))
            .collect();
        let changed = extents.apply_measurements(&measurements)?;
        for source in indices {
            self.measured.remove(&source);
        }
        Ok(changed)
    }

    pub(super) fn clear_measurements(&mut self) {
        self.measured.clear();
    }

    pub(super) fn record_measurements(
        &mut self,
        extents: &VirtualExtentIndex,
        measurements: &[(usize, f32)],
        estimate: f32,
    ) -> anyhow::Result<()> {
        for &(view, _) in measurements {
            let source = (self.source_at)(view)
                .ok_or_else(|| anyhow::anyhow!("missing measured source row {view}"))?;
            let (_, height) = extents
                .item(view)
                .ok_or_else(|| anyhow::anyhow!("missing measured height {view}"))?;
            if height == estimate {
                self.measured.remove(&source);
            } else {
                self.measured.insert(source, self.entry(source, height)?);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
