use fxhash::FxHashMap;

/// Actual subtree sums, rather than accumulated deltas, recover small neighbors when a huge row
/// shrinks. Both storage policies share the same queries and O(log n) replacement algorithm.
pub(super) struct SumIndex {
    count: usize,
    base: usize,
    storage: Storage,
}

enum Storage {
    Dense(Vec<f64>),
    Estimated {
        estimate: f64,
        nodes: FxHashMap<usize, f64>,
    },
}

impl SumIndex {
    pub(super) fn dense(heights: &[f32]) -> anyhow::Result<Self> {
        let base = leaf_base(heights.len())?;
        let len = base
            .checked_mul(2)
            .ok_or_else(|| anyhow::anyhow!("virtual height index capacity overflowed"))?;
        let mut nodes = vec![0.0; len];
        for (index, &height) in heights.iter().enumerate() {
            nodes[base + index] = f64::from(height);
        }
        for node in (1..base).rev() {
            nodes[node] = nodes[node * 2] + nodes[node * 2 + 1];
        }
        validate_total(nodes[1])?;
        Ok(Self {
            count: heights.len(),
            base,
            storage: Storage::Dense(nodes),
        })
    }

    pub(super) fn estimated(count: usize, estimate: f32) -> anyhow::Result<Self> {
        validate_total(count as f64 * f64::from(estimate))?;
        Ok(Self {
            count,
            base: leaf_base(count)?,
            storage: Storage::Estimated {
                estimate: f64::from(estimate),
                nodes: FxHashMap::default(),
            },
        })
    }

    pub(super) fn total(&self) -> f64 {
        self.value(1, 0, self.base)
    }

    pub(super) fn depth(&self) -> usize {
        self.base.ilog2() as usize + 1
    }

    pub(super) fn prefix(&self, end: usize) -> f64 {
        if end >= self.count {
            return self.total();
        }
        let (mut node, mut start, mut width, mut sum) = (1, 0, self.base, 0.0);
        while width > 1 {
            width /= 2;
            node *= 2;
            if end >= start + width {
                sum += self.value(node, start, width);
                start += width;
                node += 1;
            }
        }
        sum
    }

    pub(super) fn visible_bounds(&self, offset: f32, end: f32) -> (usize, usize) {
        let first = self.partition_prefix(f64::from(offset), true);
        let end = if end <= 0.0 {
            0
        } else {
            self.partition_prefix(f64::from(end), false)
                .saturating_add(1)
                .min(self.count)
        };
        (first, end.max(first))
    }

    pub(super) fn partition_prefix(&self, target: f64, inclusive: bool) -> usize {
        let accepts = |sum| {
            if inclusive {
                sum <= target
            } else {
                sum < target
            }
        };
        let (mut node, mut start, mut width, mut total) = (1, 0, self.base, 0.0);
        while width > 1 {
            width /= 2;
            node *= 2;
            let next = total + self.value(node, start, width);
            if accepts(next) {
                total = next;
                start += width;
                node += 1;
            }
        }
        (start + usize::from(accepts(total + self.value(node, start, 1)))).min(self.count)
    }

    /// Old heights allow rollback after total validation. No callback can observe provisional sums.
    pub(super) fn apply_updates(&mut self, updates: &[(usize, f32, f32)]) -> anyhow::Result<()> {
        for &(index, _, height) in updates {
            self.set(index, height);
        }
        if let Err(error) = validate_total(self.total()) {
            for &(index, before, _) in updates.iter().rev() {
                self.set(index, before);
            }
            return Err(error);
        }
        Ok(())
    }

    fn set(&mut self, index: usize, height: f32) {
        let (mut node, mut start, mut width) = (self.base + index, index, 1);
        self.store(node, start, width, f64::from(height));
        while node > 1 {
            node /= 2;
            let parent_width = width * 2;
            start = start / parent_width * parent_width;
            let total =
                self.value(node * 2, start, width) + self.value(node * 2 + 1, start + width, width);
            width = parent_width;
            self.store(node, start, width, total);
        }
    }

    fn value(&self, node: usize, start: usize, width: usize) -> f64 {
        match &self.storage {
            Storage::Dense(nodes) => nodes[node],
            Storage::Estimated { estimate, nodes } => nodes
                .get(&node)
                .copied()
                .unwrap_or_else(|| self.count.saturating_sub(start).min(width) as f64 * estimate),
        }
    }

    fn store(&mut self, node: usize, start: usize, width: usize, value: f64) {
        match &mut self.storage {
            Storage::Dense(nodes) => nodes[node] = value,
            Storage::Estimated { estimate, nodes } => {
                let default = self.count.saturating_sub(start).min(width) as f64 * *estimate;
                if value == default {
                    nodes.remove(&node);
                } else {
                    nodes.insert(node, value);
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn is_uniform(&self) -> bool {
        matches!(&self.storage, Storage::Estimated { nodes, .. } if nodes.is_empty())
    }
}

fn leaf_base(count: usize) -> anyhow::Result<usize> {
    count
        .max(1)
        .checked_next_power_of_two()
        .ok_or_else(|| anyhow::anyhow!("virtual height index capacity overflowed"))
}

fn validate_total(total: f64) -> anyhow::Result<()> {
    anyhow::ensure!(
        total.is_finite() && total <= f64::from(f32::MAX),
        "virtual item height sum overflowed"
    );
    Ok(())
}
