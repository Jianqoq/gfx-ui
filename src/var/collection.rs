//! Keyed, contiguous collection state. Sparse replacements publish one precise journal rather
//! than pretending that every row changed. Structural edits preserve stable row identities.

use super::{State, WatchHandle};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use std::{
    cell::{Cell, Ref, RefCell},
    collections::VecDeque,
    fmt,
    hash::Hash,
    rc::{Rc, Weak},
};

mod journal;
mod patch;
mod splice;
#[cfg(test)]
mod tests;

/// One row's stable identity and last content revision, independent of its current index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowStamp {
    identity: u64,
    revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowToken {
    stamp: RowStamp,
    projection: SmallVec<usize, 2>,
}
impl RowToken {
    /// Stable within the source collection, including across index moves.
    pub fn identity(&self) -> u64 {
        self.stamp.identity
    }
}

/// An ordered mutation. Indices refer to the collection immediately before each edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEdit {
    Update { index: usize },
    Insert { index: usize },
    Remove { index: usize },
    Move { from: usize, to: usize },
}

impl ListEdit {
    /// Follow an existing row through this sequential edit. A removed row has no next index.
    pub fn remap_index(self, index: usize) -> Option<usize> {
        Some(match self {
            Self::Insert { index: at } if index >= at => index + 1,
            Self::Remove { index: at } if index == at => return None,
            Self::Remove { index: at } if index > at => index - 1,
            Self::Move { from, to } if index == from => to,
            Self::Move { from, to } if from < to && index > from && index <= to => index - 1,
            Self::Move { from, to } if from > to && index >= to && index < from => index + 1,
            _ => index,
        })
    }
}

/// One committed batch. A reset means that the observer missed a contiguous journal.
pub struct ListChange<T> {
    from: u64,
    to: u64,
    reset: bool,
    edits: Vec<ListEdit>,
    previous: Vec<(usize, T)>,
    segments: Vec<Rc<ListChange<T>>>,
}

impl<T> ListChange<T> {
    pub fn is_reset(&self) -> bool {
        self.reset
    }
    pub fn edits(&self) -> &[ListEdit] {
        &self.edits
    }
    pub fn is_structural(&self) -> bool {
        self.reset
            || self
                .edits
                .iter()
                .any(|edit| !matches!(edit, ListEdit::Update { .. }))
    }
    /// Previous values are available for update-only batches, allowing exact sort-key comparison.
    pub fn updates(&self) -> impl Iterator<Item = (usize, &T)> {
        self.previous
            .iter()
            .chain(
                self.segments
                    .iter()
                    .flat_map(|segment| segment.previous.iter()),
            )
            .map(|(index, item)| (*index, item))
    }
    pub fn remap_index(&self, index: usize) -> Option<usize> {
        self.follow_index(index).0
    }
    /// Follow an old row and report whether its content was replaced or it was removed.
    pub fn follow_index(&self, mut index: usize) -> (Option<usize>, bool) {
        let mut changed = self.reset;
        for edit in &self.edits {
            changed |= matches!(*edit, ListEdit::Update { index: at } if at == index);
            let Some(next) = edit.remap_index(index) else {
                return (None, true);
            };
            index = next;
        }
        (Some(index), changed)
    }
    fn reset() -> Self {
        Self {
            from: 0,
            to: 0,
            reset: true,
            edits: Vec::new(),
            previous: Vec::new(),
            segments: Vec::new(),
        }
    }
}

/// A transaction is rejected before mutation when keys or indices are invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    DuplicateKey,
    MissingKey,
    IndexOutOfBounds,
    VersionExhausted,
}
impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DuplicateKey => "duplicate collection key",
            Self::MissingKey => "collection key does not exist",
            Self::IndexOutOfBounds => "collection index is out of bounds",
            Self::VersionExhausted => "collection identity or revision exhausted",
        })
    }
}
impl std::error::Error for ListError {}

struct Journal<T> {
    tokens: Vec<RowStamp>,
    next_identity: u64,
    change: Rc<ListChange<T>>,
    history: VecDeque<Rc<ListChange<T>>>,
    observers: Vec<Weak<Cell<u64>>>,
}

