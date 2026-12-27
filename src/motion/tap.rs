//! Pointer transactions publish feedback; native preparation resolves animation targets.
use super::{AnimationType, MotionController};
mod keyboard;
use crate::{
    build::{BuildContext, Widget},
    input::MouseButton,
    interaction::{PointerButtonChange, PointerButtonObserver, flags::Interaction},
    var::{StateCell, Subscription},
};

pub(super) struct TapState {
    value: StateCell<bool>,
    observer: PointerButtonObserver,
    owns_pressable: bool,
    press_surface: bool,
    keyboard: Option<keyboard::KeyboardTap>,
    _subscription: Subscription,
}
impl TapState {
    pub(super) fn new<W: Widget>(view: &W, ctx: &mut BuildContext<'_>) -> anyhow::Result<Self> {
        let owner = view.id();
        let value = StateCell::new(false);
        let output = value.clone();
        let interaction = view.interaction_handle();
        let observer = ctx.pointer_button_observer(owner, move |event| {
            match event.change {
                PointerButtonChange::Pressed {
                    button: MouseButton::Left,
                    first: true,
                } if interaction.is_enabled() && event.pointer.is_within(owner) => {
                    output.set_if_changed(true);
                }
                PointerButtonChange::Released { last: true, .. }
                | PointerButtonChange::Cancelled { .. } => {
                    output.set_if_changed(false);
                }
                _ => {}
            }
            Ok(())
        })?;
        let subscription = view.get_base().motion_subscription(owner, &value);
        Ok(Self {
            value,
            observer,
            owns_pressable: false,
            press_surface: false,
            keyboard: None,
            _subscription: subscription,
        })
    }
    fn ensure_pressable<W: Widget>(&mut self, view: &mut W) {
        if !view
            .get_base()
            .get_interaction()
            .get()
            .contains(Interaction::PRESSABLE)
        {
            view.get_base_mut().add_interaction(Interaction::PRESSABLE);
            self.owns_pressable = true;
        }
    }
    pub(super) fn configure<W: Widget>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        enabled: bool,
        press_surface: bool,
    ) -> anyhow::Result<()> {
        if enabled && self.keyboard.is_none() {
            self.keyboard = Some(keyboard::KeyboardTap::new(view, ctx, &self.value)?);
        }
        if let Some(keyboard) = &mut self.keyboard {
            keyboard.configure(view, ctx, enabled);
        }
        self.observer.set_enabled(enabled);
        self.press_surface = press_surface;
        if press_surface {
            self.ensure_pressable(view);
        }
        if !enabled {
            self.value.set_if_changed(false);
        }
        if !press_surface {
            self.value.set_if_changed(false);
            // Releasing feedback must not revoke capabilities added by the wrapped
            // control after Motion's initial configuration (focus, activation or raw input).
            let flags = view.get_base().get_interaction().get();
            let authored = flags.contains(
                Interaction::FOCUSABLE
                    | Interaction::ACTIVATABLE
                    | Interaction::NATIVE_WINDOW_CHROME,
            ) || ctx.event_hooks.on_mouse_down.callback_count(&view.id()) != 0
                || ctx.event_hooks.on_mouse_up.callback_count(&view.id()) != 0;
            if self.owns_pressable && !authored {
                view.get_base_mut()
                    .remove_interaction(Interaction::PRESSABLE);
            }
            self.owns_pressable = false;
        }
        Ok(())
    }
    pub(super) fn apply<W: Widget + crate::layout::StyleExt>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        controller: &MotionController,
    ) -> anyhow::Result<()> {
        if self.press_surface {
            self.ensure_pressable(view);
        }
        if let Some(keyboard) = &mut self.keyboard {
            keyboard.apply(view, ctx);
        }
        let active = self.value.get_val();
        if controller.0.borrow().active.contains(&AnimationType::Tap) != active {
            controller.set_active(ctx, AnimationType::Tap, active)?;
        }
        Ok(())
    }
}
impl Drop for TapState {
    fn drop(&mut self) {
        self.observer.set_enabled(false);
    }
}
