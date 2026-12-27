use std::marker::PhantomData;

use taffy::Position;

use super::{ScrollAxis, ScrollBar, geometry::ScrollBarGeometry, layout::place_widget};
use crate::{
    app::SceneCtx,
    build::{BuildContext, ElementSetup, RecordingResultExt, RenderCtx, SceneInfo, Widget},
    elements::{Empty, Rect, Triangle, base::ElementBase},
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    ids::ElementId,
    interaction::{
        component_event::ActivationSource, mouse_handler::MouseButton, spatial_index::ClipRegion,
    },
    layout::{layout::StyleExt, layout_style::Style},
};

impl<D: ScrollAxis> ElementSetup for ScrollBar<D> {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = ();

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _event_args: Self::EventArgs<'_>,
    ) -> crate::errors::Result<()> {
        let state = self.state.clone();
        self.thumb_target.on_drag_started(ctx, move |event_ctx| {
            Self::handle_drag_started(&state, &event_ctx.event)?;
            Ok(())
        });

        let state = self.state.clone();
        self.thumb_target.on_drag(ctx, move |event_ctx| {
            Self::handle_drag(&state, &event_ctx.event)?;
            event_ctx.request_redraw();
            Ok(())
        });

        let state = self.state.clone();
        self.root.on_wheel(ctx, move |event_ctx| {
            if Self::handle_wheel(&state, event_ctx)? {
                event_ctx.request_redraw();
            }
            Ok(())
        });

        let state = self.state.clone();
        self.root.on_scroll_by(ctx, move |event_ctx| {
            if Self::handle_scroll_by(&state, event_ctx)? {
                event_ctx.request_redraw();
            }
            Ok(())
        });

        let state = self.state.clone();
        self.decrement_target
            .on_activated_preserving_focus(ctx, move |event_ctx| {
                if state.press_motion.borrow().is_some()
                    && matches!(
                        event_ctx.event.source,
                        ActivationSource::Pointer {
                            button: MouseButton::Left,
                            ..
                        }
                    )
                {
                    return Ok(());
                }
                if Self::activate_endpoint(&state, false)? {
                    event_ctx.request_redraw();
                }
                Ok(())
            });

        let state = self.state.clone();
        self.increment_target
            .on_activated_preserving_focus(ctx, move |event_ctx| {
                if state.press_motion.borrow().is_some()
                    && matches!(
                        event_ctx.event.source,
                        ActivationSource::Pointer {
                            button: MouseButton::Left,
                            ..
                        }
                    )
                {
                    return Ok(());
                }
                if Self::activate_endpoint(&state, true)? {
                    event_ctx.request_redraw();
                }
                Ok(())
            });

        let state = self.state.clone();
        self.rail_target
            .on_mouse_down(ctx, MouseButton::Left, move |event_ctx| {
                if state.press_motion.borrow().is_some() {
                    return Ok(());
                }
                if Self::activate_background(
                    &state,
                    D::cursor_pos(event_ctx.event.x, event_ctx.event.y),
                )? {
                    event_ctx.request_redraw();
                }
                Ok(())
            });

        Ok(())
    }
}

impl<D: ScrollAxis> StyleExt for ScrollBar<D> {
    fn style_mut(&mut self) -> &mut Style {
        self.root.style_mut()
    }

    fn style(&self) -> &Style {
        self.root.style()
    }
}

