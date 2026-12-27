use std::rc::Rc;

use fxhash::{FxHashMap, FxHashSet};
use smallvec::{SmallVec, smallvec};

use super::FractionalLayoutLayer;
use crate::{
    build::{Recording, RecordingResultExt},
    core::RenderCtx,
    rendering::backend::{
        Canvas, RetainedNodeId,
        kurbo::{Affine, Point, Rect, Vec2},
    },
};

/// Participation in one ordered, opt-in paint scope.
#[derive(Clone, Copy)]
pub enum FractionalPaintComposition {
    /// Paint in place. Later paint can pass this chunk only when their coverage is disjoint.
    Direct,
    /// Paint in place and keep all later paint above this chunk. Use this for effects that
    /// sample or modify their destination beyond the chunk's own emitted geometry.
    Barrier,
    /// Start an independently sampled layer with a stable identity distinct from every chunk.
    Start(RetainedNodeId),
    /// Start or join a compatible earlier sample for the same owner.
    Related {
        owner: RetainedNodeId,
        layer: RetainedNodeId,
    },
    /// Sample this fragment independently at its authored origin.
    Isolated {
        layer: RetainedNodeId,
        origin: Point,
    },
    /// Share an earlier sampled layer if the painter order and coverage permit it.
    Join,
}

/// A fully recorded paint fragment in a single clip and compositing scope.
#[derive(Clone, Copy)]
pub struct FractionalPaintChunk<'a> {
    pub id: RetainedNodeId,
    pub canvas: &'a Rc<Canvas>,
    pub transform: Affine,
    /// Visible hit coverage, already clipped and in the target's logical coordinates.
    pub hit_bounds: Option<Rect>,
    pub composition: FractionalPaintComposition,
}

/// Place recorded fragments in shared sampled layers without replaying the widget traversal.
#[derive(Default)]
pub struct FractionalLayoutBatch {
    layers: FxHashMap<RetainedNodeId, FractionalLayoutLayer>,
    live_layers: FxHashSet<RetainedNodeId>,
    frame_active: bool,
}

impl FractionalLayoutBatch {
    pub(crate) fn begin_frame(&mut self) {
        self.live_layers.clear();
        self.frame_active = true;
    }

    pub(crate) fn end_frame(&mut self, recorded: bool) {
        if recorded {
            self.layers.retain(|id, _| self.live_layers.contains(id));
        }
        self.frame_active = false;
    }

    /// Replay the ordered chunks, merging joinable paint into compatible preceding layers.
    ///
    /// Chunks carry their complete local paint, use the target scale, and stay under a common
    /// external clip. The raster origin uses the union of visible hit coverage and recorded
    /// paint bounds. Filter allocation uses just the paint bounds. Keep destination-dependent
    /// effects as barriers. `max_uncovered_area` limits extra offscreen area in logical
    /// square pixels. Frames at integral scale use ordinary painter order without measuring ink.
    pub fn record(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        chunks: &[FractionalPaintChunk<'_>],
        max_uncovered_area: f64,
    ) -> Recording {
        let own_frame = !self.frame_active;
        if own_frame {
            self.begin_frame();
        }
        let result = self.record_section(ctx, chunks, max_uncovered_area);
        if own_frame {
            self.end_frame(result.is_continue());
        }
        result
    }

    fn record_section(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        chunks: &[FractionalPaintChunk<'_>],
        max_uncovered_area: f64,
    ) -> Recording {
        let scale = ctx.target_canvas.scale_factor();
        if scale == scale.floor()
            || ctx.drag_preview_companion_transform != Affine::IDENTITY
            || !chunks.iter().any(|chunk| {
                matches!(
                    chunk.composition,
                    FractionalPaintComposition::Start(_)
                        | FractionalPaintComposition::Related { .. }
                        | FractionalPaintComposition::Isolated { .. }
                )
            })
        {
            for chunk in chunks {
                chunk.record(ctx, Vec2::ZERO).recording()?;
            }
            return Recording::Continue(());
        }

        let groups = plan(chunks, max_uncovered_area, f64::from(scale));
        for group in groups {
            let paint = |ctx: &mut RenderCtx<'_>, shift| {
                for member in group.members.iter().copied() {
                    chunks[member].record(ctx, shift).recording()?;
                }
                Recording::Continue(())
            };
            if let (Some(id), Some(bounds), Some(coverage)) =
                (group.layer, group.paint, group.coverage)
            {
                self.live_layers.insert(id);
                self.layers.entry(id).or_default().record(
                    ctx,
                    id,
                    bounds,
                    group.origin.unwrap_or_else(|| coverage.origin()),
                    paint,
                )?;
            } else {
                paint(ctx, Vec2::ZERO)?;
            }
        }
        Recording::Continue(())
    }
}

impl FractionalPaintChunk<'_> {
    fn record(&self, ctx: &mut RenderCtx<'_>, shift: Vec2) -> crate::errors::Result<()> {
        ctx.append_cached_scene(
            self.id,
            self.canvas,
            Affine::translate(shift) * self.transform,
        )
    }
}

