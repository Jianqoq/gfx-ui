use std::{cell::Cell, rc::Rc, sync::Arc};

mod automation;
pub(crate) mod commands;
mod event_handlers;

pub(crate) use automation::AutomationScrollPlan;
use commands::{ActiveShortcut, consume_active_shortcut};

use rustc_hash::FxHashMap;
use std::time::{Duration, Instant};

use crate::command::{CommandRegistry, CommandSource};
use crate::elements::build::WidgetTraceCollect;
use crate::elements::build::{BuildContext, Widget, WidgetInit};
use crate::frame::FrameAttempt;
use crate::ids::ElementId;
use crate::interaction::mouse_handler::{MouseButton, MouseEvent};
use crate::interaction::{
    PointerDevice, flags::KeyboardActivationPolicy, keyboard::input::KeyInput,
};
use crate::layout::LayoutTree;
use crate::motion::binding::manager::{MotionManager, MotionSchedule};
use crate::rendering::{
    capture::CaptureSize,
    screenshot::{Screenshot, ScreenshotRegion},
};
use crate::scene::scene::{
    SceneEvent, cancel_interaction_requests_on_error, drain_interaction_requests,
    handle_cancellation, handle_event,
};
use crate::text_sys::family::Family;
use crate::text_sys::font_defaults::{
    configure_default_families, require_default_font, validate_default_font, with_text_locale,
};
use crate::utils::async_executor::AsyncExecutor;
use crate::window::platform_window::PlatformWindow;
use crate::window::surface_sizes::SurfaceSizes;
use crate::{
    input::{ElementState, Ime, Key, ModifiersState, NamedKey},
    renderer::{Renderer, RendererFrame},
    scene::{event_hooks::EventHooks, scene::Scene},
};

pub struct UI<W: Widget> {
    pub tree: LayoutTree,
    pub(crate) global_pos: FxHashMap<ElementId, (f32, f32)>,
    pub(crate) layout_global_pos: FxHashMap<ElementId, (f32, f32)>,
    pub(crate) event_hooks: EventHooks,
    pub(crate) command_registry: CommandRegistry,
    pub motion_manager: MotionManager,

    pub font_system: cosmic_text::FontSystem,

    pub(crate) scene: Scene,
    pub(crate) renderer: Renderer,
    pub(crate) show_caret: bool,
    pub(crate) caret_blink_timer: Option<Instant>,
    pub(crate) caret_blink_interval: Duration,

    pub(crate) root_widget: Option<Box<W>>,
    pub(crate) window: Arc<PlatformWindow>,
    pub(crate) redraw_signal: Rc<Cell<bool>>,
    default_font: Family,
    escape_dismiss_key_active: bool,
    active_command_shortcuts: Vec<ActiveShortcut>,
    pub(crate) devtools: Option<crate::devtools::DevtoolsTargetState>,
}

pub struct UIBuilder {
    layouts: LayoutTree,
    event_hooks: EventHooks,
    command_registry: CommandRegistry,
    motion_manager: MotionManager,
    font_system: cosmic_text::FontSystem,
    scene: Scene,
    caret_blink_timer: Option<Instant>,
    window: Arc<PlatformWindow>,
    renderer: Renderer,
    redraw_signal: Rc<Cell<bool>>,
    default_font: Family,
}

pub(crate) struct WindowRenderConfig<'a> {
    pub(crate) render_config: crate::rendering::config::RenderConfig,
    pub(crate) show_profile: bool,
    pub(crate) retained: bool,
    pub(crate) default_font: Option<Family>,
    pub(crate) text_locale: Option<&'a str>,
}

impl UIBuilder {
    pub async fn new(
        window: Arc<PlatformWindow>,
        sizes: SurfaceSizes,
        fonts: &[cosmic_text::fontdb::Source],
        show_profile: bool,
        default_font: Option<Family>,
    ) -> anyhow::Result<Self> {
        Self::new_configured(
            window,
            sizes,
            fonts,
            WindowRenderConfig {
                render_config: Default::default(),
                show_profile,
                retained: true,
                default_font,
                text_locale: None,
            },
        )
    }

    pub(crate) fn new_for_window_boxed(
        window: Arc<PlatformWindow>,
        sizes: SurfaceSizes,
        fonts: &[cosmic_text::fontdb::Source],
        config: WindowRenderConfig<'_>,
    ) -> anyhow::Result<Box<Self>> {
        Self::new_configured(window, sizes, fonts, config).map(Box::new)
    }

    fn new_configured(
        window: Arc<PlatformWindow>,
        sizes: SurfaceSizes,
        fonts: &[cosmic_text::fontdb::Source],
        config: WindowRenderConfig<'_>,
    ) -> anyhow::Result<Self> {
        let WindowRenderConfig {
            render_config,
            show_profile,
            retained,
            default_font,
            text_locale,
        } = config;
        let mut tree = LayoutTree::new();
        tree.disable_rounding();
        let resolved_default_font = require_default_font(default_font)?;
        let optical = match resolved_default_font {
            Family::Optical(family) => Some(family),
            _ => None,
        };
        let private_families = optical
            .into_iter()
            .flat_map(|family| family.faces().iter().map(|font| font.name()))
            .collect::<Vec<_>>();
        let mut font_system = with_text_locale(
            cosmic_text::FontSystem::new_with_fonts(
                fonts
                    .iter()
                    .cloned()
                    .chain(optical.into_iter().flat_map(|family| family.sources())),
            ),
            text_locale,
            &private_families,
        );
        configure_default_families(&mut font_system, &private_families);
        validate_default_font(&font_system, resolved_default_font)?;
        let renderer = Renderer::new(
            window.clone(),
            sizes,
            crate::renderer::RendererOptions {
                show_profile,
                retained,
                default_font: resolved_default_font,
                render_config,
            },
        )?;

        Ok(Self {
            layouts: tree,
            font_system,
            event_hooks: EventHooks::default(),
            command_registry: CommandRegistry::default(),
            motion_manager: MotionManager::default(),
            scene: Scene::default(),
            caret_blink_timer: None,
            window,
            renderer,
            redraw_signal: Rc::new(Cell::new(false)),
            default_font: resolved_default_font,
        })
    }

