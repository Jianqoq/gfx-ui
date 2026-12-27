use crate::{
    build::Widget,
    command::{CommandId, CommandSource},
    input::{Ime, ModifiersState},
    interaction::{
        PointerDevice,
        keyboard::input::KeyInput,
        mouse_handler::{MouseButton, MouseEvent},
        touch::TouchInput,
    },
    scene::scene::SceneEvent,
    ui::UI,
    utils::async_executor::AsyncExecutor,
    window::{
        automation::ResizeEdge, native_window::NativeResize, platform_window::PlatformWindow,
        resize_tracker::ResizeWait, surface_sizes::SurfaceSizes, window::WindowState,
    },
};

use crate::build::WidgetTraceCollect;

pub(crate) trait PointerWidget: Widget + WidgetTraceCollect {}

impl<T: Widget + WidgetTraceCollect> PointerWidget for T {}

pub(crate) enum ResizeRequest {
    Applied((u32, u32)),
    Pending(ResizeWait),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResizeRedraw {
    /// The native message stream already places a redraw immediately after this resize.
    Paired,
    /// A standalone API resize must invalidate the presentation HWND itself.
    Request,
}

impl ResizeRedraw {
    fn needs_request(self) -> bool {
        self == Self::Request
    }
}

fn redraw_after_native_resize(previous: (u32, u32), applied: (u32, u32)) -> ResizeRedraw {
    if previous == applied {
        ResizeRedraw::Request
    } else {
        ResizeRedraw::Paired
    }
}

pub(crate) fn mouse<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    event: MouseEvent,
    modifiers: ModifiersState,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    mouse_from_device(
        ui,
        window,
        event,
        modifiers,
        PointerDevice::Mouse,
        async_executor,
    )
}

fn mouse_from_device<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    event: MouseEvent,
    modifiers: ModifiersState,
    device: PointerDevice,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    let event = ui.handle_mouse_event_from_device(event, modifiers, device, async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(event)
}

pub(crate) fn cancel_mouse_press<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    button: MouseButton,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    cancel_devtools_primary_press(ui.devtools.as_mut());
    let event = ui.cancel_mouse_press(button, async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(event)
}

pub(crate) fn cancel_pointer_transactions<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    cancel_devtools_primary_press(ui.devtools.as_mut());
    let event = ui.cancel_pointer_transactions(async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(event)
}

pub(crate) fn cancel_input_transactions<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    cancel_devtools_primary_press(ui.devtools.as_mut());
    let event = ui.cancel_input_transactions(async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(event)
}

fn cancel_devtools_primary_press(devtools: Option<&mut crate::devtools::DevtoolsTargetState>) {
    if let Some(devtools) = devtools {
        devtools.cancel_primary_press();
    }
}

pub(crate) fn cancel_keyboard_press<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
) -> crate::errors::Result<()> {
    let result = ui.cancel_keyboard_press();
    request_redraw_if_needed(ui, window);
    result
}

pub(crate) fn move_mouse<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    position: (f32, f32),
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<SceneEvent> {
    ui.set_mouse_position(position);
    mouse(
        ui,
        window,
        MouseEvent::Move,
        ModifiersState::empty(),
        async_executor,
    )
}

pub(crate) fn primary_touch<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    input: TouchInput,
) -> crate::errors::Result<()> {
    let cancelled = (input.phase == crate::interaction::TouchPhase::Cancelled).then_some(input.id);
    let mut errors = crate::errors::TeardownErrors::default();
    errors.record(
        ui.scene
            .primary_touch_at(&ui.tree, ui.root_widget.as_deref(), input),
    );
    if let Some(id) = cancelled {
        errors.record(ui.scene.cancel_touch_sequence(&ui.tree, Some(id)));
    }
    request_redraw_if_needed(ui, window);
    errors.finish()
}

