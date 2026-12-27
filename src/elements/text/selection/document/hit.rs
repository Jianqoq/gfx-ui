//! Resolve actual native hits to the document's prepared text members.
use super::{Core, ElementId, FxHashMap, LayoutTree, Member, Registry, policy::PointerPolicy};
use crate::{
    elements::text::selection::{TextGroupSelection, TextSelectionMember},
    input::ModifiersState,
    layout::LayoutNode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Container {
    first: ElementId,
    last: ElementId,
    policy: PointerPolicy,
}

struct Collector<'a> {
    tree: &'a LayoutTree,
    root: ElementId,
    registry: &'a Registry,
    members: &'a FxHashMap<ElementId, Member>,
    detached: FxHashMap<ElementId, Vec<TextSelectionMember>>,
    encountered: Vec<ElementId>,
    containers: FxHashMap<ElementId, Container>,
}

pub(super) fn collect(
    tree: &LayoutTree,
    root: ElementId,
    registry: &Registry,
    members: &FxHashMap<ElementId, Member>,
    surface_order: &mut Vec<ElementId>,
) -> anyhow::Result<(Vec<TextSelectionMember>, FxHashMap<ElementId, Container>)> {
    let mut collector = Collector {
        tree,
        root,
        registry,
        members,
        detached: FxHashMap::default(),
        encountered: Vec::new(),
        containers: FxHashMap::default(),
    };
    let mut ordered = Vec::with_capacity(members.len());
    collector.visit(tree.node(root)?, &mut ordered)?;
    // A logical reorder does not move already mounted source Portal targets.
    surface_order.retain(|id| {
        if let Some(surface) = collector.detached.remove(id) {
            ordered.extend(surface);
            true
        } else {
            false
        }
    });
    for id in collector.encountered {
        if let Some(surface) = collector.detached.remove(&id) {
            surface_order.push(id);
            ordered.extend(surface);
        }
    }
    Ok((ordered, collector.containers))
}

impl Collector<'_> {
    fn visit(
        &mut self,
        node: LayoutNode<'_>,
        ordered: &mut Vec<TextSelectionMember>,
    ) -> anyhow::Result<()> {
        let id = node.id();
        let start = ordered.len();
        let member = self.members.get(&id);
        let is_member = member.is_some();
        if let Some(member) = member {
            ordered.push(TextSelectionMember::new(
                id,
                member.selection.clone(),
                member.policy.separator.clone(),
            ));
        }
        for child in node.child_ids() {
            let child = self.tree.node(child)?;
            if self.tree.is_window_layout_root(child.id()) {
                let mut surface = Vec::new();
                self.visit(child, &mut surface)?;
                // A body-mounted Portal appends independently. Nested Portals
                // mount before their enclosing Portal in the pinned source.
                self.encountered.push(child.id());
                self.detached.insert(child.id(), surface);
            } else {
                self.visit(child, ordered)?;
            }
        }
        if !is_member
            && let Some((first, last)) = ordered.get(start).zip(ordered.last())
            && let Some(policy) = self.registry.pointer_policy(self.tree, id, self.root)?
        {
            self.containers.insert(
                id,
                Container {
                    first: first.id,
                    last: last.id,
                    policy,
                },
            );
        }
        Ok(())
    }
}

pub(super) struct PressHit {
    pub member: ElementId,
    pub extent: Option<TextGroupSelection>,
    pub preserve_click: bool,
}

impl Core {
    fn atomic_extent(
        &self,
        policy: PointerPolicy,
        modifiers: ModifiersState,
    ) -> Option<TextGroupSelection> {
        let owner = policy.selection_owner(modifiers)?;
        let containers = self.containers.borrow();
        let (first, last) = containers.get(&owner).map_or((owner, owner), |container| {
            (container.first, container.last)
        });
        self.selection.full_members(first, last)
    }

    pub(super) fn press_hit(
        &self,
        target: ElementId,
        position: (f32, f32),
        modifiers: ModifiersState,
    ) -> Option<PressHit> {
        let members = self.members.borrow();
        let (member, policy) = if let Some(member) = members.get(&target) {
            (target, member.policy.pointer)
        } else {
            let container = *self.containers.borrow().get(&target)?;
            if !container.policy.permits_pointer(modifiers) {
                return None;
            }
            // Resolve a non-text press once inside the actual hit subtree. The shared
            // prepared caret already handles direction, wrapping, scroll and transforms.
            let member =
                self.selection
                    .nearest_member(container.first, container.last, position, |id| {
                        members
                            .get(&id)
                            .is_some_and(|m| m.policy.permits_pointer(modifiers))
                    })?;
            (member, container.policy)
        };
        policy.permits_pointer(modifiers).then(|| PressHit {
            member,
            extent: self.atomic_extent(policy, modifiers),
            preserve_click: policy.preserves_pointer_click(),
        })
    }

    pub(super) fn drag_hit(
        &self,
        target: Option<ElementId>,
        previous: ElementId,
        modifiers: ModifiersState,
    ) -> Option<(ElementId, Option<TextGroupSelection>)> {
        let members = self.members.borrow();
        if let Some(target) = target {
            if let Some(member) = members.get(&target) {
                return Some((target, self.atomic_extent(member.policy.pointer, modifiers)));
            }
            let container = self.containers.borrow().get(&target).copied();
            if let Some(container) = container
                && let Some(extent) = self.atomic_extent(container.policy, modifiers)
            {
                return Some((extent.anchor.member, Some(extent)));
            }
        }
        let previous_policy = members.get(&previous)?.policy.pointer;
        Some((previous, self.atomic_extent(previous_policy, modifiers)))
    }
}
