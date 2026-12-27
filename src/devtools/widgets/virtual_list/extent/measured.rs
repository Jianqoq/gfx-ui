use fxhash::FxHashMap;

use super::{sums::SumIndex, validate_height};

const MEASUREMENT_EPSILON: f32 = 0.01;

/// Uniform estimated extents with sparse point corrections.
///
/// The sparse sum tree stores only nonuniform subtrees, so creating a measured list is O(1) apart from
/// the maps themselves. Prefix queries, point updates, and offset lookup remain O(log n).
pub(super) struct MeasuredExtents {
    count: usize,
    estimate: f32,
    measured: FxHashMap<usize, f32>,
    sums: SumIndex,
}

impl MeasuredExtents {
    pub(super) fn new(count: usize, estimate: f32) -> anyhow::Result<Self> {
        validate_height(estimate, None)?;
        let sums = SumIndex::estimated(count, estimate)?;
        Ok(Self {
            count,
            estimate,
            measured: FxHashMap::default(),
            sums,
        })
    }

    pub(super) fn count(&self) -> usize {
        self.count
    }

    pub(super) fn total(&self) -> f32 {
        self.sums.total() as f32
    }

    /// Caller has already resolved a live row in this committed extent index.
    #[cfg(test)]
    pub(super) fn offset(&self, index: usize) -> f32 {
        self.sums.prefix(index) as f32
    }

    pub(super) fn item(&self, index: usize) -> Option<(f32, f32)> {
        (index < self.count).then(|| {
            (
                self.sums.prefix(index) as f32,
                self.measured.get(&index).copied().unwrap_or(self.estimate),
            )
        })
    }

    pub(super) fn visible_bounds(&self, offset: f32, view_end: f32) -> (usize, usize) {
        self.sums.visible_bounds(offset, view_end)
    }