pub(crate) fn touch_frame<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    frame: crate::interaction::touch::TouchFrame,
    modifiers: ModifiersState,
) -> crate::errors::Result<()> {
    let result = ui
        .scene
        .touch_frame_at(&ui.tree, ui.root_widget.as_deref(), frame, modifiers);
    request_redraw_if_needed(ui, window);
    result
}

pub(crate) fn pointer_move<W: PointerWidget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    position: (f32, f32),
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<bool> {
    pointer_move_from_device(ui, window, position, PointerDevice::Mouse, async_executor)
}

pub(crate) fn pointer_move_from_device<W: PointerWidget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    position: (f32, f32),
    device: PointerDevice,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<bool> {
    ui.set_mouse_position(position);
    if ui.devtools_pointer_moved(position)? {
        return Ok(true);
    }
    mouse_from_device(
        ui,
        window,
        MouseEvent::Move,
        ModifiersState::empty(),
        device,
        async_executor,
    )?;
    Ok(false)
}

pub(crate) fn pointer_down<W: PointerWidget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    position: (f32, f32),
    button: MouseButton,
    modifiers: ModifiersState,
    device: PointerDevice,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<bool> {
    ui.set_mouse_position(position);
    if button == MouseButton::Left && ui.devtools_primary_pressed(position)? {
        return Ok(true);
    }
    mouse_from_device(
        ui,
        window,
        MouseEvent::Down { button },
        modifiers,
        device,
        async_executor,
    )?;
    Ok(false)
}

pub(crate) fn pointer_up<W: PointerWidget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    position: (f32, f32),
    button: MouseButton,
    modifiers: ModifiersState,
    device: PointerDevice,
    async_executor: &AsyncExecutor,
) -> crate::errors::Result<bool> {
    ui.set_mouse_position(position);
    if button == MouseButton::Left && ui.devtools_primary_released() {
        return Ok(true);
    }
    ui.scene.cancel_native_window_drag_request();
    mouse_from_device(
        ui,
        window,
        MouseEvent::Up { button },
        modifiers,
        device,
        async_executor,
    )?;
    Ok(false)
}

pub(crate) fn keyboard<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    input: KeyInput,
    modifiers: ModifiersState,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    ui.handle_keyboard_input(input, modifiers, async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(())
}

