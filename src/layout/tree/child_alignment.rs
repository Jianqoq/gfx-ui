//! Owner-scoped alignment declarations layered over live authored widget styles.
use super::*;
use taffy::AlignSelf;
#[derive(Default)]
pub(super) struct Rules {
    owners: FxHashMap<ElementId, Vec<ElementId>>,
    targets: FxHashMap<ElementId, Entry>,
    topology_dirty: bool,
}
struct Entry {
    authored: Option<AlignSelf>,
    declarations: Vec<(ElementId, Option<AlignSelf>)>,
}
impl Entry {
    fn effective(&self) -> Option<AlignSelf> {
        self.declarations.last().map_or(self.authored, |d| d.1)
    }
}
impl Rules {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.owners.is_empty() && self.targets.is_empty()
    }

    pub(super) fn topology_changed(&mut self) {
        self.topology_dirty |= !self.targets.is_empty();
    }
    pub(super) fn project(&mut self, id: ElementId, style: &mut taffy::Style) {
        if let Some(entry) = self.targets.get_mut(&id) {
            // Always retain the newest declaration, including changes made while masked.
            entry.authored = style.align_self;
            style.align_self = entry.effective();
        }
    }
}
impl LayoutTree {
    /// Replace one ancestor's descendant alignment declarations without rebinding widget properties.
    ///
    /// The last installed owner wins; updating an owner preserves its precedence. Clearing it
    /// reveals previous owners or the latest authored value. All targets are validated atomically.
    pub fn set_owned_child_alignments(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, Option<AlignSelf>)>,
    ) -> anyhow::Result<bool> {
        self.ensure_candidate_node(owner)?;
        self.node(owner)?;
        let mut next = FxHashMap::default();
        for (target, value) in declarations {
            self.ensure_candidate_node(target)?;
            anyhow::ensure!(
                target != owner
                    && self
                        .node(target)?
                        .ancestors()
                        .skip(1)
                        .any(|a| a.id() == owner),
                "alignment target must be a live descendant of its owner"
            );
            anyhow::ensure!(
                next.insert(target, value).is_none(),
                "alignment target must not be declared twice"
            );
        }
        self.reconcile_child_alignments()?;
        if self
            .child_alignments
            .owners
            .get(&owner)
            .map_or(next.is_empty(), |old| {
                old.len() == next.len()
                    && old.iter().all(|id| {
                        self.child_alignments.targets[id]
                            .declarations
                            .iter()
                            .any(|d| d.0 == owner && next.get(id) == Some(&d.1))
                    })
            })
        {
            return Ok(false);
        }
        let old = self
            .child_alignments
            .owners
            .remove(&owner)
            .unwrap_or_default();
        let mut changed = false;
        for target in old {
            if !next.contains_key(&target) {
                changed |= self.remove_alignment_declaration(owner, target)?;
            }
        }
        let targets: Vec<_> = next.keys().copied().collect();
        for (target, value) in next {
            let authored = self.node(target)?.style().align_self;
            let effective = {
                let entry = self
                    .child_alignments
                    .targets
                    .entry(target)
                    .or_insert_with(|| Entry {
                        authored,
                        declarations: Vec::new(),
                    });
                if let Some(existing) = entry.declarations.iter_mut().find(|d| d.0 == owner) {
                    existing.1 = value;
                } else {
                    entry.declarations.push((owner, value));
                }
                entry.effective()
            };
            changed |= self.set_effective_alignment(target, effective)?;
        }
        if !targets.is_empty() {
            self.child_alignments.owners.insert(owner, targets);
        }
        Ok(changed)
    }
    /// Clone the authored style for manual edits. `node().style()` reports committed/computed style.
    pub fn authored_taffy_style(&self, id: ElementId) -> anyhow::Result<taffy::Style> {
        let mut style = self.node(id)?.style().clone();
        if let Some(entry) = self.child_alignments.targets.get(&id) {
            style.align_self = entry.authored;
        }
        Ok(style)
    }
    fn set_effective_alignment(
        &mut self,
        target: ElementId,
        value: Option<AlignSelf>,
    ) -> anyhow::Result<bool> {
        let current = self.node(target)?.style();
        if current.align_self == value {
            return Ok(false);
        }
        let mut style = current.clone();
        style.align_self = value;
        self.tree.set_style(target.0, style)?;
        Ok(true)
    }
    fn remove_alignment_declaration(
        &mut self,
        owner: ElementId,
        target: ElementId,
    ) -> anyhow::Result<bool> {
        let Some(entry) = self.child_alignments.targets.get_mut(&target) else {
            return Ok(false);
        };
        entry.declarations.retain(|d| d.0 != owner);
        let effective = entry.effective();
        if entry.declarations.is_empty() {
            self.child_alignments.targets.remove(&target);
        }
        self.set_effective_alignment(target, effective)
    }
    pub(super) fn remove_alignment_node(&mut self, id: ElementId) -> anyhow::Result<()> {
        if let Some(targets) = self.child_alignments.owners.remove(&id) {
            for target in targets {
                self.remove_alignment_declaration(id, target)?;
            }
        }
        if let Some(entry) = self.child_alignments.targets.remove(&id) {
            for (owner, _) in entry.declarations {
                if let Some(targets) = self.child_alignments.owners.get_mut(&owner) {
                    targets.retain(|t| *t != id);
                    if targets.is_empty() {
                        self.child_alignments.owners.remove(&owner);
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn reconcile_child_alignments(&mut self) -> anyhow::Result<()> {
        if !std::mem::take(&mut self.child_alignments.topology_dirty) {
            return Ok(());
        }
        let mut invalid = Vec::new();
        let mut deferred = false;
        for (&target, entry) in &self.child_alignments.targets {
            // Construction may measure a candidate, but must not publish pending
            // changes to unrelated committed widgets. Reconcile those after the transaction.
            if self
                .candidate
                .as_ref()
                .is_some_and(|c| !c.owned.contains(&target))
            {
                deferred = true;
                continue;
            }
            for &(owner, _) in &entry.declarations {
                let valid = self
                    .node(target)
                    .is_ok_and(|n| n.ancestors().skip(1).any(|a| a.id() == owner));
                if !valid {
                    invalid.push((owner, target));
                }
            }
        }
        self.child_alignments.topology_dirty = deferred;
        for (owner, target) in invalid {
            self.remove_alignment_declaration(owner, target)?;
            if let Some(targets) = self.child_alignments.owners.get_mut(&owner) {
                targets.retain(|t| *t != target);
                if targets.is_empty() {
                    self.child_alignments.owners.remove(&owner);
                }
            }
        }
        Ok(())
    }
}
