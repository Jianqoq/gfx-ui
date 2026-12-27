use super::*;

#[derive(Debug)]
struct OrderNode {
    id: DynChildId,
    priority: u64,
    left: Option<usize>,
    right: Option<usize>,
    parent: Option<usize>,
    size: usize,
}

/// Implicit treap used only while preparing a batch. Stable arena indices make ID lookup and
/// rank updates expected O(log n), while the committed host remains a cache-friendly Vec.
#[derive(Default)]
pub(super) struct OrderPlan {
    nodes: Vec<OrderNode>,
    by_id: FxHashMap<DynChildId, usize>,
    root: Option<usize>,
}

impl OrderPlan {
    pub(super) fn from_ids(ids: impl IntoIterator<Item = DynChildId>) -> Result<Self> {
        let mut order = Self::default();
        let mut right_spine = Vec::new();
        for id in ids {
            if order.by_id.contains_key(&id) {
                return Err(anyhow::anyhow!(
                    "dynamic child appears more than once in committed order"
                )
                .into());
            }
            let node = order.nodes.len();
            order.nodes.push(OrderNode {
                id,
                priority: order_priority(id),
                left: None,
                right: None,
                parent: None,
                size: 1,
            });
            order.by_id.insert(id, node);

            let mut left = None;
            while let Some(&previous) = right_spine.last()
                && order.higher_priority(node, previous)
            {
                left = right_spine.pop();
            }
            if let Some(&parent) = right_spine.last() {
                order.nodes[parent].right = Some(node);
                order.nodes[node].parent = Some(parent);
            }
            if let Some(left) = left {
                order.nodes[node].left = Some(left);
                order.nodes[left].parent = Some(node);
            }
            right_spine.push(node);
        }
        order.root = right_spine.first().copied();
        let mut postorder = order
            .root
            .map(|root| vec![(root, false)])
            .unwrap_or_default();
        while let Some((node, visited)) = postorder.pop() {
            if visited {
                order.update_size(node);
                continue;
            }
            postorder.push((node, true));
            if let Some(right) = order.nodes[node].right {
                postorder.push((right, false));
            }
            if let Some(left) = order.nodes[node].left {
                postorder.push((left, false));
            }
        }
        Ok(order)
    }

    pub(super) fn len(&self) -> usize {
        self.node_size(self.root)
    }

    pub(super) fn contains(&self, id: DynChildId) -> bool {
        self.by_id.contains_key(&id)
    }

    pub(super) fn insert(&mut self, index: usize, id: DynChildId) -> Result<()> {
        if index > self.len() {
            return Err(anyhow::anyhow!("dynamic insertion index is out of bounds").into());
        }
        if self.by_id.contains_key(&id) {
            return Err(anyhow::anyhow!("dynamic child appears more than once in a batch").into());
        }
        let node = self.nodes.len();
        self.nodes.push(OrderNode {
            id,
            priority: order_priority(id),
            left: None,
            right: None,
            parent: None,
            size: 1,
        });
        self.by_id.insert(id, node);
        let root = self.root.take();
        let (left, right) = self.split(root, index);
        let left = self.merge(left, Some(node));
        self.root = self.merge(left, right);
        Ok(())
    }

    pub(super) fn move_child(&mut self, id: DynChildId, index: usize) -> Result<usize> {
        let Some(&node) = self.by_id.get(&id) else {
            return Err(anyhow::anyhow!("dynamic move target is not mounted").into());
        };
        if index >= self.len() {
            return Err(anyhow::anyhow!("dynamic move index is out of bounds").into());
        }
        let old_index = self.rank(node)?;
        let detached = self.detach_at(old_index)?;
        debug_assert_eq!(detached, node);
        let root = self.root.take();
        let (left, right) = self.split(root, index);
        let left = self.merge(left, Some(node));
        self.root = self.merge(left, right);
        Ok(old_index)
    }