pub(crate) fn command<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    id: &CommandId,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<bool> {
    let invoked = ui.invoke_command(id, CommandSource::Automation, async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(invoked)
}

pub(crate) fn ime<W: Widget>(
    ui: &mut UI<W>,
    window: &PlatformWindow,
    input: Ime,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    ui.handle_ime_input(input, async_executor)?;
    request_redraw_if_needed(ui, window);
    Ok(())
}

pub(crate) fn queue_viewport_resize<W: Widget>(
    state: &mut WindowState<W>,
    sizes: SurfaceSizes,
    redraw: ResizeRedraw,
) {
    replace_pending_viewport_resize(&mut state.pending_viewport_resize, sizes);
    state.frame_coordinator.invalidate();
    if redraw.needs_request() {
        state.window.request_redraw();
    }
}

pub(crate) fn request_resize<W: Widget>(
    state: &mut WindowState<W>,
    requested: (u32, u32),
) -> crate::errors::Result<ResizeRequest> {
    request_resize_with(state, requested, |window| {
        window.request_inner_size(requested)
    })
}

pub(crate) fn request_resize_from_edge<W: Widget>(
    state: &mut WindowState<W>,
    edge: ResizeEdge,
    extent: u32,
) -> crate::errors::Result<ResizeRequest> {
    let requested = edge.requested_size(state.window.raw_physical_size()?, extent);
    request_resize_with(state, requested, |window| {
        window.request_inner_size_from_edge(requested, edge)
    })
}

fn request_resize_with<W: Widget>(
    state: &mut WindowState<W>,
    requested: (u32, u32),
    apply: impl FnOnce(&PlatformWindow) -> anyhow::Result<NativeResize>,
) -> crate::errors::Result<ResizeRequest> {
    // Fast paths may not call the native setter; reject an authored empty request here too.
    super::native_window::validate_requested_size(requested)?;
    let current = state.window.raw_physical_size()?;
    if current == requested
        && state.pending_viewport_resize.is_none()
        && state.ui.physical_size() == requested
        && state.ui.last_presented_size() == Some(requested)
    {
        return Ok(ResizeRequest::Applied(current));
    }
    if current == requested {
        queue_viewport_resize(state, state.window.surface_sizes()?, ResizeRedraw::Request);
        return Ok(ResizeRequest::Pending(ResizeWait::Presentation(current)));
    }
    match apply(&state.window)? {
        NativeResize::Applied(applied) => {
            let sizes = SurfaceSizes::from_physical(applied, state.window.scale_factor()?)?;
            // SetWindowPos synchronously emits WM_SIZE when the native extent changes, and the
            // window procedure already pairs that notification with a redraw event. Invalidate
            // the frame state here, but do not also enqueue WM_PAINT or the same extent presents
            // twice after the native batch drains. A constrained no-op has no WM_SIZE partner and
            // therefore still needs an explicit redraw.
            queue_viewport_resize(state, sizes, redraw_after_native_resize(current, applied));
            Ok(ResizeRequest::Pending(ResizeWait::Presentation(applied)))
        }
        #[cfg(target_os = "windows")]
        NativeResize::Pending(request) => Ok(ResizeRequest::Pending(ResizeWait::Native {
            request,
            presented: state.ui.last_presented_size(),
        })),
    }
}

fn replace_pending_viewport_resize(pending: &mut Option<SurfaceSizes>, sizes: SurfaceSizes) {
    *pending = Some(sizes);
}

fn request_redraw_if_needed<W: Widget>(ui: &UI<W>, window: &PlatformWindow) {
    if ui.redraw_signal.get() {
        window.request_redraw();
    }
}

/// Semantic-only callbacks still need one presented frame so native accessibility receives state
/// and geometry from the same coherent snapshot as rendering.
pub(crate) fn request_accessibility_sync<W: Widget>(ui: &UI<W>, window: &PlatformWindow) {
    if window.accessibility_is_active() {
        ui.redraw_signal.set(true);
        window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::{ResizeRedraw, redraw_after_native_resize, replace_pending_viewport_resize};
    use crate::window::surface_sizes::SurfaceSizes;

    #[test]
    fn native_resize_burst_keeps_only_latest_surface_size() {
        let mut pending = None;
        let first = SurfaceSizes::from_physical((1600, 1000), 1.0).unwrap();
        let latest = SurfaceSizes::from_physical((860, 600), 1.0).unwrap();

        replace_pending_viewport_resize(&mut pending, first);
        replace_pending_viewport_resize(&mut pending, latest);

        assert_eq!(pending, Some(latest));
    }

    #[test]
    fn native_and_programmatic_resizes_reuse_the_wm_size_paired_redraw() {
        assert!(!ResizeRedraw::Paired.needs_request());
        assert!(ResizeRedraw::Request.needs_request());
        assert_eq!(
            redraw_after_native_resize((1600, 1000), (1000, 680)),
            ResizeRedraw::Paired
        );
        assert_eq!(
            redraw_after_native_resize((1000, 680), (1000, 680)),
            ResizeRedraw::Request
        );
    }

    #[test]
    fn shared_input_cancellation_clears_devtools_press_ownership() {
        use super::cancel_devtools_primary_press;
        use crate::{
            devtools::{DevtoolsSession, DevtoolsTargetState},
            window::platform_window::PlatformWindowId,
        };

        let session = DevtoolsSession::new();
        let mut target = DevtoolsTargetState::for_pointer_routing_test(
            session.clone(),
            PlatformWindowId::next().unwrap(),
            true,
        );

        cancel_devtools_primary_press(Some(&mut target));
        session.set_inspecting(false);

        assert!(!target.begin_primary_press());
        assert!(!target.primary_released());
    }
}
