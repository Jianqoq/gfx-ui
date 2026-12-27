use crate::motion::Ease;
use peniko::kurbo::Vec2;
use std::{cell::Cell, rc::Rc, time::Duration};

#[cfg(target_os = "macos")]
mod native_menu;
mod scroll;
#[cfg(target_os = "macos")]
pub use native_menu::NativeMenuBinding;

use rustc_hash::FxHashMap;
use std::time::Instant;

use crate::{
    app::Scene,
    build::BuildContext,
    command::{CommandCatalog, CommandId, CommandSource, Keymap},
    core::id::ElementId,
    input::{CursorIcon, KeyInput},
    interaction::component_event::{Activated, Clicked, MouseDown},
    layout::LayoutTree,
    message::MessageSender,
    motion::binding::{
        BindingId, BindingTrack,
        property::{BrushKeyframe, Keyframe},
    },
    platform::{PhysicalPosition, PhysicalSize},
    scene::event_hooks::EventHooks,
    text_sys::family::Family,
    utils::async_executor::AsyncExecutor,
    window::{
        app_event::AppEvent,
        platform_window::{PlatformWindow, PlatformWindowId},
    },
};

pub use super::focus_scope::{FocusScopeInitialFocus, FocusScopeOptions, FocusScopeReturnFocus};
use crate::motion::binding::manager::MotionManager;

/// Mouse outside-dismissal timing. Click requires a matching outside press and release.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DismissPointerEvent {
    #[default]
    Press,
    Click,
}

/// Dismissal and focus-restoration policy for a non-modal transient surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissScopeOptions {
    pub dismiss_on_escape: bool,
    pub dismiss_on_outside_pointer: bool,
    pub restore_focus: bool,
    /// Consume the outside press/release (menus), or also deliver it to its real target (popovers).
    pub consume_outside_pointer: bool,
    pub outside_pointer_event: DismissPointerEvent,
}

impl Default for DismissScopeOptions {
    fn default() -> Self {
        Self {
            dismiss_on_escape: true,
            dismiss_on_outside_pointer: true,
            restore_focus: true,
            consume_outside_pointer: true,
            outside_pointer_event: DismissPointerEvent::Press,
        }
    }
}

pub struct EventCtx<'a, Event> {
    pub(crate) tree: &'a mut LayoutTree,
    pub font_system: &'a mut cosmic_text::FontSystem,
    pub(crate) default_font: Family,
    pub(crate) event_hooks: &'a mut EventHooks,
    pub(crate) command_registry: &'a mut crate::command::CommandRegistry,
    pub(crate) motion_manager: &'a mut MotionManager,
    pub(crate) global_pos: &'a FxHashMap<ElementId, (f32, f32)>,
    pub(crate) layout_global_pos: &'a FxHashMap<ElementId, (f32, f32)>,
    pub scene: &'a mut Scene,
    pub caret_blink_timer: &'a mut Option<Instant>,
    pub(crate) window: &'a PlatformWindow,
    pub event: Event,
    pub(crate) remaining_scroll_delta: (f32, f32),
    pub(crate) focus_reveal_translation: Vec2,
    pub(crate) click_propagation_stopped: bool,
    pub(crate) keyboard_activation_prevented: bool,
    pub(crate) activation_cancellation: ActivationCancellation,
    pub(crate) release_click_device: Option<crate::interaction::PointerDevice>,
    pub(crate) async_executor: &'a AsyncExecutor,
    pub(crate) redraw_signal: &'a Rc<Cell<bool>>,
}

impl EventCtx<'_, Clicked> {
    /// Prevent this click from reaching ancestor handlers and ancestor pointer activation.
    /// Other handlers on the same element still run.
    pub fn stop_propagation(&mut self) {
        self.click_propagation_stopped = true;
    }
}

#[derive(Default)]
pub(crate) struct ActivationCancellation {
    pub(crate) default_prevented: bool,
    component_action_prevented: bool,
}