impl<D: ScrollAxis> Widget for ScrollBar<D> {
    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }

    fn id(&self) -> ElementId {
        self.root.id()
    }

    fn get_base(&self) -> &ElementBase {
        self.root.get_base()
    }

    fn get_base_mut(&mut self) -> &mut ElementBase {
        self.root.get_base_mut()
    }

    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let root = Empty::build(build_context)?;
            let thumb = Rect::build(build_context)?;
            let thumb_target = Empty::build(build_context)?;
            let rail_target = Empty::build(build_context)?;
            let mut background = Rect::build(build_context)?;
            let decrement_target = Empty::build(build_context)?;
            let increment_target = Empty::build(build_context)?;
            let mut decrement_arrow = Triangle::build(build_context)?;
            let mut increment_arrow = Triangle::build(build_context)?;
            let redraw_signal = root.get_base().get_redraw_signal();
            background.color(crate::Color::TRANSPARENT);
            decrement_arrow.direction(D::decrement_direction());
            increment_arrow.direction(D::increment_direction());
            build_context.tree.set_children(
                root.id(),
                &[
                    background.id(),
                    thumb.id(),
                    thumb_target.id(),
                    rail_target.id(),
                    decrement_target.id(),
                    increment_target.id(),
                ],
            )?;
            build_context.add_child(decrement_target.id(), decrement_arrow.id())?;
            build_context.add_child(increment_target.id(), increment_arrow.id())?;
            let mut scroll_bar = Box::new(Self {
                root,
                thumb,
                thumb_target,
                rail_target,
                background,
                decrement_target,
                increment_target,
                decrement_arrow,
                increment_arrow,
                state: super::ScrollBarState::new(redraw_signal),
                rail_origin: (0.0, 0.0),
                paint_thickness: 6.0.into(),
                centered_paint: false,
                phantom: PhantomData,
            });

            scroll_bar.position(Position::Absolute);
            // A native scrollbar drag manipulates its owning control without taking keyboard focus.
            // Preserve the current owner so dragging a scrollbar inside a transient popup cannot fire
            // the popup trigger's blur-close policy.
            scroll_bar.root.preserve_focus_on_pointer();
            scroll_bar.thumb_target.preserve_focus_on_pointer();
            scroll_bar.rail_target.preserve_focus_on_pointer();
            scroll_bar.background.preserve_focus_on_pointer();
            scroll_bar.decrement_target.preserve_focus_on_pointer();
            scroll_bar.increment_target.preserve_focus_on_pointer();
            scroll_bar.setup(build_context, (), (), (), ())?;
            Ok(scroll_bar)
        })
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        let root_visible = self
            .root
            .before_compute_layout(build_context, parent_visible)?;
        let active = self.resolved_geometry()?.0.is_some();
        let visual_visible = root_visible && active;
        let endpoint_visible = visual_visible && self.state.show_endpoints.get_val();
        self.background
            .before_compute_layout(build_context, visual_visible)?;
        self.thumb
            .before_compute_layout(build_context, visual_visible)?;
        self.thumb_target
            .before_compute_layout(build_context, visual_visible)?;
        self.rail_target
            .before_compute_layout(build_context, visual_visible)?;
        let decrement_visible = self
            .decrement_target
            .before_compute_layout(build_context, endpoint_visible)?;
        let increment_visible = self
            .increment_target
            .before_compute_layout(build_context, endpoint_visible)?;
        self.decrement_arrow
            .before_compute_layout(build_context, decrement_visible)?;
        self.increment_arrow
            .before_compute_layout(build_context, increment_visible)?;
        for widget in [&self.background, &self.thumb] {
            Self::set_taffy_participation(build_context, widget.as_ref(), visual_visible)?;
        }
        Self::set_taffy_participation(build_context, self.thumb_target.as_ref(), visual_visible)?;
        Self::set_taffy_participation(build_context, self.rail_target.as_ref(), visual_visible)?;
        for widget in [&self.decrement_target, &self.increment_target] {
            Self::set_taffy_participation(build_context, widget.as_ref(), endpoint_visible)?;
        }
        for widget in [&self.decrement_arrow, &self.increment_arrow] {
            Self::set_taffy_participation(build_context, widget.as_ref(), endpoint_visible)?;
        }
        // Scroll metrics are measured after Taffy. Keep the internal absolute visuals mounted and
        // switch only inherited scene visibility, otherwise a size change dirties layout after it
        // has already completed and forces a redundant whole-frame retry.
        self.sync_visual_visibility(active);
        Ok(root_visible)
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.update_scroll(ctx)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.resolved_geometry().recording()?;
        ctx.render_widget(self.root.as_mut())?;
        ctx.render_widget(self.background.as_mut())?;
        ctx.render_widget(self.thumb.as_mut())?;
        ctx.render_widget(self.thumb_target.as_mut())?;
        ctx.render_widget(self.rail_target.as_mut())?;
        ctx.render_widget(self.decrement_target.as_mut())?;
        ctx.render_widget(self.increment_target.as_mut())?;
        ctx.render_widget(self.decrement_arrow.as_mut())?;
        ctx.render_widget(self.increment_arrow.as_mut())
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.decrement_arrow.drop_widget(build_context));
        errors.record(self.increment_arrow.drop_widget(build_context));
        errors.record(self.decrement_target.drop_widget(build_context));
        errors.record(self.increment_target.drop_widget(build_context));
        errors.record(self.rail_target.drop_widget(build_context));
        errors.record(self.thumb_target.drop_widget(build_context));
        errors.record(self.thumb.drop_widget(build_context));
        errors.record(self.background.drop_widget(build_context));
        errors.record(self.root.drop_widget(build_context));
        errors.finish()
    }

    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        for id in self.widget_ids() {
            errors.record(build_context.remove_events(id));
        }
        errors.finish()
    }

    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        for id in self.widget_ids() {
            errors.record(build_context.remove_animations(id));
        }
        errors.finish()
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.resolved_geometry()?;
        if !self.state.active.get_val() {
            return Ok(false);
        }
        self.root.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        result.with_pointer_events(self.pointer_events(), |result| {
            self.resolved_geometry()?;
            if !self.can_hit_test(result) || !self.state.active.get_val() {
                return Ok(false);
            }
            for child in [
                self.increment_target.as_ref(),
                self.decrement_target.as_ref(),
            ] {
                if child.hit_test(result, pos, clip_region)? {
                    self.add_root_hit(result, pos);
                    return Ok(true);
                }
            }
            if self.thumb_target.hit_test(result, pos, clip_region)? {
                self.add_root_hit(result, pos);
                return Ok(true);
            }
            if self.rail_target.hit_test(result, pos, clip_region)? {
                self.add_root_hit(result, pos);
                return Ok(true);
            }
            self.root.hit_test(result, pos, clip_region)
        })
    }
}