struct Group {
    members: SmallVec<[usize; 1]>,
    layer: Option<RetainedNodeId>,
    owner: Option<RetainedNodeId>,
    origin: Option<Point>,
    paint: Option<Rect>,
    coverage: Option<Rect>,
    barrier: bool,
}

fn plan(chunks: &[FractionalPaintChunk<'_>], max_uncovered: f64, scale: f64) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::with_capacity(chunks.len());
    let sampling_pixel = scale.recip();
    for (index, chunk) in chunks.iter().enumerate() {
        let paint = chunk
            .canvas
            .recorded_paint_bounds()
            .map(|bounds| chunk.transform.transform_rect_bbox(bounds));
        let coverage = union(paint, chunk.hit_bounds);
        let (layer, owner, origin) = match chunk.composition {
            FractionalPaintComposition::Start(layer) => (Some(layer), Some(layer), None),
            FractionalPaintComposition::Related { owner, layer } => {
                (Some(layer), Some(owner), None)
            }
            FractionalPaintComposition::Isolated { layer, origin } => {
                (Some(layer), None, Some(origin))
            }
            _ => (None, None, None),
        };
        if matches!(
            chunk.composition,
            FractionalPaintComposition::Join | FractionalPaintComposition::Related { .. }
        ) && let Some(coverage) = coverage
            && let Some(group) =
                find_destination(&mut groups, coverage, max_uncovered, sampling_pixel, owner)
        {
            group.members.push(index);
            group.paint = union(group.paint, paint);
            group.coverage = union(group.coverage, Some(coverage));
        } else {
            groups.push(Group {
                members: smallvec![index],
                layer,
                owner,
                origin,
                paint,
                coverage,
                barrier: matches!(chunk.composition, FractionalPaintComposition::Barrier),
            });
        }
    }
    groups
}

fn find_destination(
    groups: &mut [Group],
    coverage: Rect,
    max_uncovered: f64,
    sampling_pixel: f64,
    requested_owner: Option<RetainedNodeId>,
) -> Option<&mut Group> {
    // Later paint can move into a preceding surface only while it clears every intervening
    // surface. Include a backing pixel for the sample fringe where otherwise disjoint ink
    // could be reordered. Absolute barriers also protect effects dependent on past paint.
    let sampling_coverage = coverage.inflate(sampling_pixel, sampling_pixel);
    for group in groups.iter_mut().rev() {
        if group.barrier {
            break;
        }
        if let Some(previous) = group.coverage {
            let combined = previous.union(coverage);
            if group.owner.is_some()
                && requested_owner.is_none_or(|owner| group.owner == Some(owner))
                && combined.area() - previous.area() - coverage.area() <= max_uncovered
            {
                return Some(group);
            }
            if sampling_coverage.intersect(previous).area() > 0. {
                break;
            }
        }
    }
    None
}

fn union(left: Option<Rect>, right: Option<Rect>) -> Option<Rect> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.union(right)),
        (bounds, None) | (None, bounds) => bounds,
    }
}

#[cfg(test)]
mod tests;
