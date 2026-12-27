//! Sample a completed premultiplied layer at the phase of its raster origin.
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    build::{Recording, RecordingResultExt, RecordingScopeExt},
    core::RenderCtx,
    rendering::backend::{
        Filter, Radius, Region, RetainedLayerDescriptor, RetainedNodeId, ShaderInput,
        ShaderProgram, ShaderSources,
        kurbo::{Point, Rect, Vec2},
    },
};

mod batch;
pub use batch::{FractionalLayoutBatch, FractionalPaintChunk, FractionalPaintComposition};

/// Reuse the filter and its retained revision for one bounded paint layer.
///
/// The owner supplies an independent raster origin and the actual paint bounds. A shared
/// layer can therefore keep the same paint geometry when its membership changes its origin.
#[derive(Default)]
pub struct FractionalLayoutLayer {
    revision: Option<([u32; 11], u64)>,
    sample: Option<([u32; 3], Filter)>,
}

#[derive(Clone, Copy)]
struct Phase {
    source_shift: Vec2,
    region: Rect,
}

impl Phase {
    fn new(bounds: Rect, origin: Point, scale: f32) -> Option<Self> {
        if scale == scale.floor()
            || !scale.recip().is_finite()
            || !bounds.is_finite()
            || bounds.width() <= 0.
            || bounds.height() <= 0.
            || !origin.is_finite()
        {
            return None;
        }
        let scale = f64::from(scale);

        // Layer bounds are integral in layout space. Rasterize at the lower backing pixel and
        // return the leftover phase after the group's premultiplied paint has been composited.
        let fraction = |logical: f64| {
            let backing = logical.floor() * scale;
            (backing - backing.floor()) / scale
        };
        let source_shift = Vec2::new(-fraction(origin.x), -fraction(origin.y));
        if source_shift == Vec2::ZERO {
            return None;
        }

        let low = |logical: f64| ((logical * scale).floor() - 1.) / scale;
        let high = |logical: f64| ((logical * scale).ceil() + 1.) / scale;
        let region = Rect::new(
            low(bounds.x0 + source_shift.x),
            low(bounds.y0 + source_shift.y),
            high(bounds.x1),
            high(bounds.y1),
        );
        Some(Self {
            source_shift,
            region,
        })
    }
}

thread_local! {
    static SAMPLE: ShaderProgram = ShaderProgram::new(
        ShaderSources {
            hlsl: Some(include_str!("layout_layer/sample.hlsl").into()),
            metal: Some(include_str!("layout_layer/sample.metal").into()),
        },
        "sample",
        ShaderInput::Sampled { radius: 1. },
        4,
    )
    .expect("valid embedded layout sampling shader");
}

impl FractionalLayoutLayer {
    /// Sample an isolated group of draws once.
    ///
    /// The origin and nonempty paint bounds are in the target canvas's logical coordinate
    /// space, after presentation transforms. The origin is fitted to whole layout pixels.
    /// The callback applies the supplied offset to
    /// its source paint in that same space. Apply any external clip to the resulting layer.
    /// The callback receives zero and draws directly when the backing origin is integral.
    /// Use a stable retained layer id and keep the callback's child ids distinct from it.
    pub fn record(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        id: RetainedNodeId,
        paint_bounds: Rect,
        layer_origin: Point,
        draw: impl FnOnce(&mut RenderCtx<'_>, Vec2) -> Recording,
    ) -> Recording {
        let scale = ctx.target_canvas.scale_factor();
        let Some(phase) = Phase::new(paint_bounds, layer_origin, scale) else {
            return draw(ctx, Vec2::ZERO);
        };
        let shift = phase.source_shift;
        let sample_key = [
            (shift.x as f32).to_bits(),
            (shift.y as f32).to_bits(),
            scale.to_bits(),
        ];
        if self
            .sample
            .as_ref()
            .is_none_or(|(previous, _)| *previous != sample_key)
        {
            let filter = SAMPLE
                .with(|program| program.filter([sample_key[0], sample_key[1], 0, 0]))
                // Even at a backing scale below one, reads stay inside one physical pixel.
                .and_then(|pipeline| pipeline.with_input_radius(scale.recip()))
                .map_err(anyhow::Error::new)
                .recording()?;
            self.sample = Some((sample_key, filter.into()));
        }
        let filter = self.sample.as_ref().unwrap().1.clone();
        let rect = phase.region;
        let mut signature = [0; 11];
        for (pos, words) in [rect.x0, rect.y0, rect.x1, rect.y1]
            .into_iter()
            .zip(signature[..8].as_chunks_mut::<2>().0.iter_mut())
        {
            let bits = pos.to_bits();
            words.copy_from_slice(&[bits as u32, (bits >> 32) as u32]);
        }
        signature[8..].copy_from_slice(&sample_key);
        // A batch may forget a layer during immediate capture or an unpresented frame.
        // A fresh descriptor must never alias a revision still held by the retained window.
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(0);
        let revision = match self.revision {
            Some((previous, revision)) if previous == signature => revision,
            _ => {
                let revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
                self.revision = Some((signature, revision));
                revision
            }
        };
        let region = Region::rect(rect, Radius::ZERO);
        let retained = ctx
            .begin_retained_layer(
                id,
                revision,
                RetainedLayerDescriptor::Filter {
                    filter: filter.clone(),
                    sample_region: region.clone(),
                },
            )
            .recording()?;
        if !retained {
            ctx.target_canvas.push_filter_layer(filter, region);
        }
        draw(ctx, shift).finish_scope(|| {
            if retained {
                ctx.end_retained_layer(id)?;
            } else {
                ctx.target_canvas.pop_layer();
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integral_backing_origins_keep_the_direct_raster() {
        let bounds = Rect::new(70.6, 4., 121.6, 21.);
        for scale in [1., 1.5, 2.] {
            assert!(Phase::new(bounds, bounds.origin(), scale).is_none());
        }
    }

    #[test]
    fn source_raster_follows_the_layer_origin() {
        let bounds = Rect::new(70.6, 177., 121.6, 194.);
        let phase = Phase::new(bounds, bounds.origin(), 1.25).unwrap();
        assert_eq!(phase.source_shift, Vec2::new(-0.4, -0.2));
        assert!(phase.region.x0 < 70.2 && phase.region.x1 > 121.6);
        assert!(phase.region.y0 < 176.8 && phase.region.y1 > 194.);
    }

    #[test]
    fn shared_origin_is_independent_of_the_ink_bounds() {
        let bounds = Rect::new(16., 24., 36., 40.);
        assert!(Phase::new(bounds, bounds.origin(), 1.5).is_none());
        let grouped = Phase::new(bounds, Point::new(7., 9.), 1.5).unwrap();
        assert_eq!(grouped.source_shift, Vec2::new(-1. / 3., -1. / 3.));
        assert!(grouped.region.x0 < 16. && grouped.region.y0 < 24.);
        assert!(grouped.region.x1 > 36. && grouped.region.y1 > 40.);
    }

    #[test]
    fn negative_positions_floor_to_the_lower_device_pixel() {
        let bounds = Rect::new(-0.4, -1.8, 50.6, 15.2);
        let phase = Phase::new(bounds, bounds.origin(), 1.25).unwrap();
        assert_eq!(phase.source_shift, Vec2::new(-0.6, -0.4));
    }
}
