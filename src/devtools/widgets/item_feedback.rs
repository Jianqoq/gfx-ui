use std::time::Duration;

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, InteractionHandle, Widget},
    input::{Key, MouseButton, NamedKey},
    var::{DerivedCell, StateCell, batch},
};

use crate::devtools::widgets::feedback_progress::FeedbackProgress;

/// Logical item state supplied by a collection or application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemState {
    pub highlighted: bool,
    pub selected: bool,
    pub enabled: bool,
}

impl Default for ItemState {
    fn default() -> Self {
        Self {
            highlighted: false,
            selected: false,
            enabled: true,
        }
    }
}

/// One palette-independent visual state emitted by [`ItemFeedback`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemVisualState {
    pub enabled: bool,
    pub selected: bool,
    pub highlight_progress: f32,
    pub press_progress: f32,
}

impl Default for ItemVisualState {
    fn default() -> Self {
        Self {
            enabled: true,
            selected: false,
            highlight_progress: 0.0,
            press_progress: 0.0,
        }
    }
}

/// Independent transition policy for item highlight and press feedback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemFeedbackTransitions {
    pub highlight: Option<MotionPolicy>,
    pub press: Option<MotionPolicy>,
}

impl Default for ItemFeedbackTransitions {
    fn default() -> Self {
        Self {
            highlight: Some(MotionPolicy::Animated(Duration::from_millis(120))),
            press: Some(MotionPolicy::Animated(Duration::from_millis(100))),
        }
    }
}

/// Shared hover, keyboard-focus, press, visibility, and pooled-rebind feedback for item surfaces.
///
/// This controller never mutates selection or application data. Consumers bind the returned
/// [`ItemVisualState`] to their own palette and call [`Self::rebind`] whenever a pooled surface
/// changes logical identity.
#[derive(Clone)]
pub struct ItemFeedback {
    item: StateCell<ItemState>,
    hovered: StateCell<bool>,
    keyboard_focused: StateCell<bool>,
    visual: DerivedCell<ItemVisualState>,
    highlight: FeedbackProgress,
    press: FeedbackProgress,
    interaction: InteractionHandle,
}

impl ItemFeedback {
    pub fn install(
        ctx: &mut BuildContext,
        target: &mut impl Widget,
        state: ItemState,
        transitions: ItemFeedbackTransitions,
    ) -> Self {
        let item = StateCell::new(state);
        let hovered = StateCell::new(false);
        let keyboard_focused = StateCell::new(false);
        let highlight_progress = StateCell::new(if state.highlighted && state.enabled {
            1.0
        } else {
            0.0
        });
        let press_progress = StateCell::new(0.0);
        let visual = DerivedCell::new(ItemVisualState::default());
        bind_visual(&visual, &item, &highlight_progress, &press_progress);
        let highlight =
            FeedbackProgress::new(ctx, target, highlight_progress, transitions.highlight);
        let press = FeedbackProgress::new(ctx, target, press_progress, transitions.press);
        let interaction = target.interaction_handle();
        interaction.set_enabled(state.enabled);

        if highlight.is_present() {
            let item_in = item.clone();
            let hovered_in = hovered.clone();
            let focused_in = keyboard_focused.clone();
            let highlight_in = highlight.clone();
            target.on_hovered(ctx, move |_| {
                hovered_in.set(true);
                apply_highlight(&highlight_in, &item_in, &hovered_in, &focused_in);
                Ok(())
            });
            let item_out = item.clone();
            let hovered_out = hovered.clone();
            let focused_out = keyboard_focused.clone();
            let highlight_out = highlight.clone();
            let press_out = press.clone();
            target.on_hovered_out(ctx, move |_| {
                hovered_out.set(false);
                apply_highlight(&highlight_out, &item_out, &hovered_out, &focused_out);
                press_out.apply(false);
                Ok(())
            });
            let item_focus = item.clone();
            let hovered_focus = hovered.clone();
            let keyboard_focus = keyboard_focused.clone();
            let highlight_focus = highlight.clone();
            target.on_focused(ctx, move |event_ctx| {
                keyboard_focus.set(event_ctx.event.is_focus_visible());
                apply_highlight(
                    &highlight_focus,
                    &item_focus,
                    &hovered_focus,
                    &keyboard_focus,
                );
                Ok(())
            });
            let item_blur = item.clone();
            let hovered_blur = hovered.clone();
            let keyboard_blur = keyboard_focused.clone();
            let highlight_blur = highlight.clone();
            target.on_blurred(ctx, move |_| {
                keyboard_blur.set(false);
                apply_highlight(&highlight_blur, &item_blur, &hovered_blur, &keyboard_blur);
                Ok(())
            });
        }

        if press.is_present() {
            let item_down = item.clone();
            let press_down = press.clone();
            target.on_mouse_down(ctx, MouseButton::Left, move |_| {
                if item_down.get_val().enabled {
                    press_down.apply(true);
                }
                Ok(())
            });
            let press_up = press.clone();
            target.on_mouse_up(ctx, MouseButton::Left, move |_| {
                press_up.apply(false);
                Ok(())
            });
            let item_key = item.clone();
            let press_key = press.clone();
            target.on_keyboard_input(ctx, move |event_ctx, _| {
                let key = &event_ctx.event.logical_key;
                if matches!(key, Key::Named(NamedKey::Space | NamedKey::Enter)) {
                    press_key
                        .apply(event_ctx.event.state.is_pressed() && item_key.get_val().enabled);
                }
                Ok(())
            });
        }

        let visible_item = item.clone();
        let visible_hovered = hovered.clone();
        let visible_focus = keyboard_focused.clone();
        let visible_highlight = highlight.clone();
        let visible_press = press.clone();
        target.on_visible(ctx, move |event_ctx| {
            visible_press.settle(false);
            if event_ctx.event.visible {
                apply_highlight(
                    &visible_highlight,
                    &visible_item,
                    &visible_hovered,
                    &visible_focus,
                );
            } else {
                visible_hovered.set(false);
                visible_focus.set(false);
                visible_highlight.settle(false);
            }
            Ok(())
        });

        Self {
            item,
            hovered,
            keyboard_focused,
            visual,
            highlight,
            press,
            interaction,
        }
    }

