use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, Widget},
    elements::Rect,
    input::{CursorIcon, MouseButton},
    var::{DerivedCell, StateCell},
};

use crate::devtools::widgets::visual_progress::VisualProgress;

#[allow(clippy::too_many_arguments)]
pub(super) fn install_option_feedback(
    ctx: &mut BuildContext,
    target: &mut Box<Rect>,
    enabled: &StateCell<bool>,
    highlighted: &DerivedCell<bool>,
    hover_owns_visual: &StateCell<bool>,
    hover_progress: &StateCell<f32>,
    press_progress: &StateCell<f32>,
    hover_transition: Option<MotionPolicy>,
    press_transition: Option<MotionPolicy>,
) {
    target.cursor_icon(CursorIcon::Pointer);
    let hover = VisualProgress::new(ctx, target.as_mut(), hover_progress, hover_transition);
    let press = VisualProgress::new(ctx, target.as_mut(), press_progress, press_transition);

    if hover.is_present() {
        target.on_hovered(ctx, {
            let hover = hover.clone();
            let highlighted = highlighted.clone();
            let hover_owns_visual = hover_owns_visual.clone();
            let enabled = enabled.clone();
            move |event_ctx| {
                if enabled.get_val() {
                    // A pointer entry normally owns the gradual highlight. If the row was already
                    // the active descendant, its endpoint owns the visual while the reset hover
                    // progress catches up invisibly; otherwise re-entering through a scrollbar
                    // would expose progress zero for one frame.
                    hover_owns_visual.set_if_changed(!highlighted.get_val());
                    hover.forward(event_ctx);
                }
                Ok(())
            }
        });
    }

    if hover.is_present() || press.is_present() {
        target.on_hovered_out(ctx, {
            let hover = hover.clone();
            let press = press.clone();
            let hover_owns_visual = hover_owns_visual.clone();
            move |event_ctx| {
                hover_owns_visual.set_if_changed(false);
                hover.backward(event_ctx);
                press.backward(event_ctx);
                Ok(())
            }
        });

        target.on_visible(ctx, {
            let hover_owns_visual = hover_owns_visual.clone();
            move |event_ctx| {
                if !event_ctx.event.visible {
                    hover_owns_visual.set_if_changed(false);
                }
                Ok(())
            }
        });
    }

    if press.is_present() {
        target.on_mouse_down(ctx, MouseButton::Left, {
            let press = press.clone();
            let enabled = enabled.clone();
            move |event_ctx| {
                if enabled.get_val() {
                    press.forward(event_ctx);
                }
                Ok(())
            }
        });
        target.on_mouse_up(ctx, MouseButton::Left, move |event_ctx| {
            press.backward(event_ctx);
            Ok(())
        });
    }
}
