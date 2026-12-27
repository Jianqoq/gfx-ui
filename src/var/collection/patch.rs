use super::*;

impl<K: Clone + Eq + Hash + 'static, T: 'static> KeyedList<K, T> {
    pub fn apply(
        &self,
        patches: impl IntoIterator<Item = ListPatch<K, T>>,
    ) -> Result<bool, ListError> {
        let patches: Vec<_> = patches.into_iter().collect();
        if patches.is_empty() {
            return Ok(false);
        }
        self.validate(&patches)?;
        if patches.iter().all(
            |patch| matches!(patch, ListPatch::Move { key, to } if self.index_of(key) == Some(*to)),
        ) {
            return Ok(false);
        }
        let revision = self
            .journal
            .borrow()
            .change
            .to
            .checked_add(1)
            .ok_or(ListError::VersionExhausted)?;
        let inserted = patches
            .iter()
            .filter(|p| matches!(p, ListPatch::Insert { .. }))
            .count() as u64;
        self.journal
            .borrow()
            .next_identity
            .checked_add(inserted)
            .ok_or(ListError::VersionExhausted)?;
        // No user callbacks run while any model/index/journal is mutably borrowed. Retire the
        // previous journal outside those borrows too: dropping a row may itself release watches.
        let retired = self.items.update(|items| {
            let mut keys = self.keys.borrow_mut();
            let mut journal = self.journal.borrow_mut();
            let mut change = ListChange {
                from: journal.change.to,
                to: revision,
                reset: false,
                edits: Vec::with_capacity(patches.len()),
                previous: Vec::new(),
                segments: Vec::new(),
            };
            for patch in patches {
                match patch {
                    ListPatch::Update { key, value } => {
                        let index = keys.positions[&key];
                        change
                            .previous
                            .push((index, std::mem::replace(&mut items[index], value)));
                        journal.tokens[index].revision = revision;
                        change.edits.push(ListEdit::Update { index });
                    }
                    ListPatch::Insert { index, key, value } => {
                        keys.order.insert(index, key);
                        items.insert(index, value);
                        let identity = journal.next_identity;
                        journal.next_identity += 1;
                        journal
                            .tokens
                            .insert(index, RowStamp { identity, revision });
                        change.edits.push(ListEdit::Insert { index });
                        rebuild_positions(&mut keys);
                    }
                    ListPatch::Remove { key } => {
                        let index = keys.positions[&key];
                        keys.order.remove(index);
                        change.previous.push((index, items.remove(index)));
                        journal.tokens.remove(index);
                        change.edits.push(ListEdit::Remove { index });
                        rebuild_positions(&mut keys);
                    }
                    ListPatch::Move { key, to } => {
                        let from = keys.positions[&key];
                        if from != to {
                            let key = keys.order.remove(from);
                            keys.order.insert(to, key);
                            let value = items.remove(from);
                            items.insert(to, value);
                            let token = journal.tokens.remove(from);
                            journal.tokens.insert(to, token);
                            change.edits.push(ListEdit::Move { from, to });
                            rebuild_positions(&mut keys);
                        }
                    }
                }
            }
            journal.publish(change)
        });
        drop(retired);
        Ok(true)
    }

    fn validate(&self, patches: &[ListPatch<K, T>]) -> Result<(), ListError> {
        let keys = self.keys.borrow();
        if patches
            .iter()
            .all(|p| matches!(p, ListPatch::Update { .. }))
        {
            return if patches.iter().all(
                |p| matches!(p, ListPatch::Update { key, .. } if keys.positions.contains_key(key)),
            ) {
                Ok(())
            } else {
                Err(ListError::MissingKey)
            };
        }
        let mut order = keys.order.clone();
        let mut positions = keys.positions.clone();
        drop(keys);
        for patch in patches {
            match patch {
                ListPatch::Update { key, .. } => {
                    positions.get(key).ok_or(ListError::MissingKey)?;
                }
                ListPatch::Insert { index, key, .. } => {
                    if positions.contains_key(key) {
                        return Err(ListError::DuplicateKey);
                    }
                    if *index > order.len() {
                        return Err(ListError::IndexOutOfBounds);
                    }
                    order.insert(*index, key.clone());
                }
                ListPatch::Remove { key } => {
                    let index = *positions.get(key).ok_or(ListError::MissingKey)?;
                    order.remove(index);
                }
                ListPatch::Move { key, to } => {
                    let from = *positions.get(key).ok_or(ListError::MissingKey)?;
                    if *to >= order.len() {
                        return Err(ListError::IndexOutOfBounds);
                    }
                    let key = order.remove(from);
                    order.insert(*to, key);
                }
            }
            if !matches!(patch, ListPatch::Update { .. }) {
                positions.clear();
                positions.extend(order.iter().cloned().enumerate().map(|(i, key)| (key, i)));
            }
        }
        Ok(())
    }
}
fn rebuild_positions<K: Clone + Eq + Hash>(keys: &mut Keys<K>) {
    keys.positions.clear();
    keys.positions.extend(
        keys.order
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, key)| (key, i)),
    );
}
