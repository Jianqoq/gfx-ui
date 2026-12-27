//! Paint-only alpha shared by a retained native root and all of its ordinary descendants.
use super::retained_layer_revision::RetainedLayerRevision;
use crate::{
    core::RenderCtx,
    rendering::backend::{RetainedLayerDescriptor, RetainedNodeId},
    var::{StateCell, WatchHandle},
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

// An independent owner namespace leaves arbitrary CanvasLayerId values and Motion slots free.
static NEXT_OPACITY: AtomicU32 = AtomicU32::new(0);
const OPACITY_OWNER: u64 = u64::MAX - 2;

pub(super) struct SubtreeOpacity {
    id: RetainedNodeId,
    source: StateCell<f32>,
    _watch: WatchHandle,
    revision: RetainedLayerRevision<1>,
    depth: usize,
    opened: bool,
}

impl SubtreeOpacity {
    pub fn bind(
        slot: &mut Option<Box<Self>>,
        source: Option<&StateCell<f32>>,
        redraw: &Rc<Cell<bool>>,
    ) -> crate::errors::Result<()> {
        if slot.as_ref().is_some_and(|scope| scope.depth != 0) {
            return Err(
                anyhow::anyhow!("Cannot replace widget opacity during its presentation").into(),
            );
        }
        if let Some(source) = source {
            Self::validate(source.get_val())?;
            let signal = Rc::downgrade(redraw);
            let watch = source.watch(move |_| {
                if let Some(signal) = signal.upgrade() {
                    signal.set(true);
                }
            });
            if let Some(scope) = slot {
                scope.source = source.clone();
                scope._watch = watch;
            } else {
                let index = NEXT_OPACITY
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |index| {
                        index.checked_add(1)
                    })
                    .map_err(|_| anyhow::anyhow!("Widget opacity identities exhausted"))?;
                *slot = Some(Box::new(Self {
                    id: RetainedNodeId::new(OPACITY_OWNER, index),
                    source: source.clone(),
                    _watch: watch,
                    revision: RetainedLayerRevision::new(),
                    depth: 0,
                    opened: false,
                }));
            }
        } else if slot.take().is_none() {
            return Ok(());
        }
        redraw.set(true);
        Ok(())
    }

    pub(super) fn needs_group(&self) -> bool {
        let alpha = self.source.get_val();
        alpha < 1.0 || !alpha.is_finite()
    }

    fn validate(alpha: f32) -> anyhow::Result<f32> {
        anyhow::ensure!(alpha.is_finite(), "Widget subtree opacity must be finite");
        Ok(alpha.clamp(0.0, 1.0))
    }

    pub fn begin(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        if self.depth == 0 {
            let opacity = Self::validate(self.source.get_val())?;
            if opacity < 1.0 {
                let revision = self.revision.update([opacity.to_bits()]);
                if !ctx.begin_retained_layer(
                    self.id,
                    revision,
                    RetainedLayerDescriptor::OpacityGroup { opacity },
                )? {
                    ctx.target_canvas.push_opacity_group(opacity);
                }
                self.opened = true;
            }
        }
        // A generated alias, its wrapped widget, and the window root may all enter the
        // same physical scope. The descendants still participate in one paint operation.
        self.depth += 1;
        Ok(())
    }

    pub fn end(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.depth -= 1;
        if self.depth == 0
            && std::mem::take(&mut self.opened)
            && !ctx.end_retained_layer(self.id)?
        {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}
