//! Commit source height changes before row layout and restore the viewport extent anchor.

impl<Row: gfx_ui::build::Widget + gfx_ui::layout::StyleExt> super::VirtualList<Row> {
    pub(super) fn refresh_height_source(&mut self) {
        let source = match self.item_height {
            super::ItemHeightPolicy::Precomputed {
                incremental: true, ..
            }
            | super::ItemHeightPolicy::Measured { .. } => self
                .height_source_factory
                .as_ref()
                .map(|make| Box::new(make())),
            _ => None,
        };
        drop(self.binding.heights.replace(source));
    }

    pub(super) fn sync_extents(&mut self, source_changed: bool) -> gfx_ui::errors::Result<()> {
        let count = self.item_count();
        let height_changed = self.height_dirty.get();
        if !source_changed && !height_changed && self.extent_index.count() == count {
            return Ok(());
        }
        let current_offset = self.scroll_offset()?.1;
        let anchor = if self.requested_scroll_offset.get().is_none() {
            self.scroll_anchor(self.pending_scroll_offset.unwrap_or(current_offset))
        } else {
            None
        };
        let changed = match &self.item_height {
            super::ItemHeightPolicy::Fixed(height) => {
                self.extent_index.set_fixed(count, *height)?;
                height_changed
            }
            super::ItemHeightPolicy::Precomputed { resolve, .. } => {
                if let Some(source) = &mut *self.binding.heights.borrow_mut() {
                    source.sync_precomputed(
                        &self.extent_index,
                        count,
                        resolve.as_ref(),
                        height_changed,
                    )?
                } else {
                    self.extent_index
                        .rebuild_precomputed(count, |index| resolve(index))?;
                    true
                }
            }
            super::ItemHeightPolicy::Measured { estimate } => {
                if let Some(source) = &mut *self.binding.heights.borrow_mut() {
                    source.sync_measured(&self.extent_index, count, *estimate, height_changed)?
                } else {
                    self.extent_index.reset_measured(count, *estimate)?;
                    true
                }
            }
        };
        if changed {
            self.rows_dirty.set(true);
            self.pending_scroll_offset = anchor.map(|anchor| self.restore_scroll_anchor(anchor));
        }
        self.height_dirty.set(false);
        Ok(())
    }
}
