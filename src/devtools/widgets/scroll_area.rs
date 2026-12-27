#[cfg(test)]
use gfx_ui::var::WatchHandle;
use std::{cell::RefCell, rc::Rc, time::Duration};

use gfx_ui::{
    Color, MotionPolicy,
    app::SceneCtx,
    build::{BuildContext, Clippable, ElementSetup, RenderCtx, SceneInfo, Widget},
    elements::{Rect, ScrollBarX, ScrollBarY},
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    lib::{peniko::kurbo::Affine, taffy::Overflow},
    var::StateCell,
};

use crate::devtools::widgets::scroll_bar::{ScrollBarMotion, ScrollBarVisual};
pub use crate::devtools::widgets::scroll_bar::{ScrollBarStyle, ScrollBarVisibility};

mod anchor;
mod controller;
mod metrics;
#[cfg(test)]
mod tests;

use anchor::{AnchorLayout, AnchorState};
pub use controller::{ScrollAnchor, ScrollAreaController, ScrollViewport};
use metrics::{content_box_inset, measure_rails, measure_scroll};

fn inherited_clip_contains(clip: Option<&ClipRegion>, pos: (f32, f32)) -> bool {
    clip.is_none_or(|clip| clip.region.contains_point(pos.0, pos.1))
}

fn horizontal_axis_metrics(viewport: f32, content: f32, inset: f32) -> anyhow::Result<(f32, f32)> {
    crate::devtools::widgets::geometry::size((viewport, content), "ScrollArea.horizontal_metrics")?;
    let inset =
        crate::devtools::widgets::geometry::non_negative(inset, "ScrollArea.horizontal_inset")?;
    let viewport = (viewport - inset).max(0.0);
    Ok(if viewport == 0.0 {
        (0.0, 0.0)
    } else {
        (viewport, (content - inset).max(0.0))
    })
}

/// Axes owned by a [`ScrollArea`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollAxes {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Preserve the complete axis mapping used by inspector scroll layout."
        )
    )]
    Horizontal,
    #[default]
    Vertical,
    Both,
}

impl ScrollAxes {
    fn horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }

    fn vertical(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }
}

/// Whether active scrollbars reserve layout space or paint over the content viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollBarPlacement {
    #[default]
    Gutter,
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollAreaStyle {
    pub axes: ScrollAxes,
    pub placement: ScrollBarPlacement,
    pub scroll_bar: ScrollBarStyle,
    pub thumb_color: Color,
    pub track_color: Color,
}

