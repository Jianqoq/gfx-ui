//! Geometry shared by layout, scroll anchoring and accessibility in the inspector tree.
#[derive(Clone, Copy)]
pub(super) struct RowExtents {
    count: usize,
    pub(super) height: f32,
}

impl RowExtents {
    pub(super) fn empty() -> Self {
        Self {
            count: 0,
            height: super::DEFAULT_ITEM_HEIGHT,
        }
    }

    pub(super) fn new(count: usize, height: f32) -> anyhow::Result<Self> {
        let rows = Self { count, height };
        anyhow::ensure!(
            rows.total().is_finite(),
            "virtual item height sum overflowed for {count} fixed-height items"
        );
        Ok(rows)
    }

    pub(super) fn total(self) -> f32 {
        self.count as f32 * self.height
    }

    pub(super) fn offset(self, index: usize) -> Option<f32> {
        (index < self.count).then_some(index as f32 * self.height)
    }

    pub(super) fn visible_range(self, buffer: usize, offset: f32, viewport: f32) -> (usize, usize) {
        let offset = offset.clamp(0.0, (self.total() - viewport).max(0.0));
        let first = (offset / self.height).floor() as usize;
        let end = ((offset + viewport) / self.height).ceil() as usize;
        let start = first.saturating_sub(buffer).min(self.count);
        (start, end.saturating_add(buffer).min(self.count).max(start))
    }

    pub(super) fn restore_offset(self, previous: Self, offset: f32) -> Option<f32> {
        let (first, _) = previous.visible_range(0, offset, 1.0);
        let index = first.min(previous.count.checked_sub(1)?);
        let within = (offset - previous.offset(index)?).clamp(0.0, previous.height);
        let row = index.min(self.count.saturating_sub(1));
        Some(
            self.offset(row)
                .map_or(0.0, |top| top + within.min(self.height)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_extents_keep_constant_time_geometry_and_boundary_semantics() {
        let rows = RowExtents::new(100, 20.0).unwrap();
        assert_eq!(rows.total(), 2_000.0);
        assert_eq!(rows.offset(5), Some(100.0));
        assert_eq!(rows.offset(100), None);
        assert_eq!(rows.visible_range(2, 100.0, 60.0), (3, 10));
        assert_eq!(rows.visible_range(1, 101.0, 60.0), (4, 10));
        assert_eq!(rows.visible_range(1, 2_500.0, 40.0), (97, 100));
        assert_eq!(RowExtents::empty().visible_range(1, 20.0, 80.0), (0, 0));
        assert!(RowExtents::new(2, f32::MAX).is_err());
    }
}
