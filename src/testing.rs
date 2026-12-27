//! Deterministic construction helpers for external component tests.

use std::{cell::Cell, rc::Rc};

use crate::{
    command::CommandRegistry,
    elements::build::BuildContext,
    ids::ElementId,
    layout::LayoutTree,
    motion::binding::manager::MotionManager,
    scene::{event_hooks::EventHooks, scene::Scene},
    text_sys::family::Family,
    window::{
        app_event::AppEvent, automation::AutomationChangeHub, message::MessageBusBuilder,
        platform_event_loop::NativeEventLoop,
    },
};

mod semantics;
#[cfg(feature = "native-window-tests")]
pub use crate::clipboard::isolated::TextClipboardIsolation;
pub use semantics::{semantic_snapshot, settled_semantic_snapshot};

/// Count live framework layout allocations when checking construction/retirement ownership.
pub fn layout_node_count(context: &BuildContext<'_>) -> usize {
    context.tree.node_count()
}

/// Run a component test with a complete in-memory build context.
///
/// This keeps framework-private registries private while allowing external component crates to
/// exercise their generated widget hierarchy, interaction, and layout contracts directly.
pub fn with_build_context<R>(test: impl FnOnce(&mut BuildContext<'_>) -> R) -> R {
    let mut tree = LayoutTree::new();
    // Match native windows: layout stays fractional and scene/renderer pixel alignment owns
    // snapping. Taffy's extra rounding changed in 0.15 and produced false geometry failures.
    tree.disable_rounding();
    let mut font_system = cosmic_text::FontSystem::new();
    // Match actual windows: unavailable generic defaults must be repaired before Text
    // construction, or headless layout tests exercise a different fallback path.
    crate::text_sys::font_defaults::configure_default_families(&mut font_system, &[]);
    let redraw_signal = Rc::new(Cell::new(false));
    let mut event_hooks = EventHooks::default();
    let mut command_registry = CommandRegistry::default();
    let mut motion_manager = MotionManager::default();
    let mut scene = Scene::default();
    let mut caret_blink_timer = None;
    let mut context = BuildContext {
        tree: &mut tree,
        font_system: &mut font_system,
        default_font: Family::SansSerif,
        redraw_signal: &redraw_signal,
        event_hooks: &mut event_hooks,
        command_registry: &mut command_registry,
        motion_manager: &mut motion_manager,
        scene: &mut scene,
        caret_blink_timer: &mut caret_blink_timer,
        scale_factor: 1.0,
    };
    test(&mut context)
}

/// Build a synthetic selected trace for external Devtools component tests.
pub fn devtools_selection(
    element_id: ElementId,
    widget: &str,
    values: &[(crate::devtools::DevtoolsStyleProperty, f32)],
) -> crate::devtools::DevtoolsSelection {
    let mut style = crate::devtools::DevtoolsStyleSnapshot::default();
    for &(property, value) in values {
        style.set(property, value);
    }
    #[cfg(target_os = "windows")]
    let window_id = crate::window::platform_window::PlatformWindowId::next().unwrap();
    #[cfg(not(target_os = "windows"))]
    let window_id = crate::window::platform_window::PlatformWindowId::INVALID;
    crate::devtools::DevtoolsSelection {
        window_id,
        element_id,
        trace_ordinal: 0,
        widget: widget.to_owned(),
        component_path: widget.to_owned(),
        source: crate::devtools::DevtoolsSource {
            file: "test".to_owned(),
            line: 1,
            column: 1,
        },
        bounds: [0.0; 4],
        computed: crate::devtools::DevtoolsComputedStyle::default(),
        style,
    }
}

/// Counts selected pointer handlers registered for one element.
///
/// Component crates use this to verify interaction wiring without constructing a native window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerHandlerCounts {
    pub wheel: usize,
    pub hovered: usize,
    pub hovered_out: usize,
    pub drag_started: usize,
    pub drag_ended: usize,
}

/// Counts selected lifecycle handlers registered for one element.
///
/// External component tests use this to lock down initial-mount and effective-visibility wiring
/// without exposing the framework's event-hook registry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifecycleHandlerCounts {
    pub mounted: usize,
    pub visible: usize,
    pub layout: usize,
}

/// Inspect the mount, effective-visibility, and post-layout handlers registered for `id`.
pub fn lifecycle_handler_counts(
    context: &BuildContext<'_>,
    id: ElementId,
) -> LifecycleHandlerCounts {
    LifecycleHandlerCounts {
        mounted: context.event_hooks.on_mount.callback_count(&id),
        visible: context.event_hooks.on_visible.callback_count(&id),
        layout: context.event_hooks.on_layout_update.callback_count(&id),
    }
}

/// Inspect the pointer handlers registered for `id` in an in-memory build context.
pub fn pointer_handler_counts(context: &BuildContext<'_>, id: ElementId) -> PointerHandlerCounts {
    PointerHandlerCounts {
        wheel: context.event_hooks.on_wheel.callback_count(&id),
        hovered: context.event_hooks.on_hovered.callback_count(&id),
        hovered_out: context.event_hooks.on_hovered_out.callback_count(&id),
        drag_started: context.event_hooks.on_drag_started.callback_count(&id),
        drag_ended: context.event_hooks.on_drag_ended.callback_count(&id),
    }
}

/// Run a component test with a live typed application-message boundary.
///
/// The sender uses the same event-loop wake path as a real window, so component callbacks can
/// prove that they receive a usable [`crate::message::MessageSender`] instead of merely retaining
/// a handler closure.
pub fn with_message_bus<Message, R>(
    test: impl FnOnce(&crate::message::MessageSender, &crate::message::MessageReceiver) -> R,
) -> R
where
    Message: Send + Sync + 'static,
{
    let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
    let mut builder = MessageBusBuilder::new();
    builder.register::<Message>();
    let (sender, receiver) =
        builder.build(event_loop.create_proxy(), AutomationChangeHub::default());
    test(&sender, &receiver)
}

/// Exclude RTSS and GamePP overlays for the lifetime of this Windows Vulkan test process.
/// Standalone window tests must call this before creating their first window.
#[cfg(all(
    windows,
    feature = "vulkan",
    any(test, feature = "native-window-tests")
))]
pub fn prepare_vulkan_test_process() {
    static PREPARE: std::sync::Once = std::sync::Once::new();
    PREPARE.call_once(|| {
        // RTSS can invert the loader lock order between swapchain creation and device
        // teardown. Exclude the two observed overlays for the entire test process so
        // concurrent instances share the same policy and still use Khronos validation.
        // SAFETY: std::env::set_var supports concurrent callers on Windows.
        unsafe {
            std::env::set_var("DISABLE_RTSS_LAYER", "1");
            std::env::set_var("DISABLE_GAMEPP_LAYER", "1");
        }
    });
}

/// Exercise real AppKit/Metal window, resize, accessibility, capture and teardown contracts.
///
/// Requires the process main thread. This opt-in acceptance hook keeps GPU inspection private
/// while letting the harness-free test link the library normally, without stripping unit tests.
#[cfg(all(target_os = "macos", feature = "native-window-tests"))]
pub fn run_native_window_acceptance() {
    objc2::MainThreadMarker::new()
        .expect("native window acceptance requires the process main thread");
    crate::rendering::gpu::native_acceptance::run();
}

#[cfg(test)]
mod tests;
