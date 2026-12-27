use std::{cell::Cell, rc::Rc};

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, Clippable, Opacitable, SceneInfo, Widget},
    core::RenderCtx,
    elements::Rect,
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    ids::ElementId,
    interaction::component_event::LayoutUpdated,
    layout::StyleExt,
    lib::taffy::Dimension,
    prelude::{absolute, flex, flex_column, pct, px},
    rendering::backend::kurbo::Affine,
    scene::event_ctx::{DismissScopeOptions, EventCtx},
    var::{DerivedCell, StateCell},
};

use crate::devtools::widgets::popover::{
    PopoverPadding, PopoverPlacement, PopoverStyleArgs, resolve_position_with_opposite_gap,
};
use crate::devtools::widgets::scroll_bar::ScrollBarMotion;

mod state;
use crate::devtools::widgets::popup_motion::PopupMotion;
pub(crate) use state::DropdownPanelState;

/// Borrowed panel-style cells shared by static and virtualized dropdowns.
pub(crate) struct DropdownPanelRefs<'a> {
    pub(crate) bg_transform: &'a DerivedCell<Affine>,
    pub(crate) bg_h: &'a StateCell<Dimension>,
    pub(crate) show: &'a StateCell<bool>,
}

#[derive(Clone)]
pub(crate) struct DropdownPanelAnchor {
    pub(crate) trigger: ElementId,
    pub(crate) panel: ElementId,
    /// (top, bottom, left, right)
    pub(crate) pads: (f32, f32, f32, f32),
    pub(crate) show_below: bool,
    /// A context menu sets this to its window-coordinate invocation point.
    pub(crate) point: Rc<Cell<Option<(f32, f32)>>>,
}

