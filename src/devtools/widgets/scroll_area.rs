use std::time::Duration;

use gfx_ui::{
    Color, MotionPolicy,
    app::SceneCtx,
    build::{BuildContext, Clippable, ElementSetup, RenderCtx, SceneInfo, Widget},
    elements::{Rect, ScrollBarY},
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    lib::{peniko::kurbo::Affine, taffy::Overflow},
    var::StateCell,
};

use crate::devtools::widgets::scroll_bar::ScrollBarVisual;
pub use crate::devtools::widgets::scroll_bar::{ScrollBarStyle, ScrollBarVisibility};

mod anchor;
mod controller;
#[cfg(test)]
mod tests;

use anchor::{AnchorLayout, AnchorState};
pub use controller::{ScrollAreaController, ScrollViewport};

fn inherited_clip_contains(clip: Option<&ClipRegion>, pos: (f32, f32)) -> bool {
    clip.is_none_or(|clip| clip.region.contains_point(pos.0, pos.1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollAreaStyle {
    pub scroll_bar: ScrollBarStyle,
    pub thumb_color: Color,
    pub track_color: Color,
}

impl Default for ScrollAreaStyle {
    fn default() -> Self {
        Self {
            scroll_bar: ScrollBarStyle {
                resting_thickness: 8.0,
                hover_thickness: 8.0,
                hit_thickness: 8.0,
                thickness_transition: MotionPolicy::Instant,
                min_thumb: 20.0,
                border_radius: 4.0,
                visibility: ScrollBarVisibility::OnHover {
                    transition: MotionPolicy::Animated(Duration::from_millis(120)),
                    show_delay: Some(Duration::from_millis(220)),
                    hide_delay: Some(Duration::from_millis(420)),
                },
            },
            thumb_color: Color::rgba(112, 121, 137, 0.72),
            track_color: Color::TRANSPARENT,
        }
    }
}

/// The inspector panes and option lists use a single vertical overlay scrollbar.
#[derive(gfx_ui::macros::WidgetTrace)]
pub struct ScrollArea<Content: Widget> {
    #[widget_trace]
    pub viewport: Box<Rect>,
    #[widget_trace]
    pub content: Box<Content>,
    #[widget_trace]
    pub vertical: Box<ScrollBarY>,
    visual: ScrollBarVisual,
    anchor: AnchorState,
    controller: ScrollAreaController,
    anchor_layout_dirty: bool,
    anchor_layout: Option<AnchorLayout>,
}

impl<Content: Widget> ScrollArea<Content> {
    pub fn scroll_bar_color(&mut self, color: Color) -> &mut Self {
        self.visual.set_color(color);
        self
    }

    pub fn bind_scroll_bar_color(&mut self, color: &StateCell<Color>) -> &mut Self {
        self.visual.bind_color(color);
        self
    }

    pub fn controller(&self) -> ScrollAreaController {
        self.controller.clone()
    }

    fn add_root_hit(&self, result: &mut BoxHitTestResult, position: (f32, f32)) {
        result.add(HitTestEntry {
            target: self.viewport.id(),
            position,
            cursor: self.viewport.get_base().get_cursor(),
        });
    }
}

impl<Content: Widget> StyleExt for ScrollArea<Content> {
    fn style_mut(&mut self) -> &mut Style {
        self.viewport.style_mut()
    }

    fn style(&self) -> &Style {
        self.viewport.style()
    }
}

impl<Content: Widget> Widget for ScrollArea<Content> {
    const HAS_PORTALS: bool = Content::HAS_PORTALS;

    fn root(&self) -> &impl Widget {
        self.viewport.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.viewport.as_mut()
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.viewport.bind_interaction_transform(transform);
        self.content.bind_interaction_transform(transform);
        self.vertical.bind_interaction_transform(transform);
    }

    fn build(ctx: &mut BuildContext) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut viewport = Rect::build(ctx)?;
            let content = Content::build(ctx)?;
            let mut vertical = ScrollBarY::build(ctx)?;
            let visual = ScrollBarVisual::attach(vertical.as_mut(), ctx)?;
            let controller = ScrollAreaController::new(vertical.controller(), content.id());
            viewport
                .overflow_x(Overflow::Hidden)
                .overflow_y(Overflow::Hidden)
                .semantic_clips_children(true);
            ctx.tree
                .set_children(viewport.id(), &[content.id(), vertical.id()])?;
            vertical.install_scroll_target(viewport.as_mut(), ctx);

            let mut area = Box::new(Self {
                viewport,
                content,
                vertical,
                visual,
                controller,
                anchor: AnchorState::default(),
                anchor_layout_dirty: true,
                anchor_layout: None,
            });
            area.setup_styles(ScrollAreaStyle::default())?;
            Ok(area)
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        let viewport_visible = self.viewport.before_compute_layout(ctx, parent_visible)?;
        self.content.before_compute_layout(ctx, viewport_visible)?;
        self.vertical.before_compute_layout(ctx, viewport_visible)?;
        self.anchor_layout_dirty =
            ctx.tree.is_dirty(self.viewport.id())? || ctx.tree.is_dirty(self.content.id())?;
        Ok(viewport_visible)
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        let SceneInfo { x, y } = self.viewport.after_compute_layout(ctx)?;
        let layout = *ctx.tree.layout(self.viewport.id())?;
        let inner = layout.content_box_size();
        let viewport = (inner.width, inner.height);
        let rail = (
            crate::devtools::widgets::geometry::remaining_extent(
                layout.size.width,
                layout.border.left,
                layout.border.right,
                "ScrollArea.padding_width",
            )?,
            crate::devtools::widgets::geometry::remaining_extent(
                layout.size.height,
                layout.border.top,
                layout.border.bottom,
                "ScrollArea.padding_height",
            )?,
        );
        // Taffy's content-box coordinates include the node's parent-relative location.
        let left = layout.content_box_x() - layout.location.x;
        let top = layout.content_box_y() - layout.location.y;
        let offset = self.controller.offset();
        let tracks_layout = self.controller.tracks_layout();
        let recapture =
            tracks_layout && (self.anchor_layout_dirty || self.anchor.needs_capture(offset));
        if recapture && (self.anchor_layout_dirty || self.anchor_layout.is_none()) {
            self.anchor_layout = Some(AnchorLayout::collect(ctx.tree, self.content.id())?);
        } else if !tracks_layout && self.anchor_layout.take().is_some() {
            self.anchor = AnchorState::default();
        }

        self.vertical.set_metrics(
            viewport,
            ctx.tree.content_size(self.viewport.id())?,
            Some(rail),
        )?;
        if recapture {
            let layout = self.anchor_layout.as_ref().expect("tracked anchor layout");
            if self.anchor_layout_dirty
                && let Some(desired) = self.anchor.desired_offset(layout, offset, top)
            {
                self.vertical.set_offset(desired)?;
            }
            self.anchor
                .capture(layout, self.controller.offset(), top, inner.height);
        }
        self.anchor_layout_dirty = false;
        self.controller.commit_layout_offset()?;
        self.controller.publish_viewport(ScrollViewport::new(
            x + left,
            y + top,
            inner.width,
            inner.height,
        ));
        self.content
            .after_compute_layout(&mut ctx.child_ctx((x, y - self.vertical.get_offset())))?;
        let rail_origin = (x + layout.border.left, y + layout.border.top);
        self.vertical
            .after_compute_layout(&mut ctx.child_ctx(rail_origin))?;
        Ok(SceneInfo { x, y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        use gfx_ui::build::RecordingResultExt as _;
        ctx.render_widget(self.viewport.as_mut())?;
        if self.viewport.begin_clip(ctx).recording()? {
            ctx.render_widget(self.content.as_mut())?;
            ctx.render_widget(self.vertical.as_mut())?;
            self.viewport.end_clip(ctx).recording()?;
        }
        std::ops::ControlFlow::Continue(())
    }

    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        ctx.render_widget_portals(self.content.as_mut())
    }

    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> gfx_ui::build::Recording<bool> {
        if self.id() == source {
            self.render(ctx)?;
            self.render_portals(ctx)?;
            return std::ops::ControlFlow::Continue(true);
        }
        if self.content.render_drag_preview(ctx, source)?
            || self.vertical.render_drag_preview(ctx, source)?
        {
            return std::ops::ControlFlow::Continue(true);
        }
        std::ops::ControlFlow::Continue(false)
    }

    fn render_drag_preview_companions(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> gfx_ui::build::Recording {
        // Distributed previews belong to content even though ScrollArea owns its viewport. Keep
        // that traversal intact when virtualized content is wrapped by this component.
        self.content.render_drag_preview_companions(ctx, source)
    }

    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> gfx_ui::errors::Result<bool> {
        if !result.ignores_subtree(self.id())
            && self.viewport.is_visible()
            && self.content.hit_test_portals(result, pos)?
        {
            self.add_root_hit(result, pos);
            return Ok(true);
        }
        Ok(false)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        // A scrolling viewport replaces the child clip with its own inner shape, but it still has
        // to honor the clip inherited from its parent. Otherwise nested ScrollAreas can receive
        // pointer input in pixels that their ancestor clipped out.
        if result.ignores_subtree(self.id())
            || !self.viewport.is_visible()
            || !inherited_clip_contains(clip_region, pos)
            || !self.viewport.box_hit_test(pos)?
        {
            return Ok(false);
        }
        let viewport_clip = self.viewport.get_clip_region()?;
        if self.vertical.hit_test(result, pos, Some(&viewport_clip))?
            || self.content.hit_test(result, pos, Some(&viewport_clip))?
        {
            self.add_root_hit(result, pos);
            return Ok(true);
        }
        self.viewport.hit_test(result, pos, clip_region)
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.viewport.contains_point(pos)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.content.drop_widget(ctx));
        errors.record(self.vertical.drop_widget(ctx));
        errors.record(self.viewport.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.content.drop_events(ctx));
        errors.record(self.vertical.drop_events(ctx));
        errors.record(self.viewport.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.content.drop_animations(ctx));
        errors.record(self.vertical.drop_animations(ctx));
        errors.record(self.viewport.drop_animations(ctx));
        errors.finish()
    }
}

impl<Content: Widget> ElementSetup for ScrollArea<Content> {
    type StyleArgs<'a> = ScrollAreaStyle;
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = ();

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let scroll_bar = style.scroll_bar.validate()?;
        self.visual.apply_style(self.vertical.as_mut(), scroll_bar);
        self.visual.set_color(style.thumb_color);
        self.visual.set_track_color(style.track_color);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.visual
            .wire(self.vertical.as_mut(), self.viewport.as_mut(), ctx);
        Ok(())
    }
}
