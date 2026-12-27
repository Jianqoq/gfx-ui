use crate::build::{Recording, RecordingStop};
use std::rc::Rc;

use crate::{
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::base::ElementBase,
    hit_test::result::HitTestEntry,
    ids::ElementId,
    interaction::{hit_test::shape::Shape, spatial_index::ClipRegion},
    layout::{layout::StyleExt, layout_style::Style},
    props::BorderRadius,
    scene::scene_ctx::SceneCtx,
    utils::scene::update_scene,
    var::VarCellArg,
};
use peniko::kurbo::Affine;

#[derive(macros::WidgetTrace)]
pub struct Empty {
    id: ElementId,
    style: Style,
    base: ElementBase,
}

impl Empty {
    /// Applies an element-local affine after the Taffy layout translation.
    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.base
            .set_transform(self.id(), Self::POSITION_DIRTY, transform);
        self
    }
}

impl StyleExt for Empty {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
    fn style(&self) -> &Style {
        &self.style
    }
}
impl Widget for Empty {
    fn root(&self) -> &impl Widget {
        self
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self
    }
    fn id(&self) -> ElementId {
        self.id
    }
    fn get_base(&self) -> &ElementBase {
        &self.base
    }
    fn get_base_mut(&mut self) -> &mut ElementBase {
        &mut self.base
    }
    fn build(build_context: &mut super::build::BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let style = Style::default();
            let id = build_context.tree.new_leaf(style.clone())?;
            let mut base = ElementBase::default();
            base.set_redraw_signal(Rc::clone(build_context.redraw_signal));
            Ok(Box::new(Empty { id, style, base }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut super::build::BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        if self.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            ctx.tree.set_widget_style(self.id(), &self.style)?;
            self.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        update_scene(ctx, self)
    }

    fn render(&mut self, _: &mut RenderCtx<'_>) -> Recording {
        if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY) {
            return Recording::Break(RecordingStop::Retry(
                crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                    widget: "Empty",
                    id: self.id(),
                },
            ));
        }
        Recording::Continue(())
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id)?;
        Ok(())
    }

    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_events(self.id())?;
        Ok(())
    }

    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_animations(self.id())?;
        Ok(())
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        let base = self.get_base();
        let (x, y) = base.get_global_pos();
        let (w, h) = base.get_size();
        Ok(
            crate::interaction::hit_test::rect::Rect::try_new(x, y, w, h, BorderRadius::default())?
                .contains_point(pos.0, pos.1),
        )
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if !self.can_target_pointer(result) {
            return Ok(false);
        }
        if self.contains_point(pos)? {
            if let Some(clip_region) = clip_region
                && !clip_region.region.contains_point(pos.0, pos.1)
            {
                return Ok(false);
            }
            result.add_for_input(
                HitTestEntry {
                    target: self.id(),
                    position: pos,
                    cursor: self.get_base().get_cursor(),
                },
                self.get_base().is_enabled(),
            );
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::var::StateCell;

    #[test]
    fn empty_supports_reactive_local_translation_without_a_paint_node() {
        let transform = StateCell::new(Affine::translate((12.0, 4.0)));
        let mut empty = Empty {
            id: ElementId::new(1),
            style: Style::default(),
            base: ElementBase::default(),
        };

        empty.translate(&transform);
        assert_eq!(empty.get_base().local_transform(), transform.get_val());

        transform.set(Affine::translate((20.0, 8.0)));
        assert_eq!(empty.get_base().local_transform(), transform.get_val());
    }
}