pub(crate) struct DropdownPanelOpenEvent {
    pub(crate) anchor: DropdownPanelAnchor,
    pub(crate) list_id: ElementId,
    pub(crate) transition: MotionPolicy,
    pub(crate) show: StateCell<bool>,
    pub(crate) scroll_bar_motion: Option<ScrollBarMotion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropdownTriggerMode {
    Toggle,
    Manual,
}

pub(crate) fn shows_scroll_bar(max_height: Option<f32>) -> bool {
    max_height.is_some()
}

pub(crate) fn bind_panel_interaction_transform<T: Widget, C: Widget>(
    trigger: &mut T,
    bg: &mut Rect,
    content: &mut C,
    transform: &StateCell<Affine>,
) {
    trigger.bind_interaction_transform(transform);
    bg.bind_interaction_transform(transform);
    content.bind_interaction_transform(transform);
}

pub(crate) fn after_panel_layout<T: Widget, C: Widget>(
    trigger: &mut T,
    bg: &mut Rect,
    content: &mut C,
    ctx: &mut gfx_ui::app::SceneCtx<'_>,
) -> gfx_ui::errors::Result<SceneInfo> {
    let parent_pos = ctx.parent_pos;
    trigger.after_compute_layout(ctx)?;
    let trigger_pos = trigger.get_base().get_child_origin();
    let SceneInfo { x, y } = bg.after_compute_layout(&mut ctx.child_ctx(trigger_pos))?;
    // Popup scale belongs to the complete view, including option glyphs and hit geometry.
    content.after_compute_layout(
        &mut ctx.transformed_child_ctx((x, y), bg.get_base().child_view_transform()),
    )?;
    Ok(SceneInfo {
        x: parent_pos.0,
        y: parent_pos.1,
    })
}

fn render_panel<C: Widget>(
    bg: &mut Rect,
    content: &mut C,
    ctx: &mut RenderCtx<'_>,
) -> gfx_ui::build::Recording {
    use gfx_ui::build::RecordingResultExt as _;
    ctx.with_pixel_snap_scope(bg.get_base().pixel_snap_scope_enabled(), |ctx| {
        if !bg.begin_opacity(ctx).recording()? {
            return std::ops::ControlFlow::Continue(());
        }
        ctx.render_widget(bg)?;
        if bg.begin_clip(ctx).recording()? {
            ctx.render_widget(content)?;
            bg.end_clip(ctx).recording()?;
        }
        bg.end_opacity(ctx).recording()?;
        std::ops::ControlFlow::Continue(())
    })
}

pub(crate) fn render_panel_portals<T: Widget, C: Widget>(
    trigger: &mut T,
    bg: &mut Rect,
    content: &mut C,
    ctx: &mut RenderCtx<'_>,
) -> gfx_ui::build::Recording {
    ctx.render_widget_portals(trigger)?;
    render_panel(bg, content, ctx)?;
    ctx.render_widget_portals(content)
}

fn add_hit(result: &mut BoxHitTestResult, widget: &impl Widget, pos: (f32, f32)) {
    result.add(HitTestEntry {
        target: widget.id(),
        position: pos,
        cursor: widget.get_base().get_cursor(),
    });
}

fn hit_test_panel<C: Widget>(
    bg: &Rect,
    content: &C,
    result: &mut BoxHitTestResult,
    pos: (f32, f32),
) -> gfx_ui::errors::Result<bool> {
    if !bg.is_visible() || !bg.interaction_handle().is_enabled() || !bg.box_hit_test(pos)? {
        return Ok(false);
    }
    if content.hit_test(result, pos, None)? {
        add_hit(result, bg, pos);
        return Ok(true);
    }
    bg.hit_test(result, pos, None)
}

pub(crate) fn hit_test_panel_portals<T: Widget, C: Widget>(
    owner: ElementId,
    trigger: &T,
    bg: &Rect,
    content: &C,
    result: &mut BoxHitTestResult,
    pos: (f32, f32),
) -> gfx_ui::errors::Result<bool> {
    if result.ignores_subtree(owner) {
        return Ok(false);
    }
    if bg.is_visible()
        && bg.interaction_handle().is_enabled()
        && content.hit_test_portals(result, pos)?
    {
        add_hit(result, bg, pos);
        // The panel is structurally owned by the trigger so dismissal and event bubbling can use
        // the layout tree, but it is not part of the trigger's visual hover domain. Injecting the
        // trigger here makes moving over any open-panel descendant re-enter trigger hover.
        return Ok(true);
    }
    if hit_test_panel(bg, content, result, pos)? {
        return Ok(true);
    }
    trigger.hit_test_portals(result, pos)
}

pub(crate) fn render_panel_drag_preview<T: Widget, C: Widget>(
    owner: ElementId,
    trigger: &mut T,
    bg: &mut Rect,
    content: &mut C,
    ctx: &mut RenderCtx<'_>,
    source: ElementId,
) -> gfx_ui::build::Recording<bool> {
    if owner == source {
        ctx.render_widget(trigger)?;
        render_panel_portals(trigger, bg, content, ctx)?;
        return std::ops::ControlFlow::Continue(true);
    }
    std::ops::ControlFlow::Continue(
        trigger.render_drag_preview(ctx, source)?
            || bg.render_drag_preview(ctx, source)?
            || content.render_drag_preview(ctx, source)?,
    )
}

/// Static panel anchor plus one reactive affine translation.
pub(crate) fn apply_panel_styles(bg: &mut Rect, list_bg: &mut Rect, cells: DropdownPanelRefs<'_>) {
    bg.visible(cells.show)
        .display(flex())
        .flex_direction(flex_column())
        .position(absolute())
        .inset_left(px(0.0))
        .inset_top(px(0.0))
        .translate(cells.bg_transform)
        .height(cells.bg_h);
    list_bg
        .display(flex())
        .flex_direction(flex_column())
        .width(pct(100.0))
        .flex_shrink(0.0)
        .inset_left(px(0.0))
        .inset_top(px(0.0));
}

/// Open transition and repositioning shared by static and virtualized dropdowns.
pub(crate) fn wire_open_transition<W: Widget + StyleExt, L: Widget>(
    widget: &mut W,
    list: &mut L,
    ctx: &mut BuildContext,
    state: DropdownPanelState,
    events: DropdownPanelOpenEvent,
) -> gfx_ui::errors::Result<()> {
    state.motion_installed.set(true);
    state.progress.set(0.0);
    widget.visible(&state.presented);
    let motion = Rc::new(PopupMotion::new(
        ctx,
        widget,
        events.show.clone(),
        state.presented.clone(),
        state.progress.clone(),
        events.transition,
    )?);
    let mounted_anchor = events.anchor.clone();
    widget.on_mounted(ctx, {
        let state = state.clone();
        let motion = motion.clone();
        let show = events.show.clone();
        let scroll_bar_motion = events.scroll_bar_motion.clone();
        move |ctx| {
            if show.get_val() {
                if let Some(scroll_bar_motion) = &scroll_bar_motion {
                    scroll_bar_motion.activate();
                }
                open_panel(ctx, &state, &mounted_anchor, events.list_id)?;
                motion.resume();
            }
            Ok(())
        }
    });

    let visible_anchor = events.anchor.clone();
    widget.on_visible(ctx, {
        let state = state.clone();
        let motion = motion.clone();
        let show = events.show.clone();
        let scroll_bar_motion = events.scroll_bar_motion.clone();
        move |ctx| {
            if ctx.event.visible && show.get_val() {
                if let Some(scroll_bar_motion) = &scroll_bar_motion {
                    scroll_bar_motion.activate();
                }
                open_panel(ctx, &state, &visible_anchor, events.list_id)?;
                motion.resume();
            } else {
                ctx.deactivate_dismiss_scope(visible_anchor.trigger);
                motion.suspend();
                if let Some(scroll_bar_motion) = &scroll_bar_motion {
                    // Root-cause cleanup: a delayed fade owned by a hidden panel cannot advance,
                    // so cancel it at the same visibility boundary that cancels panel motion.
                    scroll_bar_motion.deactivate(ctx);
                }
            }
            Ok(())
        }
    });

    // Cache only a fully positioned measurement. A failed anchor lookup must not mark a new
    // height/width as applied, or the next identical notification would skip its positioning.
    let last_panel_geometry = Rc::new(Cell::new(None));
    let layout_anchor = events.anchor;
    let update_layout = move |ctx: &mut EventCtx<LayoutUpdated>| {
        if events.show.get_val() {
            let list_h = ctx.size(events.list_id)?.1;
            let geometry =
                state.prepare_geometry(list_h, panel_vertical_chrome(ctx, layout_anchor.panel)?)?;
            let panel_width = ctx.size(layout_anchor.panel)?.0;
            let measurement = (geometry, panel_width);
            if last_panel_geometry.get() != Some(measurement) {
                let window_size = ctx.window_size()?;
                let position =
                    layout_anchor.position_in(ctx, geometry.panel_height(), window_size)?;
                state.commit_geometry(geometry, position);
                last_panel_geometry.set(Some(measurement));
            }
        }
        Ok(())
    };
    // A new cap can resize only the panel while its retained content keeps the same size.
    // Both notification sources share the successful-measurement cache and positioning path.
    list.on_layout_update(ctx, update_layout.clone());
    widget.on_layout_update(ctx, update_layout);
    Ok(())
}

fn open_panel<E>(
    ctx: &mut EventCtx<E>,
    state: &DropdownPanelState,
    anchor: &DropdownPanelAnchor,
    list_id: ElementId,
) -> anyhow::Result<()> {
    let list_h = ctx.size(list_id)?.1;
    let geometry = state.prepare_geometry(list_h, panel_vertical_chrome(ctx, anchor.panel)?)?;
    let window_size = ctx.window_size()?;
    let position = anchor.position_in(ctx, geometry.panel_height(), window_size)?;
    ctx.activate_dismiss_scope(anchor.trigger, DismissScopeOptions::default());
    state.commit_geometry(geometry, position);
    Ok(())
}

/// Give an arbitrary concrete trigger the common dropdown activation and responsive positioning
/// behavior. Keeping this here prevents static and virtualized dropdowns from drifting apart.
pub(crate) fn wire_dropdown_trigger<W: Widget>(
    trigger: &mut W,
    ctx: &mut BuildContext,
    show: &StateCell<bool>,
    anchor: DropdownPanelAnchor,
    state: &DropdownPanelState,
    mode: DropdownTriggerMode,
) {
    trigger.semantic_expandable(show);
    if mode == DropdownTriggerMode::Toggle {
        trigger.on_activated(ctx, {
            let show = show.clone();
            move |ctx| {
                set_dropdown_open(ctx, &show, anchor.trigger, !show.get_val());
                Ok(())
            }
        });
    }
    trigger.on_dismiss_requested(ctx, {
        let show = show.clone();
        move |ctx| {
            if show.get_val() {
                set_dropdown_open(ctx, &show, anchor.trigger, false);
            }
            Ok(())
        }
    });

    let binding = DropdownTriggerBinding {
        show: show.clone(),
        anchor,
        state: state.clone(),
    };
    trigger.on_pos_update(ctx, {
        let binding = binding.clone();
        move |ctx| binding.reposition_if_open(ctx)
    });
    trigger.on_layout_update(ctx, {
        let binding = binding.clone();
        move |ctx| binding.reposition_if_open(ctx)
    });
    // A fixed trigger may keep identical geometry while a narrower viewport moves the clamped
    // panel. Listen to the viewport itself instead of relying on an incidental layout change.
    trigger.on_viewport_resize(ctx, move |ctx| {
        let window_size = (ctx.event.width, ctx.event.height);
        binding.reposition_if_open_in(ctx, window_size)
    });
}

pub(crate) fn set_dropdown_open<E>(
    ctx: &mut EventCtx<E>,
    show: &StateCell<bool>,
    root: ElementId,
    open: bool,
) {
    show.set_if_changed(open);
    if open {
        ctx.activate_dismiss_scope(root, DismissScopeOptions::default());
    } else {
        ctx.deactivate_dismiss_scope(root);
    }
}

#[derive(Clone)]
struct DropdownTriggerBinding {
    show: StateCell<bool>,
    anchor: DropdownPanelAnchor,
    state: DropdownPanelState,
}

impl DropdownTriggerBinding {
    fn reposition_if_open<E>(&self, ctx: &mut EventCtx<E>) -> anyhow::Result<()> {
        let window_size = ctx.window_size()?;
        self.reposition_if_open_in(ctx, window_size)
    }