    pub fn build_context<'a>(&'a mut self) -> BuildContext<'a> {
        BuildContext {
            tree: &mut self.layouts,
            font_system: &mut self.font_system,
            default_font: self.default_font,
            event_hooks: &mut self.event_hooks,
            command_registry: &mut self.command_registry,
            motion_manager: &mut self.motion_manager,
            scene: &mut self.scene,
            caret_blink_timer: &mut self.caret_blink_timer,
            redraw_signal: &self.redraw_signal,
            scale_factor: self.renderer.scale_factor(),
        }
    }
    pub fn build<W: Widget>(self, blink_interval: Duration, root_widget: Box<W>) -> UI<W> {
        *Box::new(self).build_boxed(blink_interval, root_widget)
    }

    pub(crate) fn build_boxed<W: Widget>(
        self: Box<Self>,
        blink_interval: Duration,
        root_widget: Box<W>,
    ) -> Box<UI<W>> {
        let mut builder = *self;
        builder.scene.set_focus_root(root_widget.id());
        Box::new(UI {
            tree: builder.layouts,
            global_pos: FxHashMap::default(),
            layout_global_pos: FxHashMap::default(),
            event_hooks: builder.event_hooks,
            command_registry: builder.command_registry,
            motion_manager: builder.motion_manager,
            show_caret: false,
            caret_blink_timer: builder.caret_blink_timer,
            caret_blink_interval: blink_interval,
            scene: builder.scene,
            font_system: builder.font_system,
            window: builder.window,
            renderer: builder.renderer,
            root_widget: Some(root_widget),
            redraw_signal: builder.redraw_signal,
            default_font: builder.default_font,
            escape_dismiss_key_active: false,
            active_command_shortcuts: Vec::new(),
            devtools: None,
        })
    }
}

fn scroll_navigation(
    input: &KeyInput,
    modifiers: ModifiersState,
) -> Option<crate::interaction::component_event::ScrollNavigation> {
    use crate::interaction::component_event::ScrollNavigation::*;
    if input.state != ElementState::Pressed
        || modifiers
            .intersects(ModifiersState::ALT | ModifiersState::SUPER | ModifiersState::ALT_GRAPH)
    {
        return None;
    }
    let navigation = match input.logical_key {
        Key::Named(NamedKey::ArrowLeft) => Left,
        Key::Named(NamedKey::ArrowRight) => Right,
        Key::Named(NamedKey::ArrowUp) => Up,
        Key::Named(NamedKey::ArrowDown) => Down,
        Key::Named(NamedKey::PageUp) => PageUp,
        Key::Named(NamedKey::PageDown) => PageDown,
        Key::Named(NamedKey::Space) if modifiers.shift_key() => SpacePageUp,
        Key::Named(NamedKey::Space) => SpacePageDown,
        Key::Named(NamedKey::Home) => Home,
        Key::Named(NamedKey::End) => End,
        _ => return None,
    };
    // Control keeps its shortcut meaning except for unshifted Home and End.
    if modifiers.control_key() && (modifiers.shift_key() || !matches!(navigation, Home | End)) {
        return None;
    }
    Some(navigation)
}

impl<W: Widget> UI<W> {
    pub(crate) fn enable_devtools(&mut self, session: crate::devtools::DevtoolsSession) {
        self.devtools = Some(crate::devtools::DevtoolsTargetState::new(
            session,
            &self.window,
            &self.redraw_signal,
        ));
    }

    pub(crate) fn disable_devtools(&mut self) -> crate::errors::Result<()>
    where
        W: WidgetTraceCollect,
    {
        let Some(devtools) = self.devtools.take() else {
            return Ok(());
        };
        let result = match self.root_widget.as_deref_mut() {
            Some(root) => devtools.detach(root, &mut self.tree),
            None => Ok(()),
        };
        self.redraw_signal.set(true);
        self.window.request_redraw();
        result
    }

    pub(crate) fn capture_widget<C: Widget>(
        &mut self,
        size: CaptureSize,
        build: impl FnOnce(&mut BuildContext<'_>) -> crate::errors::Result<Box<C>>,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<Screenshot> {
        let mut tree = LayoutTree::new();
        tree.disable_rounding();
        let mut event_hooks = EventHooks::default();
        let mut command_registry = CommandRegistry::default();
        let mut motion_manager = MotionManager::default();
        let mut scene = Scene::default();
        scene.pixel_align = self.scene.pixel_align;
        scene.window_focused = self.scene.window_focused;
        let mut caret_blink_timer = None;
        let redraw_signal = Rc::new(Cell::new(false));
        let root = {
            let mut context = BuildContext {
                tree: &mut tree,
                font_system: &mut self.font_system,
                default_font: self.default_font,
                event_hooks: &mut event_hooks,
                command_registry: &mut command_registry,
                motion_manager: &mut motion_manager,
                scene: &mut scene,
                caret_blink_timer: &mut caret_blink_timer,
                redraw_signal: &redraw_signal,
                scale_factor: size.scale_factor,
            };
            build(&mut context)?
        };
        scene.set_focus_root(root.id());
        let mut root = Some(root);
        let mut global_pos = FxHashMap::default();
        let mut layout_global_pos = FxHashMap::default();

        run_capture_transaction(&mut scene, &redraw_signal, |scene| {
            self.renderer.capture(
                &mut root,
                RendererFrame {
                    tree: &mut tree,
                    global_pos: &mut global_pos,
                    layout_global_pos: &mut layout_global_pos,
                    font_system: &mut self.font_system,
                    event_hooks: &mut event_hooks,
                    command_registry: &mut command_registry,
                    motion_manager: &mut motion_manager,
                    scene,
                    window: &self.window,
                    caret_blink_timer: &mut caret_blink_timer,
                    show_caret: false,
                    async_executor,
                    redraw_signal: &redraw_signal,
                    screenshot_region: None,
                    advance_frame_inputs: false,
                    devtools: None,
                },
                size,
            )
        })
    }

    fn widget_path_ids(&self, id: ElementId) -> anyhow::Result<Vec<ElementId>> {
        let mut path: Vec<_> = self
            .tree
            .node(id)?
            .ancestors()
            .map(|node| node.id())
            .collect();
        path.reverse();
        Ok(path)
    }

    pub fn widget_path_string(&self, id: ElementId, leaf_widget: &'static str) -> String {
        let mut segments = match self.widget_path_ids(id) {
            Ok(path) => path
                .iter()
                .map(|item| format!("{item:?}"))
                .collect::<Vec<_>>(),
            Err(error) => vec![format!("unavailable layout path: {error}")],
        };
        segments.push(format!("widget({leaf_widget})"));
        segments.join(" -> ")
    }

    pub fn resize_viewport(&mut self, sizes: SurfaceSizes) -> crate::errors::Result<()> {
        self.renderer.resize_viewport(sizes)
    }

    pub fn has_active_caret(&self) -> bool {
        self.focused()
    }

    pub fn next_caret_toggle_time(&self) -> Option<Instant> {
        if self.has_active_caret() {
            self.caret_blink_timer
        } else {
            None
        }
    }

    pub fn update_caret(&mut self) -> bool {
        if !self.has_active_caret() {
            self.caret_blink_timer = None;
            return false;
        }

        let now = Instant::now();

        // 如果还没有设置定时器，初始化它
        if self.caret_blink_timer.is_none() {
            self.caret_blink_timer = Some(now + self.caret_blink_interval);
            self.show_caret = true;
            return false;
        }

        // 检查是否到了切换时间
        if let Some(next_toggle) = self.caret_blink_timer.as_mut()
            && now >= *next_toggle
        {
            self.show_caret = !self.show_caret;
            *next_toggle = now + self.caret_blink_interval;
            return true; // 需要重绘
        }

        false
    }

    #[inline]
    pub fn has_running_animations(&self) -> bool {
        self.motion_manager.has_running_animations()
    }

    #[inline]
    pub(crate) fn animation_schedule(&self, now: Instant) -> MotionSchedule {
        self.motion_manager.schedule(now)
    }

    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.scene.is_dragging()
    }

