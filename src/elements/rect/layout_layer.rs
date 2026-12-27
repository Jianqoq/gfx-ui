use super::{Rect, RectPixelSnapGrid};
use crate::{
    build::{Recording, RecordingResultExt},
    core::RenderCtx,
    elements::pixel_snap::PixelSnapPlan,
    rendering::{
        FractionalLayoutLayer, FractionalPaintComposition,
        backend::kurbo::{Affine, Rect as KurboRect},
    },
};

pub(super) struct LayoutLayer {
    pub(super) enabled: bool,
    sampling: FractionalLayoutLayer,
}

impl Default for LayoutLayer {
    fn default() -> Self {
        Self {
            enabled: true,
            sampling: FractionalLayoutLayer::default(),
        }
    }
}

impl Rect {
    pub(super) fn paint_surface(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        plan: PixelSnapPlan,
    ) -> Recording {
        let scene = self
            .cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?;
        let base = &self.props.base;
        let participates = self.layout_group.is_some() || ctx.deferred_layout.is_some();
        let hit = participates
            .then(|| ctx.layout_hit_bounds(self.id, base))
            .flatten();
        let destination_effect = self.props.liquid_glass_enabled
            || self.backdrop_delegated
            || self.props.backdrop_blur.is_some()
            || self.props.backdrop_saturation.is_some();
        let composition = if destination_effect {
            FractionalPaintComposition::Barrier
        } else if let Some(owner) = self.layout_group {
            FractionalPaintComposition::Related {
                owner: owner.retained(0),
                layer: self.id.retained(6),
            }
        } else {
            FractionalPaintComposition::Join
        };
        let Some(layer) = self
            .layout_layer
            .as_deref_mut()
            .filter(|layer| layer.enabled)
        else {
            if participates
                && ctx
                    .defer_layout_leaf(
                        self.id.retained(1),
                        scene.canvas(),
                        plan.transform,
                        hit,
                        composition,
                    )
                    .recording()?
            {
                return Recording::Continue(());
            }
            return scene
                .append_to_transform(ctx, self.id, plan.transform)
                .recording();
        };
        if scene.is_empty() {
            return Recording::Continue(());
        }
        let companion = ctx.transform_drag_preview_affine(Affine::IDENTITY);
        let transform = companion * plan.transform;
        let [a, b, c, d, x, y] = transform.as_coeffs();
        let bounded_surface = !destination_effect
            && self.props.shadows.is_none()
            && self.props.ring.is_none()
            && self.props.outlines.is_none();
        if !bounded_surface
            || self.props.pixel_snap_grid != RectPixelSnapGrid::Layout
            || plan.grid.is_none()
            || [a, b, c, d] != [1., 0., 0., 1.]
            || companion.as_coeffs()[..4] != [1., 0., 0., 1.]
        {
            if participates
                && ctx
                    .defer_layout_leaf(
                        self.id.retained(1),
                        scene.canvas(),
                        plan.transform,
                        hit,
                        composition,
                    )
                    .recording()?
            {
                return Recording::Continue(());
            }
            return scene
                .append_to_transform(ctx, self.id, plan.transform)
                .recording();
        }

        let (width, height) = plan.size(self.props.base.get_size());
        let bounds = KurboRect::new(x, y, x + f64::from(width), y + f64::from(height));
        let id = self.id;
        if ctx.deferred_layout.is_some()
            && ctx
                .defer_layout_leaf(
                    id.retained(1),
                    scene.canvas(),
                    plan.transform,
                    hit,
                    FractionalPaintComposition::Isolated {
                        layer: id.retained(5),
                        origin: bounds.origin(),
                    },
                )
                .recording()?
        {
            return Recording::Continue(());
        }
        layer.sampling.record(
            ctx,
            id.retained(5),
            bounds,
            bounds.origin(),
            |ctx, shift| {
                scene
                    .append_to_transform(ctx, id, Affine::translate(shift) * plan.transform)
                    .recording()
            },
        )
    }
}