    fn reposition_if_open_in<E>(
        &self,
        ctx: &mut EventCtx<E>,
        window_size: (f32, f32),
    ) -> anyhow::Result<()> {
        if self.show.get_val() {
            self.anchor.reposition_in(ctx, &self.state, window_size)?;
        }
        Ok(())
    }
}

impl DropdownPanelAnchor {
    fn reposition_in<E>(
        &self,
        ctx: &mut EventCtx<E>,
        state: &DropdownPanelState,
        window_size: (f32, f32),
    ) -> anyhow::Result<()> {
        state.commit_position(self.position_in(ctx, state.panel_height(), window_size)?);
        Ok(())
    }

    fn position_in<E>(
        &self,
        ctx: &mut EventCtx<E>,
        panel_height: f32,
        window_size: (f32, f32),
    ) -> anyhow::Result<PanelPosition> {
        let trigger_pos = ctx.global_pos(self.trigger);
        let panel_layout = ctx.taffy_layout(self.panel)?;
        let panel_location = (panel_layout.location.x, panel_layout.location.y);
        let (panel_width, _) = ctx.size(self.panel)?;
        self.translation(
            trigger_pos,
            panel_location,
            ctx.size(self.trigger)?,
            (panel_width, panel_height),
            window_size,
        )
    }

