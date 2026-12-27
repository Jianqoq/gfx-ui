//! Collect the cached leaves following an opt-in fractional sample in ordinary painter order.
use std::{mem, rc::Rc};

use super::RenderCtx;
use crate::{
    build::{Recording, RecordingResultExt},
    errors::{AppError, Result},
    ids::ElementId,
    interaction::PointerEvents,
    layout::LayoutTree,
    rendering::{
        FractionalLayoutBatch, FractionalPaintChunk, FractionalPaintComposition,
        backend::{
            Canvas, RetainedNodeId,
            kurbo::{Affine, Rect},
        },
        recording::RecordingStop,
    },
    scene::scene::Flags,
};

// The compositor grows the permitted unused area with the square of the backing
// scale. A fixed layout-area budget rejects nearby paint on fractional displays.
pub(crate) fn max_uncovered_area(scale: f32) -> f64 {
    let scale = f64::from(scale);
    10_000. * scale * scale
}

pub(crate) struct LayoutPaintContext<'a> {
    pub(crate) batch: &'a mut FractionalLayoutBatch,
    pub(crate) tree: &'a LayoutTree,
    pub(crate) flags: &'a rustc_hash::FxHashMap<ElementId, Flags>,
}

impl LayoutPaintContext<'_> {
    fn pointer_target(&self, id: ElementId, authored: PointerEvents) -> bool {
        if authored != PointerEvents::Inherit {
            return authored == PointerEvents::Auto;
        }
        let mut current = id;
        while !self.tree.is_window_layout_root(current) {
            let Some(parent) = self.tree.node(current).ok().and_then(|node| node.parent()) else {
                break;
            };
            current = parent.id();
            if let Some(flags) = self.flags.get(&current) {
                let policy = flags.pointer_events();
                if policy != PointerEvents::Inherit {
                    return policy == PointerEvents::Auto;
                }
            }
        }
        true
    }
}

pub(crate) struct DeferredLayoutPaint {
    before: Canvas,
    items: Vec<Leaf>,
}

struct Leaf {
    id: RetainedNodeId,
    canvas: Option<Rc<Canvas>>,
    transform: Affine,
    hit: Option<Rect>,
    composition: FractionalPaintComposition,
}

impl RenderCtx<'_> {
    /// A recorded leaf can join the current open layout group. A related seed opens a
    /// collection scope lazily. Only complete local canvases enter this path.
    pub(crate) fn defer_layout_leaf(
        &mut self,
        id: RetainedNodeId,
        canvas: Option<&Rc<Canvas>>,
        transform: Affine,
        hit: Option<Rect>,
        composition: FractionalPaintComposition,
    ) -> Result<bool> {
        let related = matches!(composition, FractionalPaintComposition::Related { .. });
        if self.deferred_layout.is_none() && !related {
            return Ok(false);
        }
        if self.deferred_layout.is_some() && canvas_has_recording(self.target_canvas) {
            self.flush_deferred_layout()?;
            // A directly authored open Canvas group owns its local coordinate and painter order.
            if self.deferred_layout.is_some() {
                return Ok(false);
            }
        }
        if self.deferred_layout.is_none() {
            let scale = self.target_canvas.scale_factor();
            if !related
                || scale == scale.floor()
                || self.layout_paint_context.is_none()
                || self.drag_preview_companion_transform != Affine::IDENTITY
                || self.rendering_drag_preview
            {
                return Ok(false);
            }
            let surface = self.target_canvas.surface();
            let before = mem::replace(self.target_canvas, Canvas::with_surface(surface));
            self.deferred_layout = Some(DeferredLayoutPaint {
                before,
                items: Vec::new(),
            });
        }
        let pending = self
            .deferred_layout
            .as_mut()
            .expect("started fractional recording");
        if canvas.is_some() || hit.is_some() {
            pending.items.push(Leaf {
                id,
                canvas: canvas.cloned(),
                transform,
                hit,
                composition,
            });
        }
        Ok(true)
    }

    /// Flush before crossing an authored visual boundary. In an immediate Canvas, a
    /// directly authored layer can be open without passing through RenderCtx. Retain
    /// that scratch canvas until the caller closes it, with the earlier batch replayed
    /// into the prefix exactly once.
    pub(crate) fn flush_deferred_layout(&mut self) -> Result<()> {
        let Some(pending) = self.deferred_layout.take() else {
            return Ok(());
        };
        let direct = mem::replace(self.target_canvas, pending.before);
        let scope = self
            .layout_paint_context
            .take()
            .expect("fractional batch owner");
        let result = if pending.items.is_empty() {
            Recording::Continue(())
        } else {
            let empty = Rc::new(Canvas::with_surface(self.target_canvas.surface()));
            let chunks: Vec<_> = pending
                .items
                .iter()
                .map(|leaf| FractionalPaintChunk {
                    id: leaf.id,
                    canvas: leaf.canvas.as_ref().unwrap_or(&empty),
                    transform: leaf.transform,
                    hit_bounds: leaf.hit,
                    composition: leaf.composition,
                })
                .collect();
            let budget = max_uncovered_area(self.target_canvas.scale_factor());
            scope.batch.record(self, &chunks, budget)
        };
        self.layout_paint_context = Some(scope);
        match result {
            Recording::Continue(()) => {
                if !direct.is_closed_for_append() {
                    let before = mem::replace(self.target_canvas, direct);
                    self.deferred_layout = Some(DeferredLayoutPaint {
                        before,
                        items: Vec::new(),
                    });
                } else if canvas_has_recording(&direct) {
                    self.target_canvas.append(&direct, (0., 0.));
                }
                Ok(())
            }
            Recording::Break(RecordingStop::Error(error)) => Err(error),
            Recording::Break(RecordingStop::Retry(reason)) => Err(AppError::RetainedFrame(
                format!("frozen layout paint requested a retry: {reason:?}"),
            )),
        }
    }

    pub(crate) fn finish_layout_paint(&mut self, result: Recording) -> Recording {
        if result.is_continue() {
            self.flush_deferred_layout().recording()?;
            if self.deferred_layout.is_some() {
                return Err(AppError::RetainedFrame(
                    "unclosed direct layer in layout paint".into(),
                ))
                .recording();
            }
        } else if let Some(pending) = self.deferred_layout.take() {
            *self.target_canvas = pending.before;
        }
        result
    }

    pub(crate) fn layout_hit_bounds(
        &self,
        id: ElementId,
        base: &crate::elements::base::ElementBase,
    ) -> Option<Rect> {
        let scope = self.layout_paint_context.as_ref()?;
        if !scope.pointer_target(id, base.pointer_events()) {
            return None;
        }
        let (width, height) = base.get_size();
        let mut bounds = base.world_transform().transform_rect_bbox(Rect::new(
            0.,
            0.,
            width.into(),
            height.into(),
        ));
        for clip in std::iter::successors(base.positioning_clips.as_deref(), |clip| {
            clip.outer.as_deref()
        }) {
            if !clip.mask.has_hit_area {
                return None;
            }
            let region = &clip.mask.region.region;
            let x = f64::from(region.x);
            let y = f64::from(region.y);
            bounds = bounds.intersect(region.transform.transform_rect_bbox(Rect::new(
                x,
                y,
                x + f64::from(region.width),
                y + f64::from(region.height),
            )));
        }
        (bounds.is_finite() && bounds.width() > 0. && bounds.height() > 0.).then_some(bounds)
    }
}

fn canvas_has_recording(canvas: &Canvas) -> bool {
    canvas.draw_count() != 0
        || !canvas.is_closed_for_append()
        || canvas.recorded_paint_bounds().is_some()
}