    fn retire_unavailable_focus(&mut self, async_executor: &AsyncExecutor) -> anyhow::Result<bool> {
        let Some(event) = self.scene.take_unavailable_focus_event(&self.tree) else {
            return Ok(false);
        };
        handle_event(self, &event, async_executor)?;
        Ok(true)
    }

    /// Resolve the raw-input owner captured at the start of this input transaction.
    ///
    /// If retained focus became hidden, disabled, or otherwise unavailable, dispatch its normal
    /// blur cleanup but suppress the originating payload. A blur callback may focus another
    /// control, but that new owner must not receive a key or IME event that began elsewhere.
    fn raw_input_target(
        &mut self,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<Option<ElementId>> {
        if self.retire_unavailable_focus(async_executor)? {
            return Ok(None);
        }
        Ok(self.scene.focused_component)
    }

    pub fn handle_keyboard_input(
        &mut self,
        key_event: KeyInput,
        modifiers: ModifiersState,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        let (focused, focus_event) = self
            .scene
            .prepare_keyboard_focus(&self.tree, &key_event, modifiers);
        let modality_update = matches!(focus_event, SceneEvent::Focused(_));
        if !matches!(focus_event, SceneEvent::None) {
            handle_event(self, &focus_event, async_executor)?;
        }
        if let Some(observers) = &self.scene.keyboard_observers {
            let result = observers.notify(
                crate::interaction::WindowKeyEvent::Input {
                    input: &key_event,
                    modifiers,
                    target: focused,
                },
                |owner| self.tree.has_node(owner),
            );
            cancel_interaction_requests_on_error(&mut self.scene, result)?;
        }
        // A visible-modality callback may move or disable focus. Retire unavailable focus,
        // but never deliver this starting key or its activation to the callback's new owner.
        if modality_update && self.raw_input_target(async_executor)? != focused {
            return Ok(());
        }
        if consume_active_shortcut(&mut self.active_command_shortcuts, &key_event) {
            return Ok(());
        }
        if focused.is_some_and(|id| self.scene.focused_element_captures_keys(id)) {
            self.dispatch_key_handlers(focused, &key_event, modifiers, async_executor)?;
            drain_interaction_requests(self, async_executor)?;
            return Ok(());
        }
        let escape_dismiss_event = (key_event.logical_key == Key::Named(NamedKey::Escape))
            .then(|| self.scene.escape_dismiss_event(&self.tree))
            .flatten();
        match modal_escape_action(
            &key_event,
            escape_dismiss_event,
            &mut self.escape_dismiss_key_active,
        ) {
            ModalEscapeAction::Dismiss(event) => {
                handle_event(self, &event, async_executor)?;
                return Ok(());
            }
            ModalEscapeAction::Consume => return Ok(()),
            ModalEscapeAction::Pass => {}
        }
        if is_focus_navigation_key(&key_event, modifiers) {
            if focused.is_some_and(|id| self.scene.focused_element_captures_tab(id)) {
                self.dispatch_key_handlers(focused, &key_event, modifiers, async_executor)?;
                drain_interaction_requests(self, async_executor)?;
                return Ok(());
            }
            if key_event.state == ElementState::Pressed && !key_event.repeat {
                let root = self.root_widget.as_ref().map(|root| root.id());
                if let Some(root) = root {
                    let event = self
                        .scene
                        .move_focus(&self.tree, root, modifiers.shift_key())?;
                    handle_event(self, &event, async_executor)?;
                }
            }
            return Ok(());
        }

        if let Some((command, shortcut)) = self.resolve_shortcut(&key_event, modifiers, focused)
            && self.dispatch_command(command, CommandSource::Shortcut, async_executor)?
        {
            self.active_command_shortcuts
                .push(ActiveShortcut::new(shortcut, &key_event));
            return Ok(());
        }
        // Capture the event target before raw handlers run. This prevents a callback that changes
        // focus from retargeting Enter/Space activation to an unrelated control.
        let is_space = key_event.logical_key == Key::Named(NamedKey::Space);
        let is_enter_repeat =
            key_event.repeat && key_event.logical_key == Key::Named(NamedKey::Enter);
        let policy = focused
            .filter(|_| is_space || is_enter_repeat)
            .map(|id| self.scene.keyboard_activation_policy(id))
            .unwrap_or_default();
        let action = keyboard_activation_action(&key_event, policy);
        // A button owns Space from the initial press through repeats and release, even if
        // this particular repeat does not acquire a new activation capture.
        let space_owned_by_activation = is_space
            && key_event.state == ElementState::Pressed
            && focused.is_some_and(|id| {
                self.scene
                    .keyboard_activation_for(id, &key_event.logical_key)
                    .is_some()
            });
        let mut captured_space = false;
        let activation_target = match action {
            KeyboardActivationAction::Immediate | KeyboardActivationAction::ReleaseFocusedSpace => {
                if is_space {
                    // This event owns activation and retires any earlier capture.
                    self.scene.cancel_keyboard_press();
                }
                focused
                    .and_then(|id| {
                        self.scene
                            .keyboard_activation_for(id, &key_event.logical_key)
                    })
                    .map(|event| event.id)
            }
            KeyboardActivationAction::CaptureSpace => {
                captured_space = self
                    .scene
                    .capture_space_activation_for(focused, key_event.repeat);
                None
            }
            KeyboardActivationAction::ReleaseSpace => self.scene.take_space_activation_target(),
            KeyboardActivationAction::DiscardSpace => {
                self.scene.cancel_keyboard_press();
                None
            }
            KeyboardActivationAction::None => None,
        };
        let (allows_scroll, activation_prevented) =
            self.dispatch_key_handlers(focused, &key_event, modifiers, async_executor)?;
        if captured_space && activation_prevented {
            self.scene.cancel_keyboard_press();
        }
        drain_interaction_requests(self, async_executor)?;
        if allows_scroll
            && (!is_space || (!space_owned_by_activation && !activation_prevented))
            && !self.event_hooks.on_scroll_key.is_empty()
            && let Some(direction) = scroll_navigation(&key_event, modifiers)
            && let Some(focused) = focused
            && self.raw_input_target(async_executor)? == Some(focused)
            && !self.scene.focused_element_captures_keys(focused)
            && !self.scene.focus_is_text_input(&self.tree, Some(focused))
        {
            use crate::interaction::component_event::ScrollKey;
            let result = self.handle_scroll_key(
                ScrollKey {
                    focused,
                    navigation: direction,
                    modifiers,
                },
                async_executor,
            );
            cancel_interaction_requests_on_error(&mut self.scene, result)?;
            drain_interaction_requests(self, async_executor)?;
        }
        if !activation_prevented && let Some(target) = activation_target {
            let policy = if is_space || is_enter_repeat {
                self.scene.keyboard_activation_policy(target)
            } else {
                KeyboardActivationPolicy::default()
            };
            if keyboard_activation_action(&key_event, policy) == action
                && let Some(activated) = self
                    .scene
                    .keyboard_activation_for(target, &key_event.logical_key)
            {
                handle_event(self, &SceneEvent::Activated(activated), async_executor)?;
            }
        }
        Ok(())
    }

    fn dispatch_key_handlers(
        &mut self,
        focused: Option<ElementId>,
        key_event: &KeyInput,
        modifiers: ModifiersState,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<(bool, bool)> {
        let Some(owner) = focused else {
            return Ok((true, false));
        };
        let default = self.event_hooks.keyboard_default(owner).cloned();
        let mut allows_scroll = true;
        let mut activation_prevented = false;
        if let Some(funcs) = self.event_hooks.on_keyboard_input.get(&owner).cloned() {
            let result: anyhow::Result<()> = funcs.callbacks().try_for_each(|func| {
                let mut event = self.event_context(key_event.clone(), (0.0, 0.0), async_executor);
                event.keyboard_activation_prevented = activation_prevented;
                allows_scroll &= func(&mut event, modifiers)?;
                activation_prevented |= event.keyboard_activation_prevented;
                Ok(())
            });
            cancel_interaction_requests_on_error(&mut self.scene, result)?;
        }
        // A raw handler registered after the component may cancel the keyboard default.
        // Reconcile ownership against the captured default before calling it.
        if !activation_prevented
            && let Some(default) = default
            && self.tree.has_node(owner)
            && self
                .event_hooks
                .keyboard_default(owner)
                .is_some_and(|current| Rc::ptr_eq(current, &default))
        {
            let mut event = self.event_context(key_event.clone(), (0.0, 0.0), async_executor);
            let result = default(&mut event, modifiers);
            activation_prevented = event.keyboard_activation_prevented;
            cancel_interaction_requests_on_error(&mut self.scene, result)?;
        }
        Ok((allows_scroll, activation_prevented))
    }

    pub fn handle_ime_input(
        &mut self,
        ime: Ime,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        let focused = self.raw_input_target(async_executor)?;
        if let Some(focused) = focused
            && let Some(funcs) = self.event_hooks.on_ime_input.get(&focused).cloned()
        {
            let result = funcs.callbacks().try_for_each(|func| {
                func(&mut self.event_context(ime.clone(), (0.0, 0.0), async_executor))
            });
            cancel_interaction_requests_on_error(&mut self.scene, result)?;
        }
        drain_interaction_requests(self, async_executor)?;
        Ok(())
    }

    pub fn handle_mouse_event(
        &mut self,
        event: MouseEvent,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<SceneEvent> {
        self.handle_mouse_event_from_device(
            event,
            ModifiersState::empty(),
            PointerDevice::Mouse,
            async_executor,
        )
    }

    pub(crate) fn handle_mouse_event_from_device(
        &mut self,
        event: MouseEvent,
        modifiers: ModifiersState,
        device: PointerDevice,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<SceneEvent> {
        let moved = matches!(event, MouseEvent::Move);
        let result = if let Some(root) = self.root_widget.as_ref() {
            self.scene.handle_mouse_event_with_root_and_modifiers(
                event,
                modifiers,
                device,
                &self.tree,
                &self.window,
                root.as_ref(),
            )
        } else {
            self.scene
                .observe_pointer_buttons_without_hit(&event, modifiers, device);
            Ok(SceneEvent::None)
        };
        let geometry_resolved = result.is_ok();
        let mut errors = crate::errors::TeardownErrors::default();
        let event = match result {
            Ok(event) => {
                errors.record(handle_event(self, &event, async_executor));
                event
            }
            Err(error) => {
                self.scene.discard_pending_interaction_requests();
                errors.record(Err::<(), _>(error));
                SceneEvent::None
            }
        };
        errors.record(self.scene.notify_pointer_buttons(&self.tree));
        if moved && geometry_resolved {
            errors.record(
                self.scene.pointer_observers.notify(
                    self.scene
                        .current_pointer(&self.tree)
                        .with_click_suppression(&self.scene.primary_click_suppressed)
                        .with_touch_interruption(self.scene.pointer_touch_interrupted()),
                    |owner| self.scene.command_owner_is_available(&self.tree, owner),
                ),
            );
            // Motion hover must see drag locks acquired by this same pointer move.
            self.scene.reconcile_motion_hover(&self.tree);
            errors.record(self.scene.notify_pointer_hits(&self.tree, None));
        }
        errors.finish()?;
        Ok(event)
    }
    pub(crate) fn cancel_mouse_press(
        &mut self,
        button: MouseButton,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<SceneEvent> {
        let event = self.scene.cancel_mouse_press(button);
        handle_cancellation(self, &event, async_executor)?;
        Ok(event)
    }
    pub(crate) fn cancel_pointer_transactions(
        &mut self,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<SceneEvent> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.scene.cancel_primary_touch(&self.tree));
        let event = self.scene.cancel_pointer_transactions();
        errors.record(handle_cancellation(self, &event, async_executor));
        errors.finish()?;
        Ok(event)
    }
    pub(crate) fn cancel_input_transactions(
        &mut self,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<SceneEvent> {
        commands::cancel_active_shortcuts(&mut self.active_command_shortcuts);
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.scene.cancel_primary_touch(&self.tree));
        errors.record(self.scene.cancel_touch_sequence(&self.tree, None));
        let event = self.scene.cancel_input_transactions();
        errors.record(handle_cancellation(self, &event, async_executor));
        errors.record(self.notify_keyboard_cancelled());
        errors.finish()?;
        Ok(event)
    }
    pub(crate) fn cancel_keyboard_press(&mut self) -> crate::errors::Result<()> {
        self.scene.cancel_keyboard_press();
        self.notify_keyboard_cancelled()
    }
    fn notify_keyboard_cancelled(&self) -> crate::errors::Result<()> {
        if let Some(observers) = &self.scene.keyboard_observers {
            observers.notify(crate::interaction::WindowKeyEvent::Cancelled, |owner| {
                self.tree.has_node(owner)
            })?;
        }
        Ok(())
    }
    #[inline]
    pub fn set_mouse_position(&mut self, position: (f32, f32)) {
        self.scene.set_mouse_position(position);
    }
    pub(crate) fn render_attempt(
        &mut self,
        async_executor: &AsyncExecutor,
        advance_frame_inputs: bool,
    ) -> crate::errors::Result<FrameAttempt<()>>
    where
        W: crate::build::FrameWidget,
    {
        self.render_output(async_executor, None, advance_frame_inputs)
            .map(|attempt| attempt.map(|_| ()))
    }

    pub(crate) fn screenshot(
        &mut self,
        region: ScreenshotRegion,
        async_executor: &AsyncExecutor,
        advance_frame_inputs: bool,
    ) -> crate::errors::Result<FrameAttempt<Screenshot>>
    where
        W: crate::build::FrameWidget,
    {
        match self.render_output(async_executor, Some(region), advance_frame_inputs)? {
            FrameAttempt::Complete(Some(screenshot)) => Ok(FrameAttempt::Complete(screenshot)),
            FrameAttempt::Complete(None) => Err(crate::errors::AppError::Other(anyhow::anyhow!(
                "surface did not present a screenshot frame"
            ))),
            FrameAttempt::Deferred(reason) => Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => Ok(FrameAttempt::Retry(reason)),
        }
    }

    fn render_output(
        &mut self,
        async_executor: &AsyncExecutor,
        screenshot_region: Option<ScreenshotRegion>,
        advance_frame_inputs: bool,
    ) -> crate::errors::Result<FrameAttempt<Option<Screenshot>>>
    where
        W: crate::build::FrameWidget,
    {
        let attempt = self.renderer.render(
            &mut self.root_widget,
            RendererFrame {
                tree: &mut self.tree,
                global_pos: &mut self.global_pos,
                layout_global_pos: &mut self.layout_global_pos,
                font_system: &mut self.font_system,
                event_hooks: &mut self.event_hooks,
                command_registry: &mut self.command_registry,
                motion_manager: &mut self.motion_manager,
                scene: &mut self.scene,
                window: &self.window,
                caret_blink_timer: &mut self.caret_blink_timer,
                show_caret: self.show_caret,
                async_executor,
                redraw_signal: &self.redraw_signal,
                screenshot_region,
                advance_frame_inputs,
                devtools: self.devtools.as_mut(),
            },
        )?;
        if matches!(&attempt, FrameAttempt::Complete(_))
            && let (Some(root), Some(devtools)) =
                (self.root_widget.as_deref_mut(), self.devtools.as_mut())
        {
            devtools.refresh_inspection_tree(root, &self.tree)?;
        }
        match attempt {
            FrameAttempt::Retry(crate::errors::FrameRetryReason::InteractionDispatchRequired) => {
                drain_interaction_requests(self, async_executor)?;
                // Model changes can invalidate committed focus without generating input.
                // Flush normal blur after queued requests settle and before recording.
                self.retire_unavailable_focus(async_executor)?;
                // No GPU work or screenshot readback has happened yet. Retry inside the current
                // stabilization transaction so focus callbacks are reflected by its first output.
                Ok(FrameAttempt::Retry(
                    crate::errors::FrameRetryReason::InteractionDispatchRequired,
                ))
            }
            FrameAttempt::Retry(reason) => Ok(FrameAttempt::Retry(reason)),
            FrameAttempt::Deferred(reason) => Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Complete(output) => {
                drain_interaction_requests(self, async_executor)?;
                if let Some(refresh) = self.scene.pending_pointer_hover_refresh()
                    && let Some(root) = self.root_widget.as_deref()
                    && !self.tree.is_dirty(root.id())?
                {
                    let hover = self
                        .scene
                        .refresh_pointer_hover(&self.tree, &self.window, root)?;
                    let mut errors = crate::errors::TeardownErrors::default();
                    errors.record(handle_event(self, &hover, async_executor));
                    errors.record(self.scene.notify_pointer_hits(&self.tree, Some(refresh)));
                    errors.finish()?;
                }
                Ok(FrameAttempt::Complete(output))
            }
        }
    }

    pub(crate) fn physical_size(&self) -> (u32, u32) {
        self.renderer.physical_size()
    }

    pub(crate) fn last_presented_size(&self) -> Option<(u32, u32)> {
        self.renderer.last_presented_size()
    }
    pub fn request_redraw(&mut self) {
        // Mark this as new work before invalidating the HWND. A native WM_PAINT already queued by
        // a failed frame is intentionally ignored while stalled, but an explicit API request must
        // be able to resume rendering.
        self.redraw_signal.set(true);
        self.window.request_redraw();
    }

    pub(crate) fn take_redraw_requested(&self) -> bool {
        self.redraw_signal.replace(false)
    }
}

impl<W: Widget + WidgetTraceCollect> UI<W> {
    pub(crate) fn devtools_pointer_moved(
        &mut self,
        position: (f32, f32),
    ) -> crate::errors::Result<bool> {
        let (Some(root), Some(devtools)) = (self.root_widget.as_deref(), self.devtools.as_mut())
        else {
            return Ok(false);
        };
        devtools.pointer_moved(root, &self.tree, &self.scene, position)
    }

    pub(crate) fn devtools_primary_pressed(
        &mut self,
        position: (f32, f32),
    ) -> crate::errors::Result<bool> {
        let (Some(root), Some(devtools)) = (self.root_widget.as_deref(), self.devtools.as_mut())
        else {
            return Ok(false);
        };
        devtools.primary_pressed(root, &self.tree, &self.scene, position)
    }

    pub(crate) fn devtools_primary_released(&mut self) -> bool {
        self.devtools
            .as_mut()
            .is_some_and(crate::devtools::DevtoolsTargetState::primary_released)
    }
}

impl<W: Widget> UI<W> {
    pub(crate) fn mouse_position(&self) -> (f32, f32) {
        self.scene.mouse_position()
    }
}

fn run_capture_transaction<T>(
    scene: &mut Scene,
    redraw_signal: &Cell<bool>,
    mut attempt: impl FnMut(&mut Scene) -> crate::errors::Result<FrameAttempt<T>>,
) -> crate::errors::Result<T> {
    let mut coordinator = crate::window::frame_coordinator::FrameCoordinator::default();
    match coordinator.run(
        scene,
        redraw_signal,
        |scene, _| attempt(scene),
        |_| {},
        Scene::dynamic_mutation_pending_stamp,
    )? {
        crate::frame::FrameTransaction::Presented(output) => Ok(output),
        crate::frame::FrameTransaction::Deferred(reason) => {
            Err(crate::errors::AppError::SurfaceTextureAcquire(format!(
                "offscreen capture unexpectedly deferred: {reason:?}"
            )))
        }
    }
}

#[cfg(test)]
mod capture_tests {
    use std::cell::Cell;

    use super::run_capture_transaction;
    use crate::{
        errors::{AppError, FrameRetryReason},
        frame::FrameAttempt,
        ids::ElementId,
    };

    #[test]
    fn offscreen_capture_uses_the_shared_bounded_frame_transaction() {
        let signal = Cell::new(true);
        let mut scene = crate::scene::scene::Scene::default();
        let reason = FrameRetryReason::WidgetSceneNotUpdated {
            widget: "capture",
            id: ElementId::new(7),
        };
        let mut attempts = 0;

        let error = run_capture_transaction(&mut scene, &signal, |_| {
            attempts += 1;
            Ok(FrameAttempt::<()>::Retry(reason.clone()))
        })
        .unwrap_err();

        // Regression: the capture path duplicated the retry loop and discarded the final reason,
        // making a valid widget retry indistinguishable from a generic screenshot failure.
        assert!(matches!(
            error,
            AppError::FrameDidNotStabilize {
                attempts: 64,
                last_retry,
            } if last_retry == reason
        ));
        assert_eq!(attempts, 64);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModalEscapeAction<T> {
    Pass,
    Consume,
    Dismiss(T),
}

fn modal_escape_action<T>(
    event: &KeyInput,
    dismiss_event: Option<T>,
    transaction_active: &mut bool,
) -> ModalEscapeAction<T> {
    if event.logical_key != Key::Named(NamedKey::Escape) {
        return ModalEscapeAction::Pass;
    }
    if *transaction_active {
        if event.state == ElementState::Released {
            *transaction_active = false;
            return ModalEscapeAction::Consume;
        }
        if event.repeat {
            return ModalEscapeAction::Consume;
        }
        // A fresh non-repeat press means the previous release was lost while the window did not
        // own keyboard focus. End the stale transaction and evaluate the new press normally.
        *transaction_active = false;
    }
    let Some(dismiss_event) = dismiss_event else {
        return ModalEscapeAction::Pass;
    };
    if event.state == ElementState::Pressed {
        *transaction_active = true;
        if !event.repeat {
            return ModalEscapeAction::Dismiss(dismiss_event);
        }
    }
    ModalEscapeAction::Consume
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyboardActivationAction {
    None,
    Immediate,
    CaptureSpace,
    ReleaseSpace,
    ReleaseFocusedSpace,
    DiscardSpace,
}

fn keyboard_activation_action(
    input: &KeyInput,
    policy: KeyboardActivationPolicy,
) -> KeyboardActivationAction {
    match (&input.logical_key, input.state) {
        (Key::Named(NamedKey::Enter), ElementState::Pressed)
            if !input.repeat || policy.enter_repeats =>
        {
            KeyboardActivationAction::Immediate
        }
        (Key::Named(NamedKey::Space), ElementState::Pressed) if policy.space_on_press => {
            KeyboardActivationAction::Immediate
        }
        (Key::Named(NamedKey::Space), ElementState::Pressed)
            if !policy.space_on_focused_release
                && (!input.repeat || policy.space_capture_repeats) =>
        {
            KeyboardActivationAction::CaptureSpace
        }
        (Key::Named(NamedKey::Space), ElementState::Released) if !input.repeat => {
            if policy.space_on_press {
                KeyboardActivationAction::DiscardSpace
            } else if policy.space_on_focused_release {
                KeyboardActivationAction::ReleaseFocusedSpace
            } else {
                KeyboardActivationAction::ReleaseSpace
            }
        }
        _ => KeyboardActivationAction::None,
    }
}

fn is_focus_navigation_key(input: &KeyInput, modifiers: ModifiersState) -> bool {
    // Only Tab and Shift+Tab own focus traversal. Modified Tab chords remain available to the
    // focused control and, on supported platforms, native window-management shortcuts.
    input.logical_key == Key::Named(NamedKey::Tab)
        && (modifiers.is_empty() || modifiers == ModifiersState::SHIFT)
}

impl<W: Widget + crate::build::WidgetTraceCollect> UI<W> {
    pub(crate) fn trace_string_for(&self, id: ElementId) -> Option<String> {
        self.root_widget.as_ref().and_then(|root| {
            root.collect_widget_trace()
                .into_iter()
                .find(|trace| trace.id == id)
                .map(|trace| trace.trace)
        })
    }
}

impl<W: Widget + WidgetInit> UI<W> {
    pub(crate) fn init_widget(&mut self, args: W::Args<'_>) -> crate::errors::Result<()> {
        if let Some(root) = self.root_widget.as_mut() {
            root.init(
                &mut BuildContext {
                    tree: &mut self.tree,
                    font_system: &mut self.font_system,
                    default_font: self.default_font,
                    redraw_signal: &self.redraw_signal,
                    event_hooks: &mut self.event_hooks,
                    command_registry: &mut self.command_registry,
                    motion_manager: &mut self.motion_manager,
                    scene: &mut self.scene,
                    caret_blink_timer: &mut self.caret_blink_timer,
                    scale_factor: self.renderer.scale_factor(),
                },
                args,
            )?;
        }
        Ok(())
    }
}

impl<W: Widget> UI<W> {
    pub(crate) fn discard_pending_interaction_requests(&mut self) {
        self.scene.discard_pending_interaction_requests();
    }

    pub(crate) fn focused(&self) -> bool {
        self.scene.focused_component.is_some()
    }
    pub(crate) fn scene(&self) -> &Scene {
        &self.scene
    }
    pub(crate) fn tree(&self) -> &LayoutTree {
        &self.tree
    }
}

#[cfg(test)]
mod input_semantics_tests {
    use super::{
        KeyboardActivationAction, KeyboardActivationPolicy, ModalEscapeAction,
        is_focus_navigation_key, keyboard_activation_action, modal_escape_action,
        scroll_navigation,
    };
    use crate::input::{Key, KeyInput, ModifiersState, NamedKey};

    #[test]
    fn enter_activates_on_press_and_space_activates_on_release() {
        let policy = KeyboardActivationPolicy::default();
        assert_eq!(
            keyboard_activation_action(&KeyInput::pressed(Key::Named(NamedKey::Enter)), policy),
            KeyboardActivationAction::Immediate
        );
        assert_eq!(
            keyboard_activation_action(&KeyInput::released(Key::Named(NamedKey::Enter)), policy),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&KeyInput::pressed(Key::Named(NamedKey::Space)), policy),
            KeyboardActivationAction::CaptureSpace
        );
        assert_eq!(
            keyboard_activation_action(&KeyInput::released(Key::Named(NamedKey::Space)), policy),
            KeyboardActivationAction::ReleaseSpace
        );
    }

    #[test]
    fn enter_repeats_only_for_opted_in_controls() {
        let policy = KeyboardActivationPolicy {
            enter_repeats: true,
            ..Default::default()
        };
        let enter = KeyInput::pressed(Key::Named(NamedKey::Enter));
        let repeat = enter.clone().repeat(true);
        assert_eq!(
            keyboard_activation_action(&repeat, KeyboardActivationPolicy::default()),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&repeat, policy),
            KeyboardActivationAction::Immediate
        );
        assert_eq!(
            keyboard_activation_action(&enter.released_version(), policy),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(
                &KeyInput::pressed(Key::Named(NamedKey::Space)).repeat(true),
                policy
            ),
            KeyboardActivationAction::None
        );
    }

    #[test]
    fn opted_in_space_activates_on_press_and_repeat() {
        let policy = KeyboardActivationPolicy {
            space_on_press: true,
            ..Default::default()
        };
        let space = KeyInput::pressed(Key::Named(NamedKey::Space));
        assert_eq!(
            keyboard_activation_action(&space, policy),
            KeyboardActivationAction::Immediate
        );
        assert_eq!(
            keyboard_activation_action(&space.clone().repeat(true), policy),
            KeyboardActivationAction::Immediate
        );
        assert_eq!(
            keyboard_activation_action(
                &space.clone().repeat(true),
                KeyboardActivationPolicy::default()
            ),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&space.released_version(), policy),
            KeyboardActivationAction::DiscardSpace
        );
        assert_eq!(
            keyboard_activation_action(
                &KeyInput::pressed(Key::Named(NamedKey::Enter)).repeat(true),
                policy
            ),
            KeyboardActivationAction::None
        );
    }

    #[test]
    fn custom_release_has_no_press_capture_and_composite_press_takes_precedence() {
        let focused_release = KeyboardActivationPolicy {
            space_on_focused_release: true,
            space_capture_repeats: true,
            ..Default::default()
        };
        let space = KeyInput::pressed(Key::Named(NamedKey::Space));
        assert_eq!(
            keyboard_activation_action(&space, focused_release),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&space.clone().repeat(true), focused_release),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&space.released_version(), focused_release),
            KeyboardActivationAction::ReleaseFocusedSpace
        );

        let composite = KeyboardActivationPolicy {
            space_on_press: true,
            ..focused_release
        };
        assert_eq!(
            keyboard_activation_action(&space, composite),
            KeyboardActivationAction::Immediate
        );
        assert_eq!(
            keyboard_activation_action(&space.released_version(), composite),
            KeyboardActivationAction::DiscardSpace
        );
    }

    #[test]
    fn release_activated_controls_can_opt_in_to_repeated_space_capture() {
        let policy = KeyboardActivationPolicy {
            space_capture_repeats: true,
            ..Default::default()
        };
        let repeated = KeyInput::pressed(Key::Named(NamedKey::Space)).repeat(true);
        assert_eq!(
            keyboard_activation_action(&repeated, policy),
            KeyboardActivationAction::CaptureSpace
        );
        assert_eq!(
            keyboard_activation_action(&repeated, KeyboardActivationPolicy::default()),
            KeyboardActivationAction::None
        );
        assert_eq!(
            keyboard_activation_action(&repeated.released_version(), policy),
            KeyboardActivationAction::ReleaseSpace
        );
    }

    #[test]
    fn modal_escape_consumes_release_after_dismissal_restores_background_focus() {
        let mut transaction_active = false;
        assert_eq!(
            modal_escape_action(
                &KeyInput::pressed(Key::Named(NamedKey::Escape)),
                Some(()),
                &mut transaction_active,
            ),
            ModalEscapeAction::Dismiss(())
        );
        assert!(transaction_active);

        // The modal is already closed when the platform delivers key-up. It still belongs to the
        // dismissal transaction and must not reach the restored background focus owner.
        assert_eq!(
            modal_escape_action(
                &KeyInput::released(Key::Named(NamedKey::Escape)),
                None::<()>,
                &mut transaction_active,
            ),
            ModalEscapeAction::Consume
        );
        assert!(!transaction_active);
        assert_eq!(
            modal_escape_action(
                &KeyInput::released(Key::Named(NamedKey::Escape)),
                None::<()>,
                &mut transaction_active,
            ),
            ModalEscapeAction::Pass
        );
    }

    #[test]
    fn scroll_navigation_matches_physical_keys_and_keeps_shortcuts() {
        use crate::interaction::component_event::ScrollNavigation::*;
        let left = KeyInput::pressed(Key::Named(NamedKey::ArrowLeft));
        let right = KeyInput::pressed(Key::Named(NamedKey::ArrowRight)).repeat(true);
        assert_eq!(
            scroll_navigation(&left, ModifiersState::empty()),
            Some(Left)
        );
        assert_eq!(
            scroll_navigation(&right, ModifiersState::SHIFT),
            Some(Right)
        );
        for modifier in [
            ModifiersState::CONTROL,
            ModifiersState::ALT,
            ModifiersState::SUPER,
            ModifiersState::ALT_GRAPH,
        ] {
            assert_eq!(scroll_navigation(&right, modifier), None);
        }
        for (key, navigation) in [
            (NamedKey::ArrowUp, Up),
            (NamedKey::ArrowDown, Down),
            (NamedKey::PageUp, PageUp),
            (NamedKey::PageDown, PageDown),
            (NamedKey::Home, Home),
            (NamedKey::End, End),
        ] {
            assert_eq!(
                scroll_navigation(&KeyInput::pressed(Key::Named(key)), ModifiersState::empty()),
                Some(navigation)
            );
        }
        for key in [
            KeyInput::released(Key::Named(NamedKey::ArrowRight)),
            KeyInput::pressed(Key::Named(NamedKey::Enter)),
            KeyInput::pressed(Key::Named(NamedKey::Tab)),
        ] {
            assert_eq!(scroll_navigation(&key, ModifiersState::empty()), None);
        }
    }

    #[test]
    fn scroll_navigation_routes_space_as_a_page_and_keeps_modified_shortcuts() {
        use crate::interaction::component_event::ScrollNavigation::{SpacePageDown, SpacePageUp};

        let key = Key::Named(NamedKey::Space);
        for repeat in [false, true] {
            let press = KeyInput::pressed(key.clone()).repeat(repeat);
            assert_eq!(
                scroll_navigation(&press, ModifiersState::empty()),
                Some(SpacePageDown)
            );
            assert_eq!(
                scroll_navigation(&press, ModifiersState::SHIFT),
                Some(SpacePageUp)
            );
            for modifier in [
                ModifiersState::CONTROL,
                ModifiersState::ALT,
                ModifiersState::SUPER,
                ModifiersState::ALT_GRAPH,
            ] {
                assert_eq!(scroll_navigation(&press, modifier), None);
                assert_eq!(
                    scroll_navigation(&press, modifier | ModifiersState::SHIFT),
                    None
                );
            }
        }
        assert_eq!(
            scroll_navigation(&KeyInput::released(key), ModifiersState::SHIFT),
            None
        );
    }

    #[test]
    fn scroll_navigation_routes_control_home_and_end_without_other_shortcuts() {
        use crate::interaction::component_event::ScrollNavigation::{End, Home};

        for (key, navigation) in [(NamedKey::Home, Home), (NamedKey::End, End)] {
            let input = KeyInput::pressed(Key::Named(key));
            assert_eq!(
                scroll_navigation(&input, ModifiersState::CONTROL),
                Some(navigation)
            );
            for modifier in [
                ModifiersState::SHIFT,
                ModifiersState::ALT,
                ModifiersState::SUPER,
                ModifiersState::ALT_GRAPH,
            ] {
                assert_eq!(
                    scroll_navigation(&input, ModifiersState::CONTROL | modifier),
                    None
                );
            }
            let released = KeyInput::released(Key::Named(key));
            assert_eq!(scroll_navigation(&released, ModifiersState::CONTROL), None);
        }
    }

    #[test]
    fn only_plain_or_shift_tab_is_focus_navigation() {
        let tab = KeyInput::pressed(Key::Named(NamedKey::Tab));
        assert!(is_focus_navigation_key(&tab, ModifiersState::empty()));
        assert!(is_focus_navigation_key(&tab, ModifiersState::SHIFT));
        assert!(!is_focus_navigation_key(&tab, ModifiersState::CONTROL));
        assert!(!is_focus_navigation_key(&tab, ModifiersState::ALT));
        assert!(!is_focus_navigation_key(&tab, ModifiersState::SUPER));
        assert!(!is_focus_navigation_key(&tab, ModifiersState::ALT_GRAPH));
        assert!(!is_focus_navigation_key(
            &KeyInput::pressed(Key::Named(NamedKey::Enter)),
            ModifiersState::empty()
        ));
    }
}