    pub(super) fn index(&self, id: DynChildId) -> Result<usize> {
        let node = *self
            .by_id
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("dynamic order target is not mounted"))?;
        self.rank(node)
    }

    pub(super) fn replace(&mut self, old: DynChildId, new: DynChildId) -> Result<()> {
        let Some(node) = self.by_id.remove(&old) else {
            return Err(anyhow::anyhow!("dynamic replace target is not mounted").into());
        };
        if self.by_id.contains_key(&new) {
            self.by_id.insert(old, node);
            return Err(anyhow::anyhow!("dynamic replacement ID is already present").into());
        }
        self.nodes[node].id = new;
        self.by_id.insert(new, node);
        Ok(())
    }

    pub(super) fn remove(&mut self, id: DynChildId) -> Result<usize> {
        let Some(&node) = self.by_id.get(&id) else {
            return Err(anyhow::anyhow!("dynamic remove target is not mounted").into());
        };
        let index = self.rank(node)?;
        let detached = self.detach_at(index)?;
        debug_assert_eq!(detached, node);
        self.by_id.remove(&id);
        Ok(index)
    }

    pub(super) fn clear(&mut self) {
        self.root = None;
        self.by_id.clear();
    }

    pub(super) fn into_ids(self) -> Vec<DynChildId> {
        let mut ids = Vec::with_capacity(self.node_size(self.root));
        let mut stack = Vec::new();
        let mut cursor = self.root;
        while cursor.is_some() || !stack.is_empty() {
            while let Some(node) = cursor {
                stack.push(node);
                cursor = self.nodes[node].left;
            }
            let node = stack.pop().unwrap();
            ids.push(self.nodes[node].id);
            cursor = self.nodes[node].right;
        }
        ids
    }

    fn detach_at(&mut self, index: usize) -> Result<usize> {
        let root = self.root.take();
        let (left, tail) = self.split(root, index);
        let (middle, right) = self.split(tail, 1);
        let Some(node) = middle else {
            self.root = self.merge(left, right);
            return Err(anyhow::anyhow!("dynamic order plan index is out of bounds").into());
        };
        self.root = self.merge(left, right);
        self.nodes[node].left = None;
        self.nodes[node].right = None;
        self.nodes[node].parent = None;
        self.nodes[node].size = 1;
        Ok(node)
    }

    fn rank(&self, node: usize) -> Result<usize> {
        let mut rank = self.node_size(self.nodes[node].left);
        let mut cursor = node;
        while let Some(parent) = self.nodes[cursor].parent {
            if self.nodes[parent].right == Some(cursor) {
                rank += 1 + self.node_size(self.nodes[parent].left);
            } else if self.nodes[parent].left != Some(cursor) {
                return Err(anyhow::anyhow!("dynamic order plan parent link is invalid").into());
            }
            cursor = parent;
        }
        if self.root != Some(cursor) {
            return Err(anyhow::anyhow!("dynamic order plan node is detached").into());
        }
        Ok(rank)
    }

    fn split(&mut self, root: Option<usize>, count: usize) -> (Option<usize>, Option<usize>) {
        let Some(root) = root else {
            return (None, None);
        };
        let left = self.nodes[root].left;
        let left_size = self.node_size(left);
        if count <= left_size {
            self.nodes[root].left = None;
            Self::set_parent(&mut self.nodes, left, None);
            let (before, after) = self.split(left, count);
            self.nodes[root].left = after;
            Self::set_parent(&mut self.nodes, after, Some(root));
            self.update_size(root);
            self.nodes[root].parent = None;
            Self::set_parent(&mut self.nodes, before, None);
            (before, Some(root))
        } else {
            let right = self.nodes[root].right;
            self.nodes[root].right = None;
            Self::set_parent(&mut self.nodes, right, None);
            let (before, after) = self.split(right, count - left_size - 1);
            self.nodes[root].right = before;
            Self::set_parent(&mut self.nodes, before, Some(root));
            self.update_size(root);
            self.nodes[root].parent = None;
            Self::set_parent(&mut self.nodes, after, None);
            (Some(root), after)
        }
    }

    fn merge(&mut self, left: Option<usize>, right: Option<usize>) -> Option<usize> {
        let (Some(left), Some(right)) = (left, right) else {
            let root = left.or(right);
            Self::set_parent(&mut self.nodes, root, None);
            return root;
        };
        if self.higher_priority(left, right) {
            let tail = self.nodes[left].right;
            self.nodes[left].right = None;
            Self::set_parent(&mut self.nodes, tail, None);
            let merged = self.merge(tail, Some(right));
            self.nodes[left].right = merged;
            Self::set_parent(&mut self.nodes, merged, Some(left));
            self.update_size(left);
            self.nodes[left].parent = None;
            Some(left)
        } else {
            let head = self.nodes[right].left;
            self.nodes[right].left = None;
            Self::set_parent(&mut self.nodes, head, None);
            let merged = self.merge(Some(left), head);
            self.nodes[right].left = merged;
            Self::set_parent(&mut self.nodes, merged, Some(right));
            self.update_size(right);
            self.nodes[right].parent = None;
            Some(right)
        }
    }

    fn higher_priority(&self, left: usize, right: usize) -> bool {
        (self.nodes[left].priority, left) >= (self.nodes[right].priority, right)
    }

    fn node_size(&self, node: Option<usize>) -> usize {
        node.map_or(0, |node| self.nodes[node].size)
    }

    fn update_size(&mut self, node: usize) {
        self.nodes[node].size =
            1 + self.node_size(self.nodes[node].left) + self.node_size(self.nodes[node].right);
    }

    fn set_parent(nodes: &mut [OrderNode], node: Option<usize>, parent: Option<usize>) {
        if let Some(node) = node {
            nodes[node].parent = parent;
        }
    }
}

fn order_priority(id: DynChildId) -> u64 {
    let mut value = id.host
        ^ u64::from(id.slot).rotate_left(21)
        ^ id.generation.rotate_left(43)
        ^ 0x9e37_79b9_7f4a_7c15;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}