impl Default for ScrollAreaStyle {
    fn default() -> Self {
        Self {
            axes: ScrollAxes::Vertical,
            placement: ScrollBarPlacement::Overlay,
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

/// A clipped viewport that owns its content offsets, input routing, and both scrollbar axes.
///
/// Use `ScrollArea<Content>` for ordinary scrolling content instead of coupling a sibling
/// `ScrollBar` to component-macro layout. The public scrollbar fields remain available for visual
/// styling and programmatic controllers.
#[derive(gfx_ui::macros::WidgetTrace)]
pub struct ScrollArea<Content: Widget> {
    #[widget_trace]
    pub viewport: Box<Rect>,
    #[widget_trace]
    pub content: Box<Content>,
    #[widget_trace]
    pub horizontal: Box<ScrollBarX>,
    #[widget_trace]
    pub vertical: Box<ScrollBarY>,
    horizontal_visual: ScrollBarVisual,
    vertical_visual: ScrollBarVisual,
    horizontal_motion: Option<ScrollBarMotion>,
    vertical_motion: Option<ScrollBarMotion>,
    axes: ScrollAxes,
    placement: ScrollBarPlacement,
    content_offset_axes: ScrollAxes,
    overflow_x: StateCell<Overflow>,
    overflow_y: StateCell<Overflow>,
    scrollbar_width: StateCell<f32>,
    horizontal_metrics_inset: Option<StateCell<f32>>,
    #[cfg(test)]
    horizontal_metrics_inset_watch: Option<WatchHandle>,
    controller: ScrollAreaController,
    anchor_layout_dirty: bool,
    anchor_layout: Option<AnchorLayout>,
    anchor_viewport_start: (f32, f32),
    anchor_viewport_extent: (f32, f32),
    anchor_geometry_valid: bool,
}

impl<Content: Widget> ScrollArea<Content> {
    pub fn axes(&mut self, axes: ScrollAxes) -> &mut Self {
        if self.axes != axes {
            self.axes = axes;
            if !axes.horizontal() {
                self.overflow_x.set_if_changed(Overflow::Hidden);
            }
            if !axes.vertical() {
                self.overflow_y.set_if_changed(Overflow::Hidden);
            }
            self.invalidate_layout();
        }
        self
    }

    pub fn placement(&mut self, placement: ScrollBarPlacement) -> &mut Self {
        if self.placement != placement {
            self.placement = placement;
            if placement == ScrollBarPlacement::Overlay {
                self.overflow_x.set_if_changed(Overflow::Hidden);
                self.overflow_y.set_if_changed(Overflow::Hidden);
            }
            self.invalidate_layout();
        }
        self
    }

    /// Exclude a fixed leading region from horizontal thumb ratio metrics without changing the
    /// maximum offset. Frozen-column surfaces use this while consuming horizontal offset inside
    /// their own row layout.
    #[cfg(test)]
    pub fn bind_horizontal_metrics_inset(&mut self, inset: &StateCell<f32>) -> &mut Self {
        self.horizontal_metrics_inset = Some(inset.clone());
        let redraw = self.viewport.get_base().get_redraw_signal();
        self.horizontal_metrics_inset_watch = Some(inset.watch(move |_| redraw.set(true)));
        self.invalidate_layout();
        self
    }

    #[cfg(test)]
    pub fn scrollbar_width(&mut self, width: f32) -> &mut Self {
        self.scrollbar_width.set_if_changed(width);
        self.horizontal.thickness(width);
        self.vertical.thickness(width);
        self
    }

    /// Configure the geometry and visibility behavior shared by both owned scrollbar axes.
    ///
    /// # Errors
    /// Rejects non-finite/negative dimensions or thicknesses outside resting <= hover <= hit,
    /// before changing either axis or the viewport's reserved scrollbar width.
    pub fn scroll_bar_style(&mut self, style: ScrollBarStyle) -> gfx_ui::errors::Result<&mut Self> {
        let style = style.validate()?;
        self.scrollbar_width.set_if_changed(style.hit_thickness);
        self.horizontal_visual
            .apply_style(self.horizontal.as_mut(), style);
        self.vertical_visual
            .apply_style(self.vertical.as_mut(), style);
        Ok(self)
    }

    pub fn scroll_bar_color(&mut self, color: Color) -> &mut Self {
        self.horizontal_visual.set_color(color);
        self.vertical_visual.set_color(color);
        self
    }

    pub fn bind_scroll_bar_color(&mut self, color: &StateCell<Color>) -> &mut Self {
        self.horizontal_visual.bind_color(color);
        self.vertical_visual.bind_color(color);
        self
    }

    pub fn scroll_bar_track_color(&mut self, color: Color) -> &mut Self {
        self.horizontal_visual.set_track_color(color);
        self.vertical_visual.set_track_color(color);
        self
    }

    pub fn controller(&self) -> ScrollAreaController {
        self.controller.clone()
    }

    fn invalidate_layout(&mut self) {
        self.viewport
            .get_base_mut()
            .add_common_dirty(Self::LAYOUT_DIRTY);
        self.viewport.get_base().request_redraw();
    }

    fn update_gutter_policy(&self, metrics: metrics::ScrollMetrics) {
        let reserve = self.placement == ScrollBarPlacement::Gutter;
        self.overflow_x
            .set_if_changed(if reserve && metrics.horizontal_active {
                Overflow::Scroll
            } else {
                Overflow::Hidden
            });
        self.overflow_y
            .set_if_changed(if reserve && metrics.vertical_active {
                Overflow::Scroll
            } else {
                Overflow::Hidden
            });
    }

    fn capture_changed_anchor_policy(
        &mut self,
        ctx: &mut BuildContext,
    ) -> gfx_ui::errors::Result<()> {
        let offset = self.controller.offset();
        let (pending, tracks_layout) = {
            let anchors = self.controller.anchors.borrow();
            (
                anchors.mode_capture_pending(),
                anchors.tracks_layout(self.axes, offset),
            )
        };
        if !pending {
            return Ok(());
        }
        if !tracks_layout {
            self.controller.anchors.borrow_mut().finish_mode_capture();
            return Ok(());
        }
        if !self.anchor_geometry_valid {
            return Ok(());
        }

        // Capture the last committed Taffy geometry before child bindings apply a coalesced
        // relayout. This fixes the root cause of a runtime policy switch otherwise observing only
        // the new geometry and having no baseline from which to preserve its anchor.
        let layout = AnchorLayout::collect(ctx.tree, self.content.id())?;
        self.controller.anchors.borrow_mut().capture(
            &layout,
            self.axes,
            offset,
            self.anchor_viewport_start,
            self.anchor_viewport_extent,
        );
        self.anchor_layout = Some(layout);
        self.controller.anchors.borrow_mut().finish_mode_capture();
        Ok(())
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
        self.horizontal.bind_interaction_transform(transform);
        self.vertical.bind_interaction_transform(transform);
    }

    fn build(ctx: &mut BuildContext) -> gfx_ui::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut viewport = Rect::build(ctx)?;
            let content = Content::build(ctx)?;
            let mut horizontal = ScrollBarX::build(ctx)?;
            let mut vertical = ScrollBarY::build(ctx)?;
            let horizontal_visual = ScrollBarVisual::attach(horizontal.as_mut(), ctx)?;
            let vertical_visual = ScrollBarVisual::attach(vertical.as_mut(), ctx)?;
            let overflow_x = StateCell::new(Overflow::Hidden);
            let overflow_y = StateCell::new(Overflow::Hidden);
            let scrollbar_width =
                StateCell::new(ScrollAreaStyle::default().scroll_bar.hit_thickness);
            let anchors = Rc::new(RefCell::new(AnchorState::default()));
            let controller = ScrollAreaController::new(
                horizontal.controller(),
                vertical.controller(),
                content.id(),
                anchors,
                viewport.get_base().get_redraw_signal(),
            );

            viewport
                .overflow_x(&overflow_x)
                .overflow_y(&overflow_y)
                .scrollbar_width(&scrollbar_width)
                .semantic_clips_children(true);
            ctx.tree.set_children(
                viewport.id(),
                &[content.id(), horizontal.id(), vertical.id()],
            )?;
            horizontal.install_scroll_target(viewport.as_mut(), ctx);
            vertical.install_scroll_target(viewport.as_mut(), ctx);

            let mut area = Box::new(Self {
                viewport,
                content,
                horizontal,
                vertical,
                horizontal_visual,
                vertical_visual,
                horizontal_motion: None,
                vertical_motion: None,
                axes: ScrollAxes::default(),
                placement: ScrollBarPlacement::default(),
                content_offset_axes: ScrollAxes::Both,
                overflow_x,
                overflow_y,
                scrollbar_width,
                horizontal_metrics_inset: None,
                #[cfg(test)]
                horizontal_metrics_inset_watch: None,
                controller,
                anchor_layout_dirty: true,
                anchor_layout: None,
                anchor_viewport_start: (0.0, 0.0),
                anchor_viewport_extent: (0.0, 0.0),
                anchor_geometry_valid: false,
            });
            let style = ScrollAreaStyle::default();
            area.axes(style.axes)
                .placement(style.placement)
                .scroll_bar_style(style.scroll_bar)?
                .scroll_bar_color(style.thumb_color)
                .scroll_bar_track_color(style.track_color);
            Ok(area)
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        self.capture_changed_anchor_policy(ctx)?;
        let viewport_visible = self.viewport.before_compute_layout(ctx, parent_visible)?;
        self.content.before_compute_layout(ctx, viewport_visible)?;
        self.horizontal
            .before_compute_layout(ctx, viewport_visible)?;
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
        let metrics = measure_scroll(
            (inner.width, inner.height),
            ctx.tree.content_size(self.viewport.id())?,
            (layout.scrollbar_size.width, layout.scrollbar_size.height),
            self.axes,
            self.placement,
        )?;
        let rail_sizes = measure_rails(
            (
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
            ),
            (layout.scrollbar_size.width, layout.scrollbar_size.height),
            self.placement,
        )?;
        self.update_gutter_policy(metrics);
        let viewport_start = content_box_inset(
            (layout.content_box_x(), layout.content_box_y()),
            (layout.location.x, layout.location.y),
        );
        let current_offset = self.controller.offset();
        let layout_changed = self.anchor_layout_dirty;
        let tracks_layout = self
            .controller
            .anchors
            .borrow()
            .tracks_layout(self.axes, current_offset);
        let anchor_needs_capture = tracks_layout
            && self
                .controller
                .anchors
                .borrow()
                .needs_capture(self.axes, current_offset);
        let needs_anchor_layout = tracks_layout
            && (layout_changed || anchor_needs_capture || self.anchor_layout.is_none());
        if needs_anchor_layout {
            self.anchor_layout = Some(AnchorLayout::collect(ctx.tree, self.content.id())?);
        } else if layout_changed {
            // Never let a layout skipped at the automatic leading edge or in Disabled mode leave a
            // stale cache for the first later scroll/capture.
            self.anchor_layout = None;
        }
        let desired_offset = (layout_changed && tracks_layout).then(|| {
            self.controller.anchors.borrow().desired_offset(
                self.anchor_layout
                    .as_ref()
                    .expect("anchor layout was collected"),
                self.axes,
                current_offset,
                viewport_start,
            )
        });

        let horizontal_inset = self
            .horizontal_metrics_inset
            .as_ref()
            .map_or(0.0, StateCell::get_val);
        let (horizontal_viewport_width, horizontal_content_width) =
            horizontal_axis_metrics(metrics.viewport.0, metrics.content.0, horizontal_inset)?;
        let horizontal_viewport = (horizontal_viewport_width, metrics.viewport.1);
        let horizontal_content = if self.axes.horizontal() {
            (horizontal_content_width, metrics.content.1)
        } else {
            (metrics.viewport.0, metrics.content.1)
        };
        let vertical_content = if self.axes.vertical() {
            metrics.content
        } else {
            (metrics.content.0, metrics.viewport.1)
        };
        self.horizontal
            .set_metrics(horizontal_viewport, horizontal_content, Some(rail_sizes.0))?;
        self.vertical
            .set_metrics(metrics.viewport, vertical_content, Some(rail_sizes.1))?;
        if let Some((desired_x, desired_y)) = desired_offset {
            self.controller.scroll_to(
                desired_x.unwrap_or(current_offset.0),
                desired_y.unwrap_or(current_offset.1),
            )?;
        }

        // Content may request a virtual anchor against the newly computed bounds. Apply it
        // before subtracting the offset from the child's scene origin, never inside that child.
        self.controller.commit_layout_offset()?;

        self.controller
            .viewport
            .set_if_changed(Some(ScrollViewport::new(
                x + viewport_start.0,
                y + viewport_start.1,
                metrics.viewport.0,
                metrics.viewport.1,
            )));
        if tracks_layout && (layout_changed || anchor_needs_capture) {
            self.controller.anchors.borrow_mut().capture(
                self.anchor_layout
                    .as_ref()
                    .expect("anchor layout was collected"),
                self.axes,
                self.controller.offset(),
                viewport_start,
                metrics.viewport,
            );
        }
        self.controller.anchors.borrow_mut().finish_mode_capture();
        self.anchor_viewport_start = viewport_start;
        self.anchor_viewport_extent = metrics.viewport;
        self.anchor_geometry_valid = true;
        self.anchor_layout_dirty = false;

        let rail_origin = (x + layout.border.left, y + layout.border.top);
        let content_offset = (
            if self.content_offset_axes.horizontal() {
                self.horizontal.get_offset()
            } else {
                0.0
            },
            if self.content_offset_axes.vertical() {
                self.vertical.get_offset()
            } else {
                0.0
            },
        );
        self.content.after_compute_layout(
            &mut ctx.child_ctx((x - content_offset.0, y - content_offset.1)),
        )?;
        self.horizontal
            .after_compute_layout(&mut ctx.child_ctx(rail_origin))?;
        self.vertical
            .after_compute_layout(&mut ctx.child_ctx(rail_origin))?;
        Ok(SceneInfo { x, y })
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        use gfx_ui::build::RecordingResultExt as _;
        ctx.render_widget(self.viewport.as_mut())?;
        if self.viewport.begin_clip(ctx).recording()? {
            ctx.render_widget(self.content.as_mut())?;
            ctx.render_widget(self.horizontal.as_mut())?;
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
            || self.horizontal.render_drag_preview(ctx, source)?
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
            || self
                .horizontal
                .hit_test(result, pos, Some(&viewport_clip))?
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
        errors.record(self.horizontal.drop_widget(ctx));
        errors.record(self.vertical.drop_widget(ctx));
        errors.record(self.viewport.drop_widget(ctx));
        errors.finish()
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.content.drop_events(ctx));
        errors.record(self.horizontal.drop_events(ctx));
        errors.record(self.vertical.drop_events(ctx));
        errors.record(self.viewport.drop_events(ctx));
        errors.finish()
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.content.drop_animations(ctx));
        errors.record(self.horizontal.drop_animations(ctx));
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
        // Validate the fallible part before changing axes or placement; a rejected complete style
        // must preserve the previous configuration as well as the scrollbar's own dimensions.
        self.scroll_bar_style(style.scroll_bar)?
            .axes(style.axes)
            .placement(style.placement)
            .scroll_bar_color(style.thumb_color)
            .scroll_bar_track_color(style.track_color);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.horizontal_motion =
            self.horizontal_visual
                .wire(self.horizontal.as_mut(), self.viewport.as_mut(), ctx);
        self.vertical_motion =
            self.vertical_visual
                .wire(self.vertical.as_mut(), self.viewport.as_mut(), ctx);
        for motion in [&self.horizontal_motion, &self.vertical_motion]
            .into_iter()
            .flatten()
        {
            motion.activate();
            let motion = motion.clone();
            self.viewport.on_visible(ctx, move |ctx| {
                if ctx.event.visible {
                    motion.activate();
                } else {
                    motion.deactivate(ctx);
                }
                Ok(())
            });
        }
        Ok(())
    }
}
