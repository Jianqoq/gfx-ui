use fxhash::FxHashMap;

use super::{sums::SumIndex, validate_height};

/// Dense, contiguous subtree sums make sparse height changes independent of the row count.
/// Heights remain separate: subtracting rounded prefixes can erase small rows at large offsets.
pub(super) struct PrecomputedExtents {
    heights: Vec<f32>,
    sums: SumIndex,
}

impl PrecomputedExtents {
    pub(super) fn new(heights: Vec<f32>) -> anyhow::Result<Self> {
        for (index, &height) in heights.iter().enumerate() {
            validate_height(height, Some(index))?;
        }
        let sums = SumIndex::dense(&heights)?;
        Ok(Self { heights, sums })
    }

    pub(super) fn count(&self) -> usize {
        self.heights.len()
    }

    pub(super) fn total(&self) -> f32 {
        self.sums.total() as f32
    }

    pub(super) fn item(&self, index: usize) -> Option<(f32, f32)> {
        self.heights
            .get(index)
            .map(|&height| (self.sums.prefix(index) as f32, height))
    }

    pub(super) fn apply_updates(&mut self, updates: &[(usize, f32)]) -> anyhow::Result<bool> {
        let mut latest = FxHashMap::default();
        for &(index, height) in updates {
            anyhow::ensure!(
                index < self.count(),
                "virtual item index {index} is out of bounds"
            );
            validate_height(height, Some(index))?;
            latest.insert(index, height);
        }
        let changed: Vec<_> = latest
            .into_iter()
            .filter(|&(index, height)| self.heights[index] != height)
            .collect();
        if changed.is_empty() {
            return Ok(false);
        }
        // Dense replacement is linear; repeated point updates would cost k log(n).
        if changed.len().saturating_mul(self.sums.depth()) > self.count() {
            let mut heights = self.heights.clone();
            for (index, height) in changed {
                heights[index] = height;
            }
            *self = Self::new(heights)?;
        } else {
            let updates = changed
                .iter()
                .map(|&(index, height)| (index, self.heights[index], height))
                .collect::<Vec<_>>();
            self.sums.apply_updates(&updates)?;
            for (index, height) in changed {
                self.heights[index] = height;
            }
        }
        Ok(true)
    }

    pub(super) fn visible_bounds(&self, offset: f32, end: f32) -> (usize, usize) {
        self.sums.visible_bounds(offset, end)
    }

    #[cfg(test)]
    pub(super) fn page_step(&self, index: usize, forward: bool, viewport: f32) -> usize {
        let top = self.sums.prefix(index);
        if forward {
            (self.sums.partition_prefix(top + f64::from(viewport), false) + 1)
                .saturating_sub(index)
                .min(self.count() - index)
                .max(1)
        } else {
            index
                .saturating_sub(
                    self.sums
                        .partition_prefix((top - f64::from(viewport)).max(0.0), true),
                )
                .max(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_and_dense_updates_match_fresh_indices_and_exact_boundaries() {
        for count in [0, 1, 3, 127, 256, 1000] {
            for stride in [1, 3, 17, 1000] {
                let mut heights = (0..count)
                    .map(|index| (index % 5 + 1) as f32)
                    .collect::<Vec<_>>();
                let mut extents = PrecomputedExtents::new(heights.clone()).unwrap();
                let updates = (0..count)
                    .step_by(stride)
                    .map(|index| (index, (index % 7 + 1) as f32))
                    .collect::<Vec<_>>();
                extents.apply_updates(&updates).unwrap();
                for &(index, height) in &updates {
                    heights[index] = height;
                }
                let expected = PrecomputedExtents::new(heights).unwrap();
                assert_eq!(extents.total(), expected.total());
                for index in 0..count {
                    assert_eq!(extents.item(index), expected.item(index));
                    let (top, height) = extents.item(index).unwrap();
                    assert_eq!(
                        extents.visible_bounds(top, top + height),
                        (index, index + 1)
                    );
                }
            }
        }
    }

    #[test]
    fn shrinking_a_huge_row_recovers_small_neighbor_heights() {
        let mut extents = PrecomputedExtents::new(vec![f32::MAX / 4.0, 30.0, 40.0, 50.0]).unwrap();
        extents.apply_updates(&[(0, 20.0)]).unwrap();
        assert_eq!(extents.total(), 140.0);
        assert_eq!(extents.item(2), Some((50.0, 40.0)));
    }

    #[test]
    fn invalid_updates_are_atomic_and_duplicate_indices_use_the_final_height() {
        let mut extents = PrecomputedExtents::new(vec![20.0; 3]).unwrap();
        for updates in [
            vec![(0, 30.0), (3, 40.0)],
            vec![(0, 30.0), (1, f32::NAN)],
            vec![(0, f32::MAX), (1, f32::MAX)],
        ] {
            assert!(extents.apply_updates(&updates).is_err());
            assert_eq!(extents.total(), 60.0);
            assert_eq!(extents.item(0), Some((0.0, 20.0)));
        }
        assert!(extents.apply_updates(&[(0, 40.0), (0, 30.0)]).unwrap());
        assert_eq!(extents.total(), 70.0);
        assert!(!extents.apply_updates(&[(0, 30.0)]).unwrap());
    }
}
