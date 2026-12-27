use std::{cell::RefCell, rc::Rc};

use anyhow::Context;

mod measured;
mod precomputed;
mod sums;

use measured::MeasuredExtents;
use precomputed::PrecomputedExtents;

const MIN_ITEM_EXTENT: f32 = 1.0;

#[derive(Clone)]
pub(crate) struct VirtualExtentIndex(Rc<RefCell<ExtentIndex>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ExtentAnchor {
    index: usize,
    within: f32,
}

enum ExtentIndex {
    Fixed { count: usize, height: f32 },
    Precomputed(PrecomputedExtents),
    Measured(MeasuredExtents),
}

impl VirtualExtentIndex {
    pub(crate) fn new(default_height: f32) -> Self {
        Self(Rc::new(RefCell::new(ExtentIndex::Fixed {
            count: 0,
            height: default_height,
        })))
    }

    pub(crate) fn count(&self) -> usize {
        self.0.borrow().count()
    }

    pub(crate) fn set_fixed(&self, count: usize, height: f32) -> anyhow::Result<()> {
        validate_height(height, None)?;
        if !(count as f32 * height).is_finite() {
            anyhow::bail!("virtual item height sum overflowed for {count} fixed-height items");
        }
        *self.0.borrow_mut() = ExtentIndex::Fixed { count, height };
        Ok(())
    }

    pub(crate) fn rebuild_precomputed(
        &self,
        count: usize,
        mut height_at: impl FnMut(usize) -> anyhow::Result<f32>,
    ) -> anyhow::Result<()> {
        // Resolve into staging storage. Missing source identities remain errors, and a failed
        // resolver cannot replace the last committed geometry with an invalid numeric sentinel.
        let heights = (0..count)
            .map(|index| {
                height_at(index)
                    .with_context(|| format!("resolving virtual item height at index {index}"))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        *self.0.borrow_mut() = ExtentIndex::Precomputed(PrecomputedExtents::new(heights)?);
        Ok(())
    }

    pub(crate) fn update_precomputed(&self, updates: &[(usize, f32)]) -> anyhow::Result<bool> {
        match &mut *self.0.borrow_mut() {
            ExtentIndex::Precomputed(extents) => extents.apply_updates(updates),
            _ => anyhow::bail!("precomputed height index is not initialized"),
        }
    }

    pub(crate) fn replace_measurements(
        &self,
        count: usize,
        estimate: f32,
        measurements: &[(usize, f32)],
    ) -> anyhow::Result<()> {
        let mut extents = MeasuredExtents::new(count, estimate)?;
        extents.apply_measurements(measurements)?;
        *self.0.borrow_mut() = ExtentIndex::Measured(extents);
        Ok(())
    }

    pub(crate) fn reset_measured(&self, count: usize, estimate: f32) -> anyhow::Result<()> {
        *self.0.borrow_mut() = ExtentIndex::Measured(MeasuredExtents::new(count, estimate)?);
        Ok(())
    }

    pub(crate) fn apply_measurements(&self, measurements: &[(usize, f32)]) -> anyhow::Result<bool> {
        match &mut *self.0.borrow_mut() {
            ExtentIndex::Measured(extents) => extents.apply_measurements(measurements),
            _ => Ok(false),
        }
    }

    pub(crate) fn total(&self) -> f32 {
        self.0.borrow().total()
    }

    pub(crate) fn item(&self, index: usize) -> Option<(f32, f32)> {
        self.0.borrow().item(index)
    }

    pub(crate) fn offset_of(&self, index: usize) -> Option<f32> {
        self.item(index).map(|(offset, _)| offset)
    }

    pub(crate) fn visible_range(
        &self,
        buffer: usize,
        scroll_offset: f32,
        viewport: f32,
    ) -> (usize, usize) {
        self.0
            .borrow()
            .visible_range(buffer, scroll_offset, viewport)
    }

    pub(crate) fn anchor(&self, scroll_offset: f32) -> Option<ExtentAnchor> {
        self.0.borrow().anchor(scroll_offset)
    }

    pub(crate) fn restore_anchor(&self, anchor: ExtentAnchor) -> f32 {
        self.0.borrow().restore_anchor(anchor)
    }

    /// Anchor a specific row at its current viewport position. The signed distance also keeps
    /// a focused row below the leading edge stable when estimates above it change.
    pub(crate) fn anchor_at(&self, index: usize, offset: f32) -> Option<ExtentAnchor> {
        let (top, _) = self.item(index)?;
        Some(ExtentAnchor {
            index,
            within: offset - top,
        })
    }

    pub(crate) fn ensure_visible(&self, index: usize, current: f32, viewport: f32) -> Option<f32> {
        self.0.borrow().ensure_visible(index, current, viewport)
    }

    #[cfg(test)]
    pub(crate) fn page_step_from(
        &self,
        index: usize,
        forward: bool,
        viewport: f32,
    ) -> anyhow::Result<usize> {
        self.0.borrow().page_step_from(index, forward, viewport)
    }
}

impl ExtentIndex {
    fn count(&self) -> usize {
        match self {
            Self::Fixed { count, .. } => *count,
            Self::Precomputed(extents) => extents.count(),
            Self::Measured(extents) => extents.count(),
        }
    }

    fn total(&self) -> f32 {
        match self {
            Self::Fixed { count, height } => *count as f32 * *height,
            Self::Precomputed(extents) => extents.total(),
            Self::Measured(extents) => extents.total(),
        }
    }

    fn item(&self, index: usize) -> Option<(f32, f32)> {
        match self {
            Self::Fixed { count, height } => {
                (index < *count).then_some((index as f32 * *height, *height))
            }
            Self::Precomputed(extents) => extents.item(index),
            Self::Measured(extents) => extents.item(index),
        }
    }

    fn visible_range(&self, buffer: usize, scroll_offset: f32, viewport: f32) -> (usize, usize) {
        let count = self.count();
        if count == 0 {
            return (0, 0);
        }
        let viewport = viewport.max(0.0);
        let offset = scroll_offset.clamp(0.0, (self.total() - viewport).max(0.0));
        let view_end = offset + viewport;
        let (first, end) = match self {
            Self::Fixed { height, .. } => {
                let first = (offset / *height).floor() as usize;
                let end = (view_end / *height).ceil() as usize;
                (first, end)
            }
            Self::Precomputed(extents) => extents.visible_bounds(offset, view_end),
            Self::Measured(extents) => extents.visible_bounds(offset, view_end),
        };
        let start = first.saturating_sub(buffer).min(count);
        let end = end.saturating_add(buffer).min(count).max(start);
        (start, end)
    }

    fn anchor(&self, scroll_offset: f32) -> Option<ExtentAnchor> {
        let (index, _) = self.visible_range(0, scroll_offset, MIN_ITEM_EXTENT);
        let index = index.min(self.count().saturating_sub(1));
        let (top, height) = self.item(index)?;
        Some(ExtentAnchor {
            index,
            within: (scroll_offset - top).clamp(0.0, height),
        })
    }

    fn restore_anchor(&self, anchor: ExtentAnchor) -> f32 {
        let index = anchor.index.min(self.count().saturating_sub(1));
        self.item(index)
            .map_or(0.0, |(top, height)| top + anchor.within.min(height))
    }

    fn ensure_visible(&self, index: usize, current: f32, viewport: f32) -> Option<f32> {
        let (top, height) = self.item(index)?;
        let viewport = viewport.max(0.0);
        let bottom = top + height;
        Some(if height > viewport {
            if bottom <= current || top >= current + viewport {
                top
            } else {
                current
            }
        } else if top < current {
            top
        } else if bottom > current + viewport {
            bottom - viewport
        } else {
            current
        })
    }

    #[cfg(test)]
    fn page_step_from(&self, index: usize, forward: bool, viewport: f32) -> anyhow::Result<usize> {
        anyhow::ensure!(
            viewport.is_finite() && viewport >= 0.0,
            "virtual page viewport must be finite and nonnegative"
        );
        anyhow::ensure!(
            index < self.count(),
            "virtual page index {index} is outside {} items",
            self.count()
        );
        if viewport == 0.0 {
            return Ok(0);
        }
        Ok(match self {
            Self::Fixed { count, height } => {
                let available = if forward { count - index } else { index };
                ((viewport / *height).ceil() as usize).min(available).max(1)
            }
            Self::Precomputed(extents) => extents.page_step(index, forward, viewport),
            Self::Measured(extents) => {
                let current = extents.offset(index);
                let target = if forward {
                    current + viewport
                } else {
                    (current - viewport).max(0.0)
                };
                let (candidate, _) = self.visible_range(0, target, MIN_ITEM_EXTENT);
                if forward {
                    candidate.saturating_sub(index).max(1)
                } else {
                    index.saturating_sub(candidate).max(1)
                }
            }
        })
    }
}

fn validate_height(height: f32, index: Option<usize>) -> anyhow::Result<()> {
    if height.is_finite() && height >= MIN_ITEM_EXTENT {
        return Ok(());
    }
    match index {
        Some(index) => anyhow::bail!(
            "virtual item height at index {index} must be finite and at least {MIN_ITEM_EXTENT}"
        ),
        None => anyhow::bail!("virtual item height must be finite and at least {MIN_ITEM_EXTENT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_height_resolution_preserves_the_committed_index_and_original_error() {
        let index = VirtualExtentIndex::new(20.0);
        index.set_fixed(2, 20.0).unwrap();
        let error = index
            .rebuild_precomputed(2, |row| {
                if row == 1 {
                    Err(
                        std::io::Error::new(std::io::ErrorKind::NotFound, "source row vanished")
                            .into(),
                    )
                } else {
                    Ok(30.0)
                }
            })
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(format!("{error:#}").contains("index 1"));
        assert_eq!(index.item(0), Some((0.0, 20.0)));
        assert_eq!(index.total(), 40.0);
    }

    #[test]
    fn paging_reports_invalid_inputs_and_has_no_page_for_an_empty_viewport() {
        let index = VirtualExtentIndex::new(20.0);
        index.set_fixed(3, 20.0).unwrap();
        for viewport in [f32::NAN, f32::INFINITY, -1.0] {
            assert!(index.page_step_from(0, true, viewport).is_err());
        }
        assert!(index.page_step_from(3, true, 20.0).is_err());
        assert_eq!(index.page_step_from(0, true, 0.0).unwrap(), 0);
        assert_eq!(index.page_step_from(0, true, 1.0).unwrap(), 1);
        assert_eq!(index.page_step_from(2, false, 40.0).unwrap(), 2);
    }

    #[test]
    fn fixed_extents_keep_constant_time_geometry_and_boundary_semantics() {
        let index = VirtualExtentIndex::new(20.0);
        index.set_fixed(100, 20.0).unwrap();

        assert_eq!(index.total(), 2_000.0);
        assert_eq!(index.item(5), Some((100.0, 20.0)));
        assert_eq!(index.visible_range(2, 100.0, 60.0), (3, 10));
    }

    #[test]
    fn precomputed_extents_find_rows_on_exact_and_partial_boundaries() {
        let index = VirtualExtentIndex::new(20.0);
        index
            .rebuild_precomputed(5, |row| Ok([10.0, 30.0, 20.0, 40.0, 50.0][row]))
            .unwrap();

        assert_eq!(index.total(), 150.0);
        assert_eq!(index.item(3), Some((60.0, 40.0)));
        assert_eq!(index.visible_range(0, 10.0, 50.0), (1, 3));
        assert_eq!(index.visible_range(1, 11.0, 50.0), (0, 5));
    }

    #[test]
    fn rebuilding_extents_preserves_the_visible_row_and_intra_row_offset() {
        let index = VirtualExtentIndex::new(20.0);
        index.rebuild_precomputed(4, |_| Ok(20.0)).unwrap();
        let anchor = index.anchor(35.0).unwrap();

        index
            .rebuild_precomputed(4, |row| Ok(if row == 0 { 30.0 } else { 20.0 }))
            .unwrap();

        assert_eq!(index.restore_anchor(anchor), 45.0);
    }

    #[test]
    fn measured_corrections_preserve_the_visible_row_and_intra_row_offset() {
        let index = VirtualExtentIndex::new(20.0);
        index.reset_measured(4, 20.0).unwrap();
        let anchor = index.anchor(35.0).unwrap();

        assert!(index.apply_measurements(&[(0, 30.0)]).unwrap());

        assert_eq!(index.restore_anchor(anchor), 45.0);
    }

    #[test]
    fn ensure_visible_uses_each_rows_real_extent() {
        let index = VirtualExtentIndex::new(20.0);
        index
            .rebuild_precomputed(4, |row| Ok([20.0, 40.0, 10.0, 50.0][row]))
            .unwrap();

        assert_eq!(index.ensure_visible(1, 20.0, 50.0), Some(20.0));
        assert_eq!(index.ensure_visible(0, 20.0, 50.0), Some(0.0));
        assert_eq!(index.ensure_visible(3, 20.0, 50.0), Some(70.0));
    }

    #[test]
    fn ensure_visible_moves_to_a_hidden_tall_row_but_keeps_an_intersecting_one_stable() {
        let index = VirtualExtentIndex::new(20.0);
        index
            .rebuild_precomputed(3, |row| Ok([100.0, 200.0, 20.0][row]))
            .unwrap();

        assert_eq!(index.ensure_visible(1, 0.0, 50.0), Some(100.0));
        assert_eq!(index.ensure_visible(1, 120.0, 50.0), Some(120.0));
    }

    #[test]
    fn invalid_precomputed_height_is_rejected_with_its_logical_index() {
        let index = VirtualExtentIndex::new(20.0);
        let error = index
            .rebuild_precomputed(3, |row| Ok(if row == 1 { f32::NAN } else { 20.0 }))
            .unwrap_err();

        assert!(error.to_string().contains("index 1"));
    }

    #[test]
    fn fixed_height_rejects_an_overflowing_content_extent() {
        let index = VirtualExtentIndex::new(20.0);
        assert!(index.set_fixed(2, f32::MAX).is_err());
    }

    #[test]
    fn large_prefix_rounding_cannot_collapse_a_valid_row_height() {
        let index =
            ExtentIndex::Precomputed(PrecomputedExtents::new(vec![16_777_216.0, 1.0]).unwrap());

        assert_eq!(index.item(1), Some((16_777_216.0, 1.0)));
    }

    #[test]
    fn page_step_accumulates_from_the_highlight_in_the_requested_direction() {
        let index = VirtualExtentIndex::new(20.0);
        index
            .rebuild_precomputed(6, |row| Ok([20.0, 20.0, 60.0, 100.0, 30.0, 70.0][row]))
            .unwrap();

        assert_eq!(index.page_step_from(2, true, 100.0).unwrap(), 2);
        assert_eq!(index.page_step_from(4, false, 100.0).unwrap(), 1);
        assert_eq!(index.page_step_from(5, false, 100.0).unwrap(), 2);
    }

    #[test]
    fn fixed_page_step_is_bounded_by_the_available_direction() {
        let index = VirtualExtentIndex::new(20.0);
        index.set_fixed(10, 20.0).unwrap();

        assert_eq!(index.page_step_from(2, true, 100.0).unwrap(), 5);
        assert_eq!(index.page_step_from(2, false, 100.0).unwrap(), 2);
        assert_eq!(index.page_step_from(0, false, 100.0).unwrap(), 1);
    }

    #[test]
    fn measured_page_step_uses_corrected_extents_in_both_directions() {
        let index = VirtualExtentIndex::new(20.0);
        index.reset_measured(4, 20.0).unwrap();
        index
            .apply_measurements(&[(0, 20.0), (1, 40.0), (2, 10.0), (3, 50.0)])
            .unwrap();

        assert_eq!(index.page_step_from(1, true, 50.0).unwrap(), 2);
        assert_eq!(index.page_step_from(3, false, 50.0).unwrap(), 2);
    }
}

#[cfg(test)]
mod focused_anchor_tests {
    use super::VirtualExtentIndex;
    #[test]
    fn focused_row_anchor_keeps_its_screen_position_when_estimates_above_it_change() {
        let extents = VirtualExtentIndex::new(36.0);
        extents.set_fixed(100, 36.0).unwrap();
        let anchor = extents.anchor_at(25, 756.0).unwrap();
        extents
            .rebuild_precomputed(100, |i| Ok(if i < 25 { 64.0 } else { 184.0 }))
            .unwrap();
        assert_eq!(extents.restore_anchor(anchor), 1456.0);
        assert_eq!(
            extents.item(25).unwrap().0 - extents.restore_anchor(anchor),
            144.0
        );
        assert!(extents.anchor_at(100, 0.0).is_none());
        assert_eq!(
            extents.ensure_visible(25, 1228.0, 408.0),
            Some(1376.0),
            "a row growing at the lower edge also needs its corrected bottom revealed"
        );
    }
}