    pub fn visual(&self) -> &DerivedCell<ItemVisualState> {
        &self.visual
    }

    pub fn state(&self) -> ItemState {
        self.item.get_val()
    }

    /// Replaces pooled item identity and retires transient feedback owned by the previous item.
    pub fn rebind(&self, state: ItemState) {
        // Publish one coherent identity replacement. A synchronous visual observer may rebind
        // again; all writes for this request must finish before that newer request can begin.
        batch(|| {
            self.item.set(state);
            self.interaction.set_enabled(state.enabled);
            self.keyboard_focused.set(false);
            self.press.settle(false);
            if !state.enabled {
                self.hovered.set(false);
            }
            self.highlight
                .settle(state.enabled && (state.highlighted || self.hovered.get_val()));
        });
    }
}

fn apply_highlight(
    progress: &FeedbackProgress,
    item: &StateCell<ItemState>,
    hovered: &StateCell<bool>,
    keyboard_focused: &StateCell<bool>,
) {
    let state = item.get_val();
    progress.apply(
        state.enabled && (state.highlighted || hovered.get_val() || keyboard_focused.get_val()),
    );
}

fn bind_visual(
    visual: &DerivedCell<ItemVisualState>,
    item: &StateCell<ItemState>,
    highlight: &StateCell<f32>,
    press: &StateCell<f32>,
) {
    visual.clear_bindings();
    visual.bind_cell(item, {
        let highlight = highlight.clone();
        let press = press.clone();
        move |item| compose_visual(item, highlight.get_val(), press.get_val())
    });
    visual.bind_cell(highlight, {
        let item = item.clone();
        let press = press.clone();
        move |highlight| compose_visual(item.get_val(), highlight, press.get_val())
    });
    visual.bind_cell(press, {
        let item = item.clone();
        let highlight = highlight.clone();
        move |press| compose_visual(item.get_val(), highlight.get_val(), press)
    });
}

fn compose_visual(item: ItemState, highlight: f32, press: f32) -> ItemVisualState {
    ItemVisualState {
        enabled: item.enabled,
        selected: item.selected,
        highlight_progress: if item.enabled {
            highlight.clamp(0.0, 1.0)
        } else {
            0.0
        },
        press_progress: if item.enabled {
            press.clamp(0.0, 1.0)
        } else {
            0.0
        },
    }
}

#[cfg(test)]
mod tests;
