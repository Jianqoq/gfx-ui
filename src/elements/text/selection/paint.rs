//! Selection keeps local line boxes and shares glyph paint's affine. Reusing a separate
//! retained slot avoids replacing the glyph scene when only the user's selection changes.
use super::TextSelectionHandle;
use crate::{
    Brush,
    core::RenderCtx,
    elements::{rect::render_rect_at, scene_cache::CachedScene},
    ids::ElementId,
    props::RectProps,
    rendering::backend::kurbo::{Affine, Rect},
    text::TextOverflow,
    utils::brush::sync_image_brush,
};
pub(crate) struct SelectionPaint {
    props: RectProps,
    scene: CachedScene,
    rects: Vec<(f32, f32, f32, f32)>,
    brush: Option<Brush>,
}
impl SelectionPaint {
    pub(crate) fn new(handle: &TextSelectionHandle) -> Self {
        let mut props = RectProps::default();
        props.bind_brush_state(&handle.color_state());
        Self {
            props,
            scene: CachedScene::new(1.),
            rects: Vec::new(),
            brush: None,
        }
    }
    pub(crate) fn record(
        &mut self,
        handle: &TextSelectionHandle,
        ctx: &mut RenderCtx<'_>,
        id: ElementId,
        content: Rect,
        transform: Affine,
        overflow: TextOverflow,
    ) -> crate::errors::Result<()> {
        let mut rects = handle.local_rects();
        if overflow == TextOverflow::Clip {
            rects = rects
                .into_iter()
                .filter_map(|(x, y, w, h)| {
                    let rect = Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + w),
                        f64::from(y + h),
                    )
                    .intersect(content);
                    (rect.width() > 0. && rect.height() > 0.).then_some((
                        rect.x0 as f32,
                        rect.y0 as f32,
                        rect.width() as f32,
                        rect.height() as f32,
                    ))
                })
                .collect();
        }
        let brush = handle.color_state().get_ref().clone();
        let rebuild = !self.scene.is_ready_for(ctx.target_canvas.scale_factor())
            || self.rects != rects
            || self.brush.as_ref() != Some(&brush);
        if rebuild || ctx.renderer_resources_are_fresh() {
            sync_image_brush(ctx.renderer, &brush)?;
        }
        if rebuild {
            let props = &mut self.props;
            self.scene.rebuild_with_size(
                content.width() as f32,
                content.height() as f32,
                ctx.target_canvas.scale_factor(),
                |scene| {
                    for &(x, y, w, h) in &rects {
                        props.set_global_pos(x, y);
                        props.set_size(w, h);
                        render_rect_at(props, true, scene, x, y, false)?;
                    }
                    Ok(())
                },
            )?;
            self.rects = rects;
            self.brush = Some(brush);
        }
        self.scene
            .prepared(ctx.target_canvas.scale_factor())?
            .append_to_transform_slot(ctx, id, 2, transform)
    }
}
