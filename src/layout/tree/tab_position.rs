//! One live sequential-navigation position in the authored layout order.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabPosition {
    At(ElementId),
    Between { parent: ElementId, offset: usize },
}
impl TabPosition {
    pub(crate) fn container(self) -> ElementId {
        match self {
            Self::At(id) | Self::Between { parent: id, .. } => id,
        }
    }
}

pub(crate) type TabPositionHandle = Rc<Cell<Option<TabPosition>>>;

pub(super) struct TabPositionUpdate {
    handle: TabPositionHandle,
    position: Option<TabPosition>,
}
impl TabPositionUpdate {
    pub(super) fn publish(self) {
        self.handle.set(self.position);
    }
}

#[derive(Clone, Copy)]
enum PointInChildren {
    Within(usize),
    Gap(usize),
}

/// Offset updates replay the dynamic batch's authored operations. Comparing the final order
/// alone cannot tell whether it was the focused child or its neighbor that moved.
pub(crate) struct TabOrderEdit {
    handle: TabPositionHandle,
    original: TabPosition,
    parent: ElementId,
    point: PointInChildren,
}
impl TabOrderEdit {
    pub(crate) fn insert(&mut self, index: usize) {
        match &mut self.point {
            PointInChildren::Within(child) if index <= *child => *child += 1,
            PointInChildren::Gap(offset) if index < *offset => *offset += 1,
            _ => {}
        }
    }

    pub(crate) fn remove(&mut self, index: usize, count: usize) {
        self.point = match self.point {
            PointInChildren::Within(child) if (index..index + count).contains(&child) => {
                PointInChildren::Gap(index)
            }
            PointInChildren::Within(child) => {
                PointInChildren::Within(child - child.saturating_sub(index).min(count))
            }
            PointInChildren::Gap(offset) => {
                PointInChildren::Gap(offset - offset.saturating_sub(index).min(count))
            }
        };
    }

    /// Publish only after the candidate layout commits and before retired widgets are dropped.
    pub(crate) fn publish(self) {
        let position = match self.point {
            PointInChildren::Within(_) => self.original,
            PointInChildren::Gap(offset) => TabPosition::Between {
                parent: self.parent,
                offset,
            },
        };
        self.handle.set(Some(position));
    }
}

impl LayoutTree {
    pub(crate) fn track_tab_position(&self, handle: &TabPositionHandle) {
        *self.tab_position.borrow_mut() = Rc::downgrade(handle);
    }

    fn tab_position(&self) -> Option<(TabPositionHandle, TabPosition)> {
        let handle = self.tab_position.borrow().upgrade()?;
        let position = handle.get()?;
        Some((handle, position))
    }

    pub(crate) fn tab_order_edit(
        &self,
        parent: ElementId,
        children: &[ElementId],
    ) -> Option<TabOrderEdit> {
        let (handle, original) = self.tab_position()?;
        let point = match original {
            TabPosition::Between {
                parent: owner,
                offset,
            } if owner == parent => PointInChildren::Gap(offset),
            other => {
                let child = self.child_containing(parent, other.container())?;
                PointInChildren::Within(children.iter().position(|&id| id == child)?)
            }
        };
        Some(TabOrderEdit {
            handle,
            original,
            parent,
            point,
        })
    }

    fn child_containing(&self, parent: ElementId, descendant: ElementId) -> Option<ElementId> {
        let node = self.node(descendant).ok()?;
        let mut child = node.id();
        for ancestor in node.ancestors().skip(1) {
            if ancestor.id() == parent {
                return Some(child);
            }
            child = ancestor.id();
        }
        None
    }

    pub(super) fn tab_position_after_detach(&self, id: ElementId) -> Option<TabPositionUpdate> {
        let (handle, position) = self.tab_position()?;
        let node = self.node(id).ok()?;
        let container = position.container();
        if container == id || self.child_containing(id, container).is_some() {
            let position = node.parent().and_then(|parent| {
                parent
                    .child_ids()
                    .position(|child| child == id)
                    .map(|offset| TabPosition::Between {
                        parent: parent.id(),
                        offset,
                    })
            });
            return Some(TabPositionUpdate { handle, position });
        }

        let TabPosition::Between { parent, offset } = position else {
            return None;
        };
        let owner = node.parent().filter(|owner| owner.id() == parent)?;
        owner
            .child_ids()
            .take(offset)
            .any(|child| child == id)
            .then_some(TabPositionUpdate {
                handle,
                position: Some(TabPosition::Between {
                    parent,
                    offset: offset.saturating_sub(1),
                }),
            })
    }

    pub(super) fn tab_position_after_children(
        &self,
        parent: ElementId,
        children: &[ElementId],
    ) -> Option<TabPositionUpdate> {
        let (handle, original) = self.tab_position()?;
        let mut position = original;
        if let Some(moved) = self
            .node(position.container())
            .ok()?
            .ancestors()
            .take_while(|node| node.id() != parent)
            .filter(|node| {
                node.parent().is_some_and(|old| old.id() != parent) && children.contains(&node.id())
            })
            .last()
        {
            let old = moved.parent()?;
            let offset = old.child_ids().position(|id| id == moved.id())?;
            position = TabPosition::Between {
                parent: old.id(),
                offset,
            };
        } else if let Some(child) = self.child_containing(parent, position.container())
            && !children.contains(&child)
        {
            let offset = self
                .node(parent)
                .ok()?
                .child_ids()
                .position(|id| id == child)?;
            position = TabPosition::Between { parent, offset };
        }

        if let TabPosition::Between {
            parent: owner,
            offset,
        } = position
        {
            if owner == parent {
                position = TabPosition::Between {
                    parent,
                    offset: offset_after_replacement(
                        self.node(parent).ok()?.child_ids(),
                        children,
                        offset,
                    ),
                };
            } else if children
                .iter()
                .any(|&id| self.parent(id).ok().flatten() == Some(owner))
            {
                let incoming: FxHashSet<_> = children.iter().copied().collect();
                let removed_before = self
                    .node(owner)
                    .ok()?
                    .child_ids()
                    .take(offset)
                    .filter(|id| incoming.contains(id))
                    .count();
                position = TabPosition::Between {
                    parent: owner,
                    offset: offset - removed_before,
                };
            }
        }
        (position != original).then_some(TabPositionUpdate {
            handle,
            position: Some(position),
        })
    }
}

/// Bulk replacement removes missing children, keeps the slot within the surviving sequence,
/// then inserts new children. Dynamic hosts use their precise operation order instead.
fn offset_after_replacement(
    old: impl Iterator<Item = ElementId>,
    children: &[ElementId],
    original_offset: usize,
) -> usize {
    let new: FxHashSet<_> = children.iter().copied().collect();
    let mut retained = FxHashSet::default();
    let mut offset = 0;
    for (index, child) in old.enumerate() {
        if new.contains(&child) {
            retained.insert(child);
            offset += usize::from(index < original_offset);
        }
    }
    for (index, child) in children.iter().enumerate() {
        if index >= offset {
            break;
        }
        offset += usize::from(!retained.contains(child));
    }
    offset
}
