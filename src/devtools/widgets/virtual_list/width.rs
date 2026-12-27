//! Horizontal extent and row sizing are mutually exclusive policies, sampled once per layout.
use gfx_ui::{build::Widget, layout::StyleExt, var::StateCell};
#[cfg(test)]
use std::rc::Rc;

use super::VirtualList;

pub(super) enum WidthPolicy {
    Viewport,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Keep the complete tested horizontal extent policy mapping."
        )
    )]
    Fixed(f32),
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Keep the complete tested horizontal extent policy mapping."
        )
    )]
    Bound(StateCell<f32>),
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Keep the complete tested horizontal extent policy mapping."
        )
    )]
    Content(StateCell<f32>),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ResolvedWidth {
    pub(super) content: Option<f32>,
    pub(super) row: Option<f32>,
}

fn validate(width: f32) -> anyhow::Result<f32> {
    anyhow::ensure!(
        width.is_finite() && width >= 0.0,
        "VirtualList width must be finite and nonnegative, got {width}"
    );
    Ok(width)
}

impl WidthPolicy {
    pub(super) fn resolve(&self, viewport: Option<f32>) -> anyhow::Result<ResolvedWidth> {
        let (content, row) = match self {
            Self::Viewport => (viewport, None),
            Self::Fixed(width) => (Some(*width), Some(*width)),
            Self::Bound(width) => {
                let width = validate(width.get_val())?;
                (Some(width), Some(width))
            }
            Self::Content(width) => (Some(validate(width.get_val())?), None),
        };
        Ok(ResolvedWidth { content, row })
    }
}

impl<Row: Widget + StyleExt> VirtualList<Row> {
    /// Give every pooled row the same finite, nonnegative logical width, including zero.
    #[cfg(test)]
    pub fn item_width(&mut self, width: f32) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        let width = validate(width)?;
        drop(self.binding.width.take());
        self.width = WidthPolicy::Fixed(width);
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
    }

    /// Bind both the horizontal content extent and the width of each pooled row.
    #[cfg(test)]
    pub fn bind_item_width(&mut self, width: &StateCell<f32>) -> anyhow::Result<&mut Self> {
        self.bind_width(width, false)
    }

    /// Bind the scroll extent while rows remain viewport-wide and position their own columns.
    #[cfg(test)]
    pub fn bind_content_width(&mut self, width: &StateCell<f32>) -> anyhow::Result<&mut Self> {
        self.bind_width(width, true)
    }

    #[cfg(test)]
    fn bind_width(
        &mut self,
        width: &StateCell<f32>,
        content_only: bool,
    ) -> anyhow::Result<&mut Self> {
        self.binding.ensure_live()?;
        validate(width.get_val())?;
        let owner = Rc::downgrade(&self.binding);
        let dirty = self.rows_dirty.clone();
        let redraw = self.bg.get_base().get_redraw_signal();
        let watch = width.watch(move |_| {
            if owner.upgrade().is_some_and(|owner| owner.is_live()) {
                if !content_only {
                    dirty.set(true);
                }
                redraw.set(true);
            }
        });
        self.width = if content_only {
            WidthPolicy::Content(width.clone())
        } else {
            WidthPolicy::Bound(width.clone())
        };
        drop(self.binding.width.replace(watch));
        self.rows_dirty.set(true);
        self.bg.get_base().request_redraw();
        Ok(self)
    }
}
