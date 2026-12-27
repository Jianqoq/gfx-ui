//! Logical reveal intent survives until current extents and the owning viewport are committed.
use std::rc::Rc;

use gfx_ui::{build::Widget, layout::StyleExt};

pub(crate) struct IndexRevealRequest {
    pub(crate) index: usize,
}

pub(crate) trait IndexReveal {
    fn pending(&self) -> Option<Rc<IndexRevealRequest>>;
    fn consume(&self, request: &Rc<IndexRevealRequest>);
}

impl<Row: Widget + StyleExt> super::VirtualList<Row> {
    pub(super) fn reveal_offset(&self, viewport: f32) -> Option<f32> {
        if viewport <= 0.0 {
            return None;
        }
        let reveal = self.binding.index_reveal.borrow().clone()?;
        let request = reveal.pending()?;
        self.extent_index
            .ensure_visible(request.index, self.scroll.as_ref()?.offset().1, viewport)
    }

    pub(super) fn finish_index_reveal(
        &mut self,
        ctx: &mut gfx_ui::scene::scene_ctx::SceneCtx<'_>,
        viewport: f32,
    ) -> anyhow::Result<()> {
        let Some(reveal) = self.binding.index_reveal.borrow().clone() else {
            return Ok(());
        };
        let Some(request) = reveal.pending() else {
            return Ok(());
        };
        // Binders and measurements may have invalidated the very extents used by this pass.
        // Keep the logical intent until a same-frame retry has committed their actual geometry.
        if viewport <= 0.0 || !self.layout_visible {
            return Ok(());
        }
        if self.items_dirty.get() || self.height_dirty.get() || self.rows_dirty.get() {
            ctx.request_redraw();
            return Ok(());
        }
        let current = self.scroll_controller()?.offset().1;
        if let Some(offset) = self
            .extent_index
            .ensure_visible(request.index, current, viewport)
        {
            if offset != current {
                // Re-resolve the logical request next pass; caching this number separately
                // would let a cancelled intent replay an obsolete offset.
                ctx.request_redraw();
            } else {
                reveal.consume(&request);
            }
        }
        Ok(())
    }
}