impl<D: ScrollAxis> ScrollBar<D> {
    fn resolved_geometry(&self) -> anyhow::Result<(Option<ScrollBarGeometry>, CrossAxisThickness)> {
        Ok((
            self.state.geometry::<D>()?,
            resolve_cross_axis_thickness(
                self.state.interaction_thickness.get_val(),
                self.paint_thickness.get(),
                self.centered_paint,
            )?,
        ))
    }

    fn set_taffy_participation<W: Widget + StyleExt>(
        ctx: &mut BuildContext<'_>,
        widget: &W,
        participates: bool,
    ) -> crate::errors::Result<()> {
        // Primitive preparation already publishes authored changes. Stable bars, including hidden
        // ones, must not clone/convert the full Style just to compare their participation.
        let authored = widget.style();
        let desired = if participates && authored.is_visible() {
            authored.display.get()
        } else {
            taffy::Display::None
        };
        if ctx.tree.taffy_style(widget.id())?.display != desired {
            let mut style = authored.to_taffy_style();
            style.display = desired;
            ctx.tree.set_taffy_style(widget.id(), style)?;
        }
        Ok(())
    }
}

impl<D: ScrollAxis> ScrollBar<D> {
    fn widget_ids(&self) -> [ElementId; 9] {
        [
            self.decrement_arrow.id(),
            self.increment_arrow.id(),
            self.decrement_target.id(),
            self.increment_target.id(),
            self.rail_target.id(),
            self.thumb_target.id(),
            self.thumb.id(),
            self.background.id(),
            self.root.id(),
        ]
    }

    fn add_root_hit(&self, result: &mut BoxHitTestResult, position: (f32, f32)) {
        result.add_for_input(
            HitTestEntry {
                target: self.root.id(),
                position,
                cursor: self.root.get_base().get_cursor(),
            },
            self.get_base().is_enabled(),
        );
    }

