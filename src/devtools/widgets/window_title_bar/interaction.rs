use std::{cell::Cell, rc::Rc};

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, Widget},
    elements::Rect,
    input::CursorIcon,
    var::StateCell,
};

use crate::devtools::widgets::visual_progress::VisualProgress;

/// Install shared pointer and keyboard-focus feedback for a native window control.
///
/// Hover and focus intentionally drive one visual state. Treating them independently lets a
/// hover-out reverse the animation while the same control still owns keyboard focus.
pub(super) fn install_control_transition(
    ctx: &mut BuildContext,
    target: &mut Box<Rect>,
    progress: &StateCell<f32>,
    transition: Option<MotionPolicy>,
) {
    target.cursor_icon(CursorIcon::Pointer);
    let driver = VisualProgress::new(ctx, target.as_mut(), progress, transition);
    if !driver.is_present() {
        return;
    }

    let state = Rc::new(ControlVisualState::default());
    target.on_hovered(ctx, {
        let state = state.clone();
        let driver = driver.clone();
        move |event_ctx| {
            if let Some(active) = state.set_hovered(true) {
                driver.apply(event_ctx, active);
            }
            Ok(())
        }
    });
    target.on_hovered_out(ctx, {
        let state = state.clone();
        let driver = driver.clone();
        move |event_ctx| {
            if let Some(active) = state.set_hovered(false) {
                driver.apply(event_ctx, active);
            }
            Ok(())
        }
    });
    target.on_focused(ctx, {
        let state = state.clone();
        let driver = driver.clone();
        move |event_ctx| {
            if let Some(active) = state.set_focus_visible(event_ctx.event.is_focus_visible()) {
                driver.apply(event_ctx, active);
            }
            Ok(())
        }
    });
    target.on_blurred(ctx, move |event_ctx| {
        if let Some(active) = state.set_focus_visible(false) {
            driver.apply(event_ctx, active);
        }
        Ok(())
    });
}

#[derive(Default)]
struct ControlVisualState {
    hovered: Cell<bool>,
    focus_visible: Cell<bool>,
}

impl ControlVisualState {
    fn set_hovered(&self, hovered: bool) -> Option<bool> {
        self.update(&self.hovered, hovered)
    }

    fn set_focus_visible(&self, focus_visible: bool) -> Option<bool> {
        self.update(&self.focus_visible, focus_visible)
    }

    fn update(&self, field: &Cell<bool>, value: bool) -> Option<bool> {
        let was_active = self.is_active();
        field.set(value);
        let is_active = self.is_active();
        (was_active != is_active).then_some(is_active)
    }

    fn is_active(&self) -> bool {
        self.hovered.get() || self.focus_visible.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_and_focus_drive_one_visual_without_restarting_it() {
        let state = ControlVisualState::default();

        assert_eq!(state.set_hovered(true), Some(true));
        assert_eq!(state.set_focus_visible(true), None);
        assert_eq!(state.set_hovered(false), None);
        assert_eq!(state.set_focus_visible(false), Some(false));
    }

    #[test]
    fn pointer_focus_does_not_activate_keyboard_focus_feedback() {
        let state = ControlVisualState::default();

        assert_eq!(state.set_focus_visible(false), None);
        assert!(!state.is_active());
        assert_eq!(state.set_focus_visible(true), Some(true));
        assert_eq!(state.set_focus_visible(false), Some(false));
    }
}