impl EventCtx<'_, Activated> {
    /// The device attached to the native button release for this activation. Keyboard,
    /// accessibility and application activations have no matching pointer release.
    pub fn pointer_device(&self) -> Option<crate::interaction::PointerDevice> {
        self.release_click_device
            .or_else(|| self.scene.activation_pointer_device(self.event.source))
    }

    /// Whether a button observer requested this click to complete a recognized release gesture.
    pub fn is_pointer_release_click(&self) -> bool {
        self.release_click_device.is_some()
    }

    /// Cancel the control's default action while leaving activation callbacks running.
    pub fn prevent_default(&mut self) {
        self.activation_cancellation.prevent_default();
    }

    /// Whether the activation's default action has been canceled.
    pub fn default_prevented(&self) -> bool {
        self.activation_cancellation.default_prevented
    }

    /// Suppress component callbacks that opt into authored cancellation on this target.
    /// This does not cancel the native default action or route to other targets.
    pub fn prevent_component_action(&mut self) {
        self.activation_cancellation.prevent_component_action();
    }

    /// Whether a preceding callback on this target suppressed the component action.
    pub fn component_action_prevented(&self) -> bool {
        self.activation_cancellation.component_action_prevented
    }
}

impl ActivationCancellation {
    fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    fn prevent_component_action(&mut self) {
        self.component_action_prevented = true;
    }
}

impl EventCtx<'_, KeyInput> {
    /// Suppress semantic activation caused by this keyboard event. Other raw handlers still run.
    /// A prevented repeat leaves a Space press previously accepted for the same owner intact.
    pub fn prevent_keyboard_activation(&mut self) {
        self.keyboard_activation_prevented = true;
    }

    /// Run an explicitly bound component callback for this focused key event.
    /// The caller chooses the key and phase. Ordinary target callbacks and the activation default
    /// are outside this route, and cancellation by an earlier raw key handler is respected.
    pub fn run_keyboard_component_action(
        &mut self,
        owner: ElementId,
        action: impl FnOnce(&mut EventCtx<Activated>) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if !self.keyboard_activation_prevented
            && let Some(event) = self.scene.keyboard_component_activation(self.tree, owner)
        {
            action(&mut self.reborrow(event))?;
        }
        Ok(())
    }
}