pub use model::ListModel;
mod model;

struct Keys<K> {
    order: Vec<K>,
    positions: FxHashMap<K, usize>,
}
/// Application-owned rows with stable, unique keys and contiguous CPU-friendly item storage.
/// `apply` validates a complete batch before publishing one notification. Updating k rows does
/// not clone the collection or rebuild the key index; structural edits update the ordered index.
pub struct KeyedList<K, T> {
    items: State<Vec<T>>,
    keys: Rc<RefCell<Keys<K>>>,
    journal: Rc<RefCell<Journal<T>>>,
}
impl<K, T> Clone for KeyedList<K, T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            keys: self.keys.clone(),
            journal: self.journal.clone(),
        }
    }
}
impl<K, T> Default for KeyedList<K, T> {
    fn default() -> Self {
        Self::from_parts(
            Keys {
                order: Vec::new(),
                positions: FxHashMap::default(),
            },
            Vec::new(),
            Vec::new(),
        )
    }
}
impl<K, T> KeyedList<K, T> {
    fn from_parts(keys: Keys<K>, values: Vec<T>, tokens: Vec<RowStamp>) -> Self {
        let next_identity = tokens.len() as u64;
        Self {
            items: State::new(values),
            keys: Rc::new(RefCell::new(keys)),
            journal: Rc::new(RefCell::new(Journal {
                tokens,
                next_identity,
                change: Rc::new(ListChange::reset()),
                history: VecDeque::new(),
                observers: Vec::new(),
            })),
        }
    }
}
impl<K: Clone + Eq + Hash + 'static, T: 'static> KeyedList<K, T> {
    pub fn new(rows: impl IntoIterator<Item = (K, T)>) -> Result<Self, ListError> {
        let (mut order, mut values, mut positions, mut tokens) =
            (Vec::new(), Vec::new(), FxHashMap::default(), Vec::new());
        for (key, item) in rows {
            if positions.insert(key.clone(), order.len()).is_some() {
                return Err(ListError::DuplicateKey);
            }
            tokens.push(RowStamp {
                identity: order.len() as u64,
                revision: 0,
            });
            order.push(key);
            values.push(item);
        }
        Ok(Self::from_parts(Keys { order, positions }, values, tokens))
    }

    pub fn get_ref(&self) -> Ref<'_, Vec<T>> {
        self.items.get_ref()
    }
    pub fn index_of(&self, key: &K) -> Option<usize> {
        self.keys.borrow().positions.get(key).copied()
    }
    pub fn key_at(&self, index: usize) -> Option<K> {
        self.keys.borrow().order.get(index).cloned()
    }
    pub fn model(&self) -> ListModel<T> {
        let journal = self.journal.clone();
        let source = self.clone();
        ListModel {
            items: self.items.clone(),
            journal: Some(self.journal.clone()),
            tokens: Some(Rc::new(move |index| {
                journal
                    .borrow()
                    .tokens
                    .get(index)
                    .copied()
                    .map(|stamp| RowToken {
                        stamp,
                        projection: SmallVec::new(),
                    })
            })),
            move_item: Rc::new(move |from, to| {
                let key = source.key_at(from).ok_or(ListError::IndexOutOfBounds)?;
                source.apply([ListPatch::Move { key, to }])
            }),
        }
    }
    pub fn replace(&self, key: K, value: T) -> Result<(), ListError> {
        self.apply([ListPatch::Update { key, value }]).map(|_| ())
    }
}
impl<K: Clone + Eq + Hash + 'static, T: 'static> From<&KeyedList<K, T>> for ListModel<T> {
    fn from(source: &KeyedList<K, T>) -> Self {
        source.model()
    }
}

/// Indices are evaluated sequentially. A move destination is the final index after removal.
pub enum ListPatch<K, T> {
    Update { key: K, value: T },
    Insert { index: usize, key: K, value: T },
    Remove { key: K },
    Move { key: K, to: usize },
}