    pub(super) fn apply_measurements(
        &mut self,
        measurements: &[(usize, f32)],
    ) -> anyhow::Result<bool> {
        let mut latest = FxHashMap::default();
        for &(index, height) in measurements {
            if index >= self.count {
                anyhow::bail!(
                    "measured virtual item index {index} is outside {} items",
                    self.count
                );
            }
            validate_height(height, Some(index))?;
            let height = if (height - self.estimate).abs() <= MEASUREMENT_EPSILON {
                self.estimate
            } else {
                height
            };
            latest.insert(index, height);
        }

        let mut changed = Vec::with_capacity(latest.len());
        for (index, height) in latest {
            let current = self.measured.get(&index).copied().unwrap_or(self.estimate);
            if (height - current).abs() > MEASUREMENT_EPSILON {
                changed.push((index, height));
            }
        }
        if changed.is_empty() {
            return Ok(false);
        }

        let updates = changed
            .iter()
            .map(|&(index, height)| {
                (
                    index,
                    self.measured.get(&index).copied().unwrap_or(self.estimate),
                    height,
                )
            })
            .collect::<Vec<_>>();
        self.sums.apply_updates(&updates)?;

        for (index, height) in changed {
            if height == self.estimate {
                self.measured.remove(&index);
            } else {
                self.measured.insert(index, height);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_a_huge_row_recovers_small_neighbor_heights() {
        let mut extents = MeasuredExtents::new(1024, 20.0).unwrap();
        extents
            .apply_measurements(&[(0, f32::MAX / 4.0), (1, 60.0)])
            .unwrap();
        extents.apply_measurements(&[(0, 20.0)]).unwrap();
        assert_eq!(extents.total(), 20_520.0);
        assert_eq!(extents.item(2), Some((80.0, 20.0)));
    }

    #[test]
    fn uniform_estimates_need_no_per_item_measurements() {
        let extents = MeasuredExtents::new(10_000, 48.0).unwrap();

        assert_eq!(extents.total(), 480_000.0);
        assert!(extents.measured.is_empty());
        assert!(extents.sums.is_uniform());
        assert_eq!(extents.item(9_999), Some((479_952.0, 48.0)));
    }

    #[test]
    fn invalid_estimates_are_rejected_before_the_index_is_installed() {
        assert!(MeasuredExtents::new(10, f32::NAN).is_err());
        assert!(MeasuredExtents::new(10, 0.5).is_err());
        assert!(MeasuredExtents::new(usize::MAX, f32::MAX).is_err());
    }

    #[test]
    fn sparse_measurements_update_offsets_and_boundary_search() {
        let mut extents = MeasuredExtents::new(10, 40.0).unwrap();
        assert!(extents.apply_measurements(&[(1, 80.0), (3, 20.0)]).unwrap());

        assert_eq!(extents.total(), 420.0);
        assert_eq!(extents.item(2), Some((120.0, 40.0)));
        assert_eq!(extents.item(4), Some((180.0, 40.0)));
        assert_eq!(extents.visible_bounds(40.0, 120.0), (1, 2));
        assert_eq!(extents.visible_bounds(120.0, 160.0), (2, 3));
    }

    #[test]
    fn invalid_measurement_batch_is_transactional() {
        let mut extents = MeasuredExtents::new(4, 40.0).unwrap();
        assert!(extents.apply_measurements(&[(0, 60.0), (4, 80.0)]).is_err());

        assert_eq!(extents.total(), 160.0);
        assert_eq!(extents.item(0), Some((0.0, 40.0)));
        assert!(extents.measured.is_empty());
    }

    #[test]
    fn repeated_equal_measurements_do_not_request_another_layout() {
        let mut extents = MeasuredExtents::new(2, 40.0).unwrap();
        assert!(extents.apply_measurements(&[(0, 60.0)]).unwrap());
        assert!(!extents.apply_measurements(&[(0, 60.005)]).unwrap());
    }

    // Regression: a batch is a snapshot of the active pool. If a caller accidentally supplies an
    // index twice, the final sample is authoritative rather than an earlier stale sample.
    #[test]
    fn duplicate_measurements_use_the_last_sample() {
        let mut extents = MeasuredExtents::new(2, 40.0).unwrap();

        assert!(!extents.apply_measurements(&[(0, 60.0), (0, 40.0)]).unwrap());
        assert_eq!(extents.item(0), Some((0.0, 40.0)));
        assert!(extents.measured.is_empty());
        assert!(extents.sums.is_uniform());
    }

    // Regression: responsive content can return to its estimate after a width change. Keeping a
    // zero correction would make both sparse maps grow for rows that no longer need storage.
    #[test]
    fn returning_to_the_estimate_removes_the_sparse_correction() {
        let mut extents = MeasuredExtents::new(2, 40.0).unwrap();
        assert!(extents.apply_measurements(&[(0, 60.0)]).unwrap());

        assert!(extents.apply_measurements(&[(0, 40.0)]).unwrap());
        assert_eq!(extents.total(), 80.0);
        assert!(extents.measured.is_empty());
        assert!(extents.sums.is_uniform());
    }

    #[test]
    fn sparse_sum_search_matches_a_naive_height_vector() {
        let mut extents = MeasuredExtents::new(257, 40.0).unwrap();
        let mut heights = vec![40.0; 257];
        let measurements: Vec<_> = (0..257)
            .step_by(7)
            .map(|index| (index, 12.0 + (index % 9) as f32 * 11.0))
            .collect();
        for &(index, height) in &measurements {
            heights[index] = height;
        }
        extents.apply_measurements(&measurements).unwrap();

        let total: f32 = heights.iter().sum();
        for offset in (0..total as usize).step_by(13) {
            let offset = offset as f32;
            let view_end = (offset + 137.0).min(total);
            let expected_first = heights
                .iter()
                .scan(0.0, |end, height| {
                    *end += height;
                    Some(*end)
                })
                .take_while(|end| *end <= offset)
                .count();
            let expected_end = heights
                .iter()
                .scan(0.0, |start, height| {
                    let current = *start;
                    *start += height;
                    Some(current)
                })
                .take_while(|start| *start < view_end)
                .count();
            assert_eq!(
                extents.visible_bounds(offset, view_end),
                (expected_first, expected_end),
                "offset={offset}, view_end={view_end}"
            );
        }
    }
}
