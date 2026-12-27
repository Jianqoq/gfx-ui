//! Focus-scoped native binding of Motion's Enter press state; no synthetic clicks or timers.
use crate::{
    build::{BuildContext, Widget},
    input::{ElementState, Key, NamedKey},
    interaction::{KeyboardObserver, WindowKeyEvent, flags::Interaction},
    layout::StyleExt,
    scene::event_hooks::HandlerLease,
    var::StateCell,
};
use gfx_motion::gestures::{KeyboardPress, PressPhase};
use std::{cell::RefCell, rc::Rc};

pub(super) struct KeyboardTap {
    press: Rc<RefCell<KeyboardPress>>,
    value: StateCell<bool>,
    observer: KeyboardObserver,
    hooks: Option<[HandlerLease; 2]>,
    enabled: bool,
}
impl KeyboardTap {
    pub fn new<W: Widget>(
        view: &W,
        ctx: &mut BuildContext<'_>,
        value: &StateCell<bool>,
    ) -> anyhow::Result<Self> {
        let owner = view.id();
        let press = Rc::new(RefCell::new(KeyboardPress::default()));
        let state = press.clone();
        let output = value.clone();
        let interaction = view.interaction_handle();
        let dragging = ctx
            .window_shared(super::super::drag::registry::Registry::default)
            .upgrade()
            .expect("live window drag state");
        let observer = ctx.keyboard_observer(owner, move |event| {
            let phase = match event {
                WindowKeyEvent::Cancelled => state.borrow_mut().blur(),
                WindowKeyEvent::Input { target, .. }
                    if target != Some(owner) || !interaction.is_enabled() =>
                {
                    state.borrow_mut().blur()
                }
                WindowKeyEvent::Input { input, .. }
                    if input.logical_key == Key::Named(NamedKey::Enter) =>
                {
                    match input.state {
                        ElementState::Pressed => state.borrow_mut().enter_down(output.get_val()),
                        ElementState::Released => state.borrow_mut().enter_up(),
                    }
                }
                _ => None,
            };
            match phase {
                Some(PressPhase::Start) if !dragging.is_active() => {
                    output.set_if_changed(true);
                }
                Some(PressPhase::End | PressPhase::Cancel) => {
                    output.set_if_changed(false);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            press,
            value: value.clone(),
            observer,
            hooks: None,
            enabled: false,
        })
    }
    fn cancel(&self) {
        let phase = self.press.borrow_mut().blur();
        if phase.is_some() {
            self.value.set_if_changed(false);
        }
    }
    pub fn configure<W: Widget>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        enabled: bool,
    ) {
        let hooks_ready = if enabled {
            self.hooks
                .as_ref()
                .is_some_and(|hooks| hooks.iter().all(HandlerLease::is_alive))
        } else {
            self.hooks.is_none()
        };
        if self.enabled == enabled && hooks_ready {
            return;
        }
        let owner = view.id();
        if enabled && !self.enabled {
            // press() supplies tabindex=0 to an otherwise unfocusable element. It leaves that
            // attribute after listener cleanup; native focusability follows the same lifetime.
            view.get_base_mut().add_interaction(Interaction::FOCUSABLE);
        }
        self.enabled = enabled;
        if !enabled
            || self
                .hooks
                .as_ref()
                .is_some_and(|hooks| !hooks.iter().all(HandlerLease::is_alive))
        {
            self.hooks = None;
        }
        ctx.event_hooks.on_focused.prune_retired(owner);
        ctx.event_hooks.on_blurred.prune_retired(owner);
        if enabled && self.hooks.is_none() {
            let observer = self.observer.clone();
            let interaction = view.interaction_handle();
            let focused = ctx.event_hooks.on_focused.register_owned(owner, move |_| {
                observer.set_enabled(interaction.is_enabled());
                Ok(())
            });
            let observer = self.observer.clone();
            let press = self.press.clone();
            let value = self.value.clone();
            let blurred = ctx.event_hooks.on_blurred.register_owned(owner, move |_| {
                observer.set_enabled(false);
                let phase = press.borrow_mut().blur();
                if phase.is_some() {
                    value.set_if_changed(false);
                }
                Ok(())
            });
            self.hooks = Some([focused, blurred]);
        }
        self.observer
            .set_enabled(enabled && ctx.scene.is_focused(owner));
        if !enabled {
            self.cancel();
        }
    }
    pub fn apply<W: Widget + StyleExt>(&mut self, view: &mut W, ctx: &mut BuildContext<'_>) {
        if !self.enabled {
            return;
        }
        self.configure(view, ctx, self.enabled);
        let available = self.enabled
            && ctx.scene.is_focused(view.id())
            && view.is_visible()
            && view.interaction_handle().is_enabled()
            && !ctx.scene.is_presentation_only(ctx.tree, view.id());
        self.observer.set_enabled(available);
        if !available {
            self.cancel();
        }
    }
}
impl Drop for KeyboardTap {
    fn drop(&mut self) {
        self.observer.set_enabled(false);
    }
}