impl<'a, Event> EventCtx<'a, Event> {
    pub(crate) fn reborrow<NextEvent>(&mut self, event: NextEvent) -> EventCtx<'_, NextEvent> {
        EventCtx {
            tree: self.tree,
            font_system: self.font_system,
            default_font: self.default_font,
            event_hooks: self.event_hooks,
            command_registry: self.command_registry,
            motion_manager: self.motion_manager,
            global_pos: self.global_pos,
            layout_global_pos: self.layout_global_pos,
            scene: self.scene,
            caret_blink_timer: self.caret_blink_timer,
            window: self.window,
            event,
            remaining_scroll_delta: (0.0, 0.0),
            focus_reveal_translation: Vec2::ZERO,
            click_propagation_stopped: false,
            keyboard_activation_prevented: false,
            activation_cancellation: ActivationCancellation::default(),
            release_click_device: None,
            async_executor: self.async_executor,
            redraw_signal: self.redraw_signal,
        }
    }

    pub fn build_context<'b>(&'b mut self) -> anyhow::Result<BuildContext<'b>> {
        Ok(BuildContext {
            tree: self.tree,
            font_system: self.font_system,
            default_font: self.default_font,
            event_hooks: self.event_hooks,
            command_registry: self.command_registry,
            motion_manager: self.motion_manager,
            scene: self.scene,
            caret_blink_timer: self.caret_blink_timer,
            redraw_signal: self.redraw_signal,
            scale_factor: self.window.scale_factor()?,
        })
    }

    /// Invoke the nearest enabled command with `id` through the current focus/modal route.
    ///
    /// This is equivalent to command automation and shortcut routing, except that the invocation
    /// source is [`CommandSource::Programmatic`]. Focus changes requested by the command remain
    /// deferred until the surrounding event transaction completes.
    pub fn invoke_command(&mut self, id: impl Into<CommandId>) -> anyhow::Result<bool> {
        let focused = self.scene.focused_component;
        self.invoke_command_from(&id.into(), CommandSource::Programmatic, focused)
    }

    /// Enumerate the commands effective for the current focus and active modal scope.
    ///
    /// This uses the same owner availability and scoped-ID fallback rules as
    /// [`Self::invoke_command`], making the result suitable for command palettes and inspectors.
    pub fn command_catalog(&self) -> CommandCatalog {
        let Some((target, boundary)) = self
            .scene
            .command_route(self.tree, self.scene.focused_component)
        else {
            return CommandCatalog::default();
        };
        self.command_registry
            .catalog(self.tree, target, boundary, |owner| {
                self.scene.command_owner_is_available(self.tree, owner)
            })
    }

    /// Whether a retained element currently accepts interaction in this window.
    ///
    /// Delegated window commands use the same live ancestor/availability policy as native
    /// command routing, including outgoing pages that remain paintable during a transition.
    pub fn is_element_available(&self, id: ElementId) -> bool {
        self.scene.command_owner_is_available(self.tree, id)
    }

    /// Mutate or inspect this window's validated user shortcut overrides.
    pub fn keymap(&mut self) -> Keymap<'_> {
        Keymap::new(self.command_registry, self.redraw_signal)
    }

    pub(crate) fn invoke_command_from(
        &mut self,
        id: &CommandId,
        source: CommandSource,
        preferred_target: Option<ElementId>,
    ) -> anyhow::Result<bool> {
        let Some((target, boundary)) = self.scene.command_route(self.tree, preferred_target) else {
            return Ok(false);
        };
        let command = self
            .command_registry
            .resolve_id(id, self.tree, target, boundary, |owner| {
                self.scene.command_owner_is_available(self.tree, owner)
            });
        match command {
            Some(command) => command.invoke(self, source),
            None => Ok(false),
        }
    }
    pub fn global_pos(&mut self, id: ElementId) -> Option<(f32, f32)> {
        self.global_pos.get(&id).cloned()
    }
    /// get the local position of the target element relative to the reference element
    pub fn local_pos(&mut self, target: ElementId, reference: ElementId) -> Option<(f32, f32)> {
        let ref_pos = self.global_pos(reference)?;
        let target_pos = self.global_pos(target)?;
        let local_x = target_pos.0 - ref_pos.0;
        let local_y = target_pos.1 - ref_pos.1;
        Some((local_x, local_y))
    }
    pub fn size(&self, id: ElementId) -> anyhow::Result<(f32, f32)> {
        self.tree.size(id)
    }
    pub fn taffy_layout(&self, id: ElementId) -> anyhow::Result<&taffy::prelude::Layout> {
        self.tree.layout(id)
    }
    pub fn content_size(&self, id: ElementId) -> anyhow::Result<(f32, f32)> {
        self.tree.content_size(id)
    }
    /// Return whether `target` is `ancestor` itself or belongs to its layout subtree.
    pub fn is_layout_descendant(&self, target: ElementId, ancestor: ElementId) -> bool {
        let Ok(node) = self.tree.node(target) else {
            return false;
        };
        node.ancestors().any(|node| node.id() == ancestor)
    }
    /// Move keyboard-visible focus after the current event/render transaction completes.
    ///
    /// Returns `false` without changing focus when `id` is missing, hidden, disabled, or not
    /// focusable. Accepted requests emit the normal [`crate::interaction::component_event::Blurred`]
    /// and [`crate::interaction::component_event::Focused`] callbacks, so component visuals and
    /// input cleanup stay synchronized. Multiple requests from one transaction coalesce to the
    /// last; [`Self::is_focused`] continues to report the committed owner until that transaction
    /// ends.
    pub fn request_focus(&mut self, id: ElementId) -> bool {
        self.request_focus_with_visibility(id, true)
    }

    /// Move focus after the current event/render transaction and choose whether its focus chrome
    /// is keyboard-visible.
    ///
    /// Pointer-driven composite controls use `false` when a child activation should establish the
    /// owning control as the keyboard target without painting a keyboard focus ring. Keyboard and
    /// explicit accessibility navigation should continue to use [`Self::request_focus`].
    pub fn request_focus_with_visibility(&mut self, id: ElementId, focus_visible: bool) -> bool {
        self.scene
            .request_focus_with_visibility(self.tree, id, focus_visible)
    }

    /// Queue the target's semantic activation after this event and its focus callbacks finish.
    ///
    /// Labels/composites reuse the target's real activation handler instead of mutating its model.
    /// The target must have a live activation handler and be enabled, visible, attached and inside
    /// the current modal domain. Availability is checked again before dispatch. This does not
    /// implicitly move focus or synthesize pointer/key events. Callback failures propagate through
    /// the enclosing event/frame transaction; failed transactions discard remaining requests.
    pub fn request_activation(&mut self, id: ElementId) -> bool {
        self.event_hooks.has_activation_handler(id) && self.scene.request_activation(self.tree, id)
    }

    /// Queue activation for a declared associated control, such as a form's submitter.
    /// Hidden associated controls are eligible. Attachment, enabled ancestry, registered
    /// activation and the active modal domain still apply at dispatch.
    pub fn request_associated_activation(&mut self, id: ElementId) -> bool {
        self.event_hooks.has_activation_handler(id)
            && self.scene.request_associated_activation(self.tree, id)
    }

    /// Clear focus after the current event transaction and emit `Blurred` for its current owner.
    ///
    /// Returns `false` when neither current nor pending focus exists.
    pub fn request_clear_focus(&mut self) -> bool {
        self.scene.request_clear_focus()
    }

    /// Activate a modal focus boundary rooted at `root`.
    ///
    /// Focus moves to `initial_focus` when it is available, otherwise to the first available
    /// descendant. Nested scopes restore their previous owner when deactivated.
    pub fn activate_focus_scope(
        &mut self,
        root: ElementId,
        initial_focus: Option<ElementId>,
        dismiss_on_escape: bool,
    ) -> bool {
        self.scene
            .activate_focus_scope(self.tree, root, initial_focus, dismiss_on_escape)
    }

    /// Activate or update independently configured keyboard, pointer and semantic boundaries.
    ///
    /// Re-activation preserves valid current focus; entry runs on opening or when a new trap
    /// excludes that owner. Closing follows the configured return-focus policy.
    pub fn activate_focus_scope_with_options(
        &mut self,
        root: ElementId,
        options: FocusScopeOptions,
    ) -> bool {
        self.scene
            .activate_focus_scope_with_options(self.tree, root, options)
    }

    /// Release this scope's keyboard, pointer, semantic and Escape boundaries at exit-start.
    ///
    /// Current focus remains committed. Its return chain survives until explicit deactivation or
    /// actual removal, using `return_focus` then. Re-activation resumes this same scope without
    /// recapturing its opener. Nested active surfaces immediately regain Escape ownership.
    pub fn suspend_focus_scope(
        &mut self,
        root: ElementId,
        return_focus: FocusScopeReturnFocus,
    ) -> bool {
        self.scene
            .suspend_focus_scope(self.tree, root, return_focus)
    }

    /// Deactivate a scope and apply its return-focus policy.
    pub fn deactivate_focus_scope(&mut self, root: ElementId) -> bool {
        self.scene.deactivate_focus_scope(root)
    }

    /// Activate a non-modal dismissal boundary for a statically owned transient surface.
    ///
    /// Unlike a focus scope, this does not trap Tab navigation or block background semantics. The
    /// active nested scope can consume Escape and/or a pointer press outside `root`. Deactivation
    /// optionally restores the focus owner captured here.
    pub fn activate_dismiss_scope(
        &mut self,
        root: ElementId,
        options: DismissScopeOptions,
    ) -> bool {
        self.scene.activate_dismiss_scope(self.tree, root, options)
    }

    /// Deactivate a non-modal dismissal boundary.
    pub fn deactivate_dismiss_scope(&mut self, root: ElementId) -> bool {
        self.scene.deactivate_dismiss_scope(root)
    }

    /// Keep an active transient scope open when pressing a peer control, allowing its click to
    /// complete normally. Other outside presses retain the usual consumed dismissal behavior.
    pub fn allow_dismiss_scope_pointer_target(
        &mut self,
        root: ElementId,
        target: ElementId,
    ) -> bool {
        self.scene.allow_dismiss_scope_pointer_target(root, target)
    }

    pub(crate) fn acknowledge_focused(&mut self, id: ElementId, focus_visible: bool) {
        self.scene.set_focused_state(id, focus_visible);
    }
    pub(crate) fn acknowledge_blurred(&mut self, id: ElementId) {
        self.scene.acknowledge_blurred(id);
    }
    /// Current pointer position/target, including stationary post-layout hover refreshes.
    pub fn pointer(&self) -> crate::interaction::WindowPointer<'_> {
        self.scene.current_pointer(self.tree)
    }

    /// The committed owner; deferred requests do not change it until this transaction ends.
    pub fn focused_element(&self) -> Option<ElementId> {
        self.scene.focused_component
    }

    pub fn is_focused(&self, id: ElementId) -> bool {
        self.scene.is_focused(id)
    }

    /// Restart the window caret blink cycle so the next rendered frame shows the caret.
    ///
    /// Text editors should call this when they gain focus or handle an editing gesture. The blink
    /// timer belongs to the window, so moving focus from another control must not inherit its
    /// current hidden phase.
    pub fn restart_caret_blink(&mut self) {
        *self.caret_blink_timer = None;
        self.request_redraw();
    }

    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        if self.scene.get_current_cursor() == icon {
            // The icon may already match when a drag begins. Still let Scene capture it so
            // subsequent hit tests cannot replace it with the element under the pointer.
            self.scene.set_current_cursor(icon);
            return;
        }
        self.scene.set_current_cursor(icon);
        self.window.set_cursor(icon);
    }

    pub fn forward_animation(&mut self, id: BindingId) -> bool {
        self.motion_manager.forward_animation(id)
    }

    pub fn forward_animation_with(
        &mut self,
        id: BindingId,
        brush: BindingTrack<impl IntoIterator<Item = BrushKeyframe>>,
        property: BindingTrack<impl IntoIterator<Item = Keyframe>>,
    ) -> bool {
        self.motion_manager
            .forward_animation_with(id, brush, property)
    }

    pub fn forward_property_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        keyframes: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        self.motion_manager
            .forward_property_animation_with(id, easing, duration, keyframes)
    }

    pub fn forward_brush_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.motion_manager
            .forward_brush_animation_with(id, easing, duration, keyframes)
    }

    pub fn forward_animation_with_brush_keyframes(
        &mut self,
        id: BindingId,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.motion_manager
            .forward_with_brush_keyframes(id, keyframes)
    }
    pub fn backward_animation_with_brush_keyframes(
        &mut self,
        id: BindingId,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.motion_manager
            .backward_with_brush_keyframes(id, keyframes)
    }

    pub fn backward_animation(&mut self, id: BindingId) -> bool {
        self.motion_manager.backward_animation(id)
    }
    pub fn backward_brush_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        brush_keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.motion_manager
            .backward_brush_animation_with(id, easing, duration, brush_keyframes)
    }
    pub fn backward_animation_with(
        &mut self,
        id: BindingId,
        brush: BindingTrack<impl IntoIterator<Item = BrushKeyframe>>,
        property: BindingTrack<impl IntoIterator<Item = Keyframe>>,
    ) -> bool {
        self.motion_manager
            .backward_animation_with(id, brush, property)
    }

    pub fn cancel_animation(&mut self, id: BindingId) -> bool {
        self.motion_manager.cancel_animation(id)
    }

    pub fn pause_animation(&mut self, id: BindingId) -> bool {
        self.motion_manager.pause_animation(id)
    }

    pub fn set_ime_allowed(&self, allowed: bool) -> anyhow::Result<()> {
        self.window.set_ime_allowed(allowed)
    }

    /// Cancel the platform's unfinished composition before an explicit edit supersedes it.
    pub fn cancel_ime_composition(&self) -> anyhow::Result<()> {
        self.window.cancel_ime_composition()
    }

    pub fn set_ime_cursor_area(
        &self,
        position: PhysicalPosition<f64>,
        size: PhysicalSize<f64>,
    ) -> anyhow::Result<()> {
        // Widget code passes logical caret rects; native IME APIs expect physical pixels.
        let ppp = self.window.scale_factor()? as f64;
        self.window.set_ime_cursor_area(
            PhysicalPosition::new(position.x * ppp, position.y * ppp),
            PhysicalSize::new(size.width * ppp, size.height * ppp),
        )
    }

    /// Match native macOS window controls to the application's reactive theme.
    /// `true` selects dark appearance, `false` selects light appearance. Keep the
    /// returned handle alive to follow updates; other platforms return a no-op handle.
    /// The binding does not retain the window after it closes.
    pub fn bind_native_window_dark_appearance(
        &self,
        dark: &crate::var::DerivedCell<bool>,
    ) -> crate::var::WatchHandle {
        #[cfg(target_os = "macos")]
        {
            self.window.bind_dark_appearance(dark)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = dark;
            crate::var::WatchHandle::default()
        }
    }

    /// Declare whether every pixel of each presented viewport is opaque.
    /// Native Metal applies this declaration to Core Binding with presented pixels;
    /// the default is false. This never changes rendered alpha or capture pixels.
    /// Bind it to the same source that controls the full-viewport background and keep
    /// the returned handle alive. The binding does not retain a closed window.
    /// Other backends return a no-op handle.
    pub fn bind_native_opaque_content(
        &self,
        opaque: &crate::var::DerivedCell<bool>,
    ) -> crate::var::WatchHandle {
        #[cfg(all(target_os = "macos", feature = "metal"))]
        {
            self.window.bind_opaque_content(opaque)
        }
        #[cfg(not(all(target_os = "macos", feature = "metal")))]
        {
            let _ = opaque;
            crate::var::WatchHandle::default()
        }
    }

    /// Request the native minimized state.
    ///
    /// # Errors
    /// Returns an error if the native window has retired.
    pub fn set_minimized(&mut self, minimized: bool) -> anyhow::Result<()> {
        self.window.set_minimized(minimized)
    }

    /// Fill newly exposed native DX12 window area with the application's theme
    /// while the next correctly sized frame is pending. Alpha is ignored.
    /// Keep the returned handle and source alive to follow theme changes.
    /// Other backends return a no-op handle; the binding never retains the window.
    pub fn bind_native_resize_background(
        &self,
        color: &crate::var::DerivedCell<crate::Color>,
    ) -> crate::var::WatchHandle {
        #[cfg(all(target_os = "windows", feature = "dx12"))]
        {
            self.window.bind_resize_background(color)
        }
        #[cfg(not(all(target_os = "windows", feature = "dx12")))]
        {
            let _ = color;
            crate::var::WatchHandle::default()
        }
    }

    /// Request the native maximized state.
    ///
    /// # Errors
    /// Returns an error if the native window has retired.
    pub fn set_maximized(&mut self, maximized: bool) -> anyhow::Result<()> {
        self.window.set_maximized(maximized)
    }

    /// Query the live native window's maximized state.
    ///
    /// # Errors
    /// Returns an error if the native window has retired.
    pub fn is_maximized(&self) -> anyhow::Result<bool> {
        self.window.is_maximized()
    }

    /// Toggle the live native window's maximized state.
    ///
    /// # Errors
    /// Returns an error if the native window has retired.
    pub fn toggle_maximized(&mut self) -> anyhow::Result<()> {
        self.window.set_maximized(!self.window.is_maximized()?)
    }
    pub fn request_redraw(&mut self) {
        // Preserve the semantic request separately from the native paint message so a window
        // latched after a non-converging frame can distinguish new work from stale WM_PAINT.
        self.redraw_signal.set(true);
        self.window.request_redraw();
    }
    pub fn request_redraw_on(&mut self, id: PlatformWindowId) -> anyhow::Result<()> {
        self.async_executor
            .sender()
            .send(AppEvent::RedrawRequested(id))?;
        Ok(())
    }
    /// Executor for the current window lifetime. Closing or dropping the window cancels this
    /// scope, including retained executor clones and asynchronous resources loaded through it.
    pub fn async_executor(&self) -> &AsyncExecutor {
        self.async_executor
    }

    pub fn sender(&self) -> &MessageSender {
        self.async_executor.sender()
    }
    pub fn spawn_async_task<F, Fut: Future<Output = anyhow::Result<()>> + Send + 'static>(
        &self,
        task: F,
    ) where
        F: FnOnce(MessageSender) -> Fut + Send + 'static,
    {
        self.async_executor.spawn(task);
    }
    pub fn window_id(&self) -> PlatformWindowId {
        self.window.id()
    }
    pub fn window_size(&self) -> anyhow::Result<(f32, f32)> {
        self.window.inner_size()
    }

    /// Opens an owned native file chooser. Cancel returns None.
    ///
    /// The operating system runs a modal dialog on the current UI thread until it is closed.
    /// File paths are returned in the order provided by the platform.
    pub fn open_files(
        &mut self,
        options: crate::platform::file_dialog::OpenFileOptions<'_>,
    ) -> anyhow::Result<Option<Vec<std::path::PathBuf>>> {
        crate::platform::file_dialog::open(self.window, options)
    }
}

impl<'a> EventCtx<'a, MouseDown> {
    /// Enter the operating system's native move loop directly from the pointer-down handler.
    ///
    /// Starting before the first move keeps the pressed pointer sequence intact for both human and
    /// programmatic drags, while the native backend supplies Aero Snap and system animations.
    pub fn native_drag_window(&mut self) {
        // Defer the blocking native move loop until this UI callback releases its mutable scene
        // borrow. WindowEventVisitor then installs a modal render dispatcher before entering it.
        self.scene.request_native_window_drag();
    }
}

#[cfg(test)]
mod activation_cancellation_tests {
    use super::ActivationCancellation;

    #[test]
    fn component_action_and_native_default_are_cancelled_independently() {
        let mut native = ActivationCancellation::default();
        native.prevent_default();
        assert!(native.default_prevented);
        assert!(!native.component_action_prevented);

        let mut component = ActivationCancellation::default();
        component.prevent_component_action();
        assert!(!component.default_prevented);
        assert!(component.component_action_prevented);
    }
}