    fn update_scroll(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        let origin = ctx.parent_pos;
        let viewport_size = self.state.viewport_size.get_val();
        let rail_size = self.state.rail_size.get_val().unwrap_or(viewport_size);
        let rail = D::viewport(rail_size);
        let (geometry, thickness) = self.resolved_geometry()?;
        self.sync_visual_visibility(geometry.is_some());

        let Some(geometry) = geometry else {
            self.state.thumb_axis_range.set_if_changed((0.0, 0.0));
            return Ok(SceneInfo {
                x: origin.0,
                y: origin.1,
            });
        };
        if !self.root.is_visible() {
            return Ok(SceneInfo {
                x: origin.0,
                y: origin.1,
            });
        }

        let rail_origin = (origin.0 + self.rail_origin.0, origin.1 + self.rail_origin.1);
        let (root_pos, root_size) = D::rect(
            rail_origin,
            rail_size,
            0.0,
            rail,
            thickness.hit,
            0.0,
            thickness.hit,
        );
        place_widget(ctx, self.root.as_mut(), root_pos, root_size, true);
        place_widget(ctx, self.rail_target.as_mut(), root_pos, root_size, false);

        if self.background.is_visible() {
            let (background_pos, background_size) = D::rect(
                rail_origin,
                rail_size,
                0.0,
                rail,
                thickness.hit,
                thickness.paint_start,
                thickness.paint,
            );
            place_widget(
                ctx,
                self.background.as_mut(),
                background_pos,
                background_size,
                false,
            );
        }

        let (thumb_pos, thumb_size) = D::rect(
            rail_origin,
            rail_size,
            geometry.thumb_start,
            geometry.thumb_len,
            thickness.hit,
            thickness.paint_start,
            thickness.paint,
        );
        place_widget(ctx, self.thumb.as_mut(), thumb_pos, thumb_size, false);
        let (thumb_target_pos, thumb_target_size) = D::rect(
            rail_origin,
            rail_size,
            geometry.thumb_start,
            geometry.thumb_len,
            thickness.hit,
            0.0,
            thickness.hit,
        );
        place_widget(
            ctx,
            self.thumb_target.as_mut(),
            thumb_target_pos,
            thumb_target_size,
            false,
        );
        let thumb_start = D::cursor_pos(thumb_pos.0, thumb_pos.1);
        self.state
            .thumb_axis_range
            .set_if_changed((thumb_start, thumb_start + geometry.thumb_len));

        if self.state.show_endpoints.get_val() {
            self.place_endpoints(ctx, rail_origin, rail_size, geometry, thickness);
        }
        if let Some(press) = self.state.press_motion.borrow().as_ref() {
            press.place(root_pos, root_size, geometry);
        }

        Ok(SceneInfo {
            x: origin.0,
            y: origin.1,
        })
    }

    fn place_endpoints(
        &mut self,
        ctx: &mut SceneCtx<'_>,
        origin: (f32, f32),
        rail_size: (f32, f32),
        geometry: ScrollBarGeometry,
        thickness: CrossAxisThickness,
    ) {
        let rail = D::viewport(rail_size);
        let endpoint = geometry.endpoint_extent;
        let increment_start = rail - endpoint;
        let (decrement_pos, endpoint_size) = D::rect(
            origin,
            rail_size,
            0.0,
            endpoint,
            thickness.hit,
            0.0,
            thickness.hit,
        );
        let (increment_pos, _) = D::rect(
            origin,
            rail_size,
            increment_start,
            endpoint,
            thickness.hit,
            0.0,
            thickness.hit,
        );
        place_widget(
            ctx,
            self.decrement_target.as_mut(),
            decrement_pos,
            endpoint_size,
            false,
        );
        place_widget(
            ctx,
            self.increment_target.as_mut(),
            increment_pos,
            endpoint_size,
            false,
        );

        let arrow = self
            .state
            .arrow_extent
            .get_val()
            .min(endpoint)
            .min(thickness.paint);
        let axis_inset = (endpoint - arrow) * 0.5;
        let cross_inset = thickness.paint_start + (thickness.paint - arrow) * 0.5;
        let (decrement_arrow_pos, arrow_size) = D::rect(
            origin,
            rail_size,
            axis_inset,
            arrow,
            thickness.hit,
            cross_inset,
            arrow,
        );
        let (increment_arrow_pos, _) = D::rect(
            origin,
            rail_size,
            increment_start + axis_inset,
            arrow,
            thickness.hit,
            cross_inset,
            arrow,
        );
        place_widget(
            ctx,
            self.decrement_arrow.as_mut(),
            decrement_arrow_pos,
            arrow_size,
            false,
        );
        place_widget(
            ctx,
            self.increment_arrow.as_mut(),
            increment_arrow_pos,
            arrow_size,
            false,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CrossAxisThickness {
    pub(super) hit: f32,
    pub(super) paint: f32,
    pub(super) paint_start: f32,
}

pub(super) fn resolve_cross_axis_thickness(
    hit: f32,
    paint: f32,
    centered: bool,
) -> anyhow::Result<CrossAxisThickness> {
    let hit = crate::elements::geometry::non_negative(hit, "ScrollBar.interaction_thickness")?;
    let paint =
        crate::elements::geometry::non_negative(paint, "ScrollBar.paint_thickness")?.min(hit);
    Ok(CrossAxisThickness {
        hit,
        paint,
        paint_start: (hit - paint) * if centered { 0.5 } else { 1.0 },
    })
}