    fn translation(
        &self,
        trigger_pos: Option<(f32, f32)>,
        panel_location: (f32, f32),
        trigger_size: (f32, f32),
        panel_size: (f32, f32),
        window_size: (f32, f32),
    ) -> anyhow::Result<PanelPosition> {
        // These hooks run after scene finalization. Both trigger and point menus require the
        // real fractional base origin to avoid hiding a missing anchor or accumulating drift.
        let trigger_pos =
            trigger_pos.ok_or_else(|| anyhow::anyhow!("dropdown trigger has no scene geometry"))?;
        let panel_layout_origin = (
            f64::from(trigger_pos.0) + f64::from(panel_location.0),
            f64::from(trigger_pos.1) + f64::from(panel_location.1),
        );
        if let Some(point) = self.point.get() {
            panel_translation_at_point(
                point,
                panel_layout_origin,
                panel_size,
                window_size,
                self.pads,
            )
        } else {
            panel_translation(
                trigger_pos,
                panel_layout_origin,
                trigger_size,
                panel_size,
                window_size,
                self.pads,
                self.show_below,
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelPosition {
    pub(crate) translation: (f64, f64),
    pub(crate) placement: PopoverPlacement,
}

fn panel_translation(
    trigger_pos: (f32, f32),
    panel_layout_origin: (f64, f64),
    trigger_size: (f32, f32),
    panel_size: (f32, f32),
    window_size: (f32, f32),
    pads: (f32, f32, f32, f32),
    show_below: bool,
) -> anyhow::Result<PanelPosition> {
    let (pad_top, pad_bottom, pad_left, pad_right) = pads;
    let resolved = resolve_position_with_opposite_gap(
        trigger_pos,
        trigger_size,
        panel_size,
        window_size,
        PopoverStyleArgs {
            placement: if show_below {
                PopoverPlacement::BottomStart
            } else {
                PopoverPlacement::TopStart
            },
            gap: if show_below { pad_top } else { pad_bottom },
            viewport_padding: PopoverPadding {
                top: pad_top,
                right: pad_right,
                bottom: pad_bottom,
                left: pad_left,
            },
        },
        if show_below { pad_bottom } else { pad_top },
    )?;

    // Taffy positions an absolute child from the parent's padding edge, so a bordered trigger can
    // give the panel a non-zero base offset even with zero insets. Subtract the panel's actual
    // untransformed origin so the affine lands exactly on the window-clamped target.
    Ok(PanelPosition {
        translation: panel_translation_to_origin(panel_layout_origin, resolved.origin)?,
        placement: resolved.placement,
    })
}

fn panel_translation_at_point(
    point: (f32, f32),
    panel_layout_origin: (f64, f64),
    panel_size: (f32, f32),
    window_size: (f32, f32),
    pads: (f32, f32, f32, f32),
) -> anyhow::Result<PanelPosition> {
    let (top, bottom, left, right) = pads;
    let resolved = resolve_position_with_opposite_gap(
        point,
        (0.0, 0.0),
        panel_size,
        window_size,
        PopoverStyleArgs {
            placement: PopoverPlacement::BottomStart,
            gap: 0.0,
            viewport_padding: PopoverPadding {
                top,
                right,
                bottom,
                left,
            },
        },
        0.0,
    )?;
    Ok(PanelPosition {
        translation: panel_translation_to_origin(panel_layout_origin, resolved.origin)?,
        placement: resolved.placement,
    })
}

fn panel_translation_to_origin(
    layout_origin: (f64, f64),
    destination: (f32, f32),
) -> anyhow::Result<(f64, f64)> {
    let transform = crate::devtools::widgets::portal_position::transform_from_layout_origin(
        layout_origin,
        destination,
    )?;
    let [_, _, _, _, x, y] = transform.as_coeffs();
    Ok((x, y))
}

fn panel_vertical_chrome<E>(ctx: &EventCtx<E>, panel: ElementId) -> anyhow::Result<f64> {
    let layout = ctx.taffy_layout(panel)?;
    Ok([
        layout.padding.top,
        layout.padding.bottom,
        layout.border.top,
        layout.border.bottom,
    ]
    .into_iter()
    .map(f64::from)
    .sum())
}

#[cfg(test)]
mod tests;
