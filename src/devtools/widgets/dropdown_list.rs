use gfx_ui::{
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::Rect,
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    lib::peniko::kurbo::Affine,
    prelude::{flex, flex_column},
    var::StateCell,
};

/// Statically materialized row content hosted by Dropdown's ScrollArea.
#[derive(gfx_ui::macros::WidgetTrace)]
pub(crate) struct DropdownList<Row: Widget> {
    #[widget_trace]
    pub(crate) bg: Box<Rect>,
    #[widget_trace]
    pub(crate) items: Vec<Box<Row>>,
    interaction_transform: Option<StateCell<Affine>>,
}

impl<Row: Widget> DropdownList<Row> {
    pub(crate) fn extend(
        &mut self,
        ctx: &mut BuildContext,
        create: impl FnOnce(&mut BuildContext) -> gfx_ui::errors::Result<Vec<Box<Row>>>,
    ) -> gfx_ui::errors::Result<()> {
        let items = ctx.construct(|ctx| {
            let mut items = create(ctx)?;
            for item in &mut items {
                if let Some(transform) = &self.interaction_transform {
                    item.bind_interaction_transform(transform);
                }
                ctx.add_child(self.bg.id(), item.id())?;
            }
            Ok(items)
        })?;
        self.items.extend(items);
        Ok(())
    }

    fn add_root_hit(&self, result: &mut BoxHitTestResult, pos: (f32, f32)) {
        result.add(HitTestEntry {
            target: self.bg.id(),
            position: pos,
            cursor: self.bg.get_base().get_cursor(),
        });
    }
}

impl<Row: Widget> StyleExt for DropdownList<Row> {
    fn style_mut(&mut self) -> &mut Style {
        self.bg.style_mut()
    }

    fn style(&self) -> &Style {
        self.bg.style()
    }
}

impl<Row: Widget> Widget for DropdownList<Row> {
    const HAS_PORTALS: bool = Row::HAS_PORTALS;

    fn root(&self) -> &impl Widget {
        self.bg.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.bg.as_mut()
    }

    fn build(ctx: &mut BuildContext) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut bg = Rect::build(ctx)?;
            // Rows are the retained content model, so their vertical stacking belongs here rather
            // than in each Dropdown consumer. Leaving the new container at Taffy's row default made
            // every statically materialized option lay out horizontally.
            bg.display(flex()).flex_direction(flex_column());
            Ok(Box::new(Self {
                bg,
                items: Vec::new(),
                interaction_transform: None,
            }))
        })
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.interaction_transform = Some(transform.clone());
        self.bg.bind_interaction_transform(transform);
        for item in &mut self.items {
            item.bind_interaction_transform(transform);
        }
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        let visible = self.bg.before_compute_layout(ctx, parent_visible)?;
        for item in &mut self.items {
            item.before_compute_layout(ctx, visible)?;
        }
        Ok(visible)
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut gfx_ui::app::SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        let SceneInfo { x, y } = self.bg.after_compute_layout(ctx)?;
        for item in &mut self.items {
            item.after_compute_layout(&mut ctx.child_ctx((x, y)))?;
        }
        Ok(SceneInfo { x, y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget(self.bg.as_mut())?;
        for item in &mut self.items {
            ctx.render_widget(item.as_mut())?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        if Row::HAS_PORTALS {
            for item in &mut self.items {
                ctx.render_widget_portals(item.as_mut())?;
            }
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording<bool> {
        if self.id() == source {
            self.render(ctx)?;
            self.render_portals(ctx)?;
            return std::ops::ControlFlow::Continue(true);
        }
        for item in &mut self.items {
            if item.render_drag_preview(ctx, source)? {
                return std::ops::ControlFlow::Continue(true);
            }
        }
        self.bg.render_drag_preview(ctx, source)
    }

    fn render_drag_preview_companions(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: gfx_ui::ids::ElementId,
    ) -> gfx_ui::build::Recording {
        for item in &mut self.items {
            item.render_drag_preview_companions(ctx, source)?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !Row::HAS_PORTALS || !self.bg.is_visible() {
            return Ok(false);
        }
        for item in self.items.iter().rev() {
            if item.hit_test_portals(result, pos)? {
                self.add_root_hit(result, pos);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        if result.ignores_subtree(self.id()) || !self.bg.box_hit_test(pos)? {
            return Ok(false);
        }
        for item in self.items.iter().rev() {
            if item.hit_test(result, pos, clip_region)? {
                self.add_root_hit(result, pos);
                return Ok(true);
            }
        }
        self.bg.hit_test(result, pos, clip_region)
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.bg.contains_point(pos)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for item in &mut self.items {
            errors.record(item.drop_widget(ctx));
        }
        errors.record(self.bg.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for item in &mut self.items {
            errors.record(item.drop_events(ctx));
        }
        errors.record(self.bg.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        for item in &mut self.items {
            errors.record(item.drop_animations(ctx));
        }
        errors.record(self.bg.drop_animations(ctx));
        errors.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_dropdown_rows_stack_vertically() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut list = DropdownList::<Rect>::build(ctx).unwrap();
            list.before_compute_layout(ctx, true).unwrap();
            let style = ctx.tree.taffy_style(list.id()).unwrap();
            assert_eq!(
                style.flex_direction,
                gfx_ui::lib::taffy::FlexDirection::Column
            );
        });
    }
}
