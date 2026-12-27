//! Height configuration validates authored inputs before replacing the accepted cache policy.
use super::{ItemHeightPolicy, RowHeightMeasurer, VirtualList};
#[cfg(test)]
use gfx_ui::var::StateCell;
use gfx_ui::{build::Widget, layout::StyleExt};
#[cfg(test)]
use std::rc::Rc;

fn validate(height: f32) -> anyhow::Result<()> {
    anyhow::ensure!(
        height.is_finite() && height >= 1.0,
        "VirtualList item height must be finite and at least one logical pixel, got {height}"
    );
    Ok(())
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    fn set_item_height_policy(
        &mut self,
        policy: ItemHeightPolicy,
        measurer: Option<RowHeightMeasurer<Row>>,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        drop(self.binding.measurement.take());
        self.item_height = policy;
        self.row_height_measurer = measurer;
        self.refresh_height_source();
        self.last_measurement_width = None;
        self.height_dirty.set(true);
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
    }

    /// Set the fixed O(1) height policy without allocating per-item height storage.
    pub fn item_height(&mut self, height: f32) -> anyhow::Result<&mut Self> {
        validate(height)?;
        self.set_item_height_policy(ItemHeightPolicy::Fixed(height), None)
    }

    /// Resolve every item's finite height of at least one pixel on each source invalidation.
    /// Typed `items(...).item_height_by(...)` enables incremental keyed-row height caching.
    #[cfg(test)]
    pub fn item_height_by(
        &mut self,
        height: impl Fn(usize) -> f32 + 'static,
    ) -> anyhow::Result<&mut Self> {
        self.set_item_height_policy(
            ItemHeightPolicy::Precomputed {
                resolve: Rc::new(move |index| Ok(height(index))),
                incremental: false,
            },
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn item_height_by_rows(
        &mut self,
        height: impl Fn(usize) -> anyhow::Result<f32> + 'static,
    ) -> anyhow::Result<&mut Self> {
        self.set_item_height_policy(
            ItemHeightPolicy::Precomputed {
                resolve: Rc::new(height),
                incremental: true,
            },
            None,
        )
    }

    /// Measure resident rows intrinsically; unmaterialized rows use the validated estimate.
    #[cfg(test)]
    pub fn measured_item_height(&mut self, estimate: f32) -> anyhow::Result<&mut Self> {
        validate(estimate)?;
        self.set_item_height_policy(ItemHeightPolicy::Measured { estimate }, None)
    }

    #[cfg(test)]
    pub(crate) fn watch_measurement_invalidate<V: Copy + 'static>(
        &mut self,
        source: &StateCell<V>,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        let owner = Rc::downgrade(&self.binding);
        let height_dirty = self.height_dirty.clone();
        let rows_dirty = self.rows_dirty.clone();
        let redraw = self.bg.get_base().get_redraw_signal();
        self.binding
            .measurement
            .borrow_mut()
            .push(source.watch(move |_| {
                if owner.upgrade().is_some_and(|owner| owner.is_live()) {
                    height_dirty.set(true);
                    rows_dirty.set(true);
                    redraw.set(true);
                }
            }));
        Ok(self)
    }
}
