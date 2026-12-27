use super::*;

pub(super) type Tokens = Rc<dyn Fn(usize) -> Option<RowToken>>;
pub(super) type MoveItem = Rc<dyn Fn(usize, usize) -> Result<bool, ListError>>;

/// Read-only reactive collection source accepted by lists and grids. Ordinary `State<Vec<T>>`
/// retains full-invalidation semantics; `KeyedList` additionally supplies precise row revisions.
pub struct ListModel<T> {
    pub(super) items: State<Vec<T>>,
    pub(super) journal: Option<Rc<RefCell<Journal<T>>>>,
    pub(super) tokens: Option<Tokens>,
    pub(super) move_item: MoveItem,
}
impl<T> Clone for ListModel<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            journal: self.journal.clone(),
            tokens: self.tokens.clone(),
            move_item: self.move_item.clone(),
        }
    }
}
impl<T: 'static> ListModel<T> {
    pub fn get_ref(&self) -> Ref<'_, Vec<T>> {
        self.items.get_ref()
    }
    pub fn watch(&self, callback: impl Fn() + 'static) -> WatchHandle {
        self.items.watch(callback)
    }
    pub fn has_stable_keys(&self) -> bool {
        self.tokens.is_some()
    }
    pub fn row_token(&self, index: usize) -> Option<RowToken> {
        self.tokens.as_ref().and_then(|tokens| tokens(index))
    }
    pub fn watch_changes(&self, callback: impl Fn(&ListChange<T>) + 'static) -> WatchHandle {
        let Some(journal) = &self.journal else {
            return self.items.watch(move || callback(&ListChange::reset()));
        };
        let observed = Rc::new(Cell::new(journal.borrow().change.to));
        journal
            .borrow_mut()
            .observers
            .push(Rc::downgrade(&observed));
        let journal = journal.clone();
        self.items.watch(move || {
            let change = {
                let journal = journal.borrow();
                let previous = observed.get();
                let current = journal.change.to;
                if previous == current {
                    return;
                }
                let segments: Vec<_> = journal
                    .history
                    .iter()
                    .filter(|change| change.to > previous)
                    .cloned()
                    .collect();
                if segments.len() == 1 && segments[0].from == previous {
                    segments[0].clone()
                } else if segments
                    .first()
                    .is_some_and(|change| change.from == previous)
                {
                    let edits = segments
                        .iter()
                        .flat_map(|segment| segment.edits.iter().copied())
                        .collect();
                    Rc::new(ListChange {
                        from: previous,
                        to: current,
                        reset: false,
                        edits,
                        previous: Vec::new(),
                        segments,
                    })
                } else {
                    Rc::new(ListChange::reset())
                }
            };
            observed.set(journal.borrow().change.to);
            callback(&change);
        })
    }

    /// Project stable row revisions through a reactive ordering without duplicating item storage.
    pub fn project(&self, order: &State<Vec<usize>>) -> ListModel<usize> {
        let mut model = ListModel::from(order);
        if self.has_stable_keys() {
            let source = self.clone();
            let order = order.clone();
            model.tokens = Some(Rc::new(move |index| {
                let source_index = *order.get_ref().get(index)?;
                let mut token = source.row_token(source_index)?;
                // A stable key can keep its view position while its source index changes. That
                // index is binder input too. Preserve the complete chain for nested projections.
                token.projection.push(source_index);
                Some(token)
            }));
        }
        model
    }
    /// Move a row to its final index. Keyed sources keep their identity and publish a move journal.
    pub fn move_item(&self, from: usize, to: usize) -> Result<bool, ListError> {
        (self.move_item)(from, to)
    }
}
impl<T: 'static> From<&State<Vec<T>>> for ListModel<T> {
    fn from(items: &State<Vec<T>>) -> Self {
        let source = items.clone();
        Self {
            items: items.clone(),
            journal: None,
            tokens: None,
            move_item: Rc::new(move |from, to| {
                let len = source.get_ref().len();
                if from >= len || to >= len {
                    return Err(ListError::IndexOutOfBounds);
                }
                if from == to {
                    return Ok(false);
                }
                source.update(|items| {
                    let item = items.remove(from);
                    items.insert(to, item);
                });
                Ok(true)
            }),
        }
    }
}
impl<T> From<&ListModel<T>> for ListModel<T> {
    fn from(model: &ListModel<T>) -> Self {
        model.clone()
    }
}
