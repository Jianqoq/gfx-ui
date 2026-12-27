use std::{sync::Arc, time::Instant};

use crate::build::WidgetTraceCollect;
use crate::{
    app::Window,
    build::Widget,
    elements::build::WidgetInit,
    errors::{AppError, log_app_error},
    frame::FrameTransaction,
    input::ElementState,
    interaction::{
        PointerDevice,
        mouse_handler::{MouseButton, MouseEvent},
    },
    window::{
        frame_transaction, input_dispatch,
        multi_window::AppVisitor,
        platform_event::{PlatformEvent, RedrawSource},
        platform_window::{PlatformWindow, PlatformWindowId},
        surface_sizes::physical_to_logical_coord,
        window::WindowState,
    },
};

trait WindowEventWidget: Widget + WidgetTraceCollect + input_dispatch::PointerWidget {}

impl<T: Widget + WidgetTraceCollect> WindowEventWidget for T {}

fn log_render_error<W: Widget + WidgetTraceCollect>(ui: &crate::window::ui::UI<W>, err: &AppError) {
    let trace = err.element_id().and_then(|id| ui.trace_string_for(id));
    log_app_error(err, trace.as_deref());
}

pub(crate) struct NativeWindowDragRequest {
    window: Arc<PlatformWindow>,
    #[cfg(target_os = "windows")]
    double_click: bool,
}

impl NativeWindowDragRequest {
    pub(crate) fn start(&self) -> anyhow::Result<()> {
        #[cfg(target_os = "windows")]
        {
            self.window.drag_window(self.double_click)
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.window.drag_window()
        }
    }
}

pub(crate) struct WindowEventVisitor {
    pub target_id: PlatformWindowId,
    pub event: Option<PlatformEvent>,
    pub presented_size: Option<(u32, u32)>,
    pub native_drag_request: Option<NativeWindowDragRequest>,
}

impl AppVisitor for WindowEventVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        window: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(window, &|ui, err| log_render_error(ui, err))
    }
}

impl WindowEventVisitor {
    fn visit_window<W: Widget + WidgetInit + WindowEventWidget + 'static>(
        &mut self,
        window: &mut Window<W>,
        log_render_error: &impl Fn(&crate::window::ui::UI<W>, &AppError),
    ) -> crate::errors::Result<()> {
        let Some(state) = &mut window.state else {
            return Ok(());
        };
        if state.window.id() != self.target_id {
            return Ok(());
        };
        let Some(event) = self.event.take() else {
            return Ok(());
        };
        let may_change_semantics = event.may_change_semantics();
        let Some(event) = prepare_render_state_event(state, event)? else {
            return Ok(());
        };

        let ui = &mut state.ui;
        let async_executor = &state.async_executor;

        // Preserve dispatch errors until after native transaction and accessibility bookkeeping.
        // The runner owns reporting; logging here or dropping Result would fabricate success.
        let dispatch_result: crate::errors::Result<()> = match event {
            PlatformEvent::NativeFailure(error) => Err(anyhow::Error::new(error).into()),
            PlatformEvent::AccessibilityRefreshRequested => {
                render_accessibility_refresh(state, log_render_error, &mut self.presented_size);
                Ok(())
            }
            PlatformEvent::AccessibilityAction(action) => {
                ui.handle_accessibility_action(action, async_executor)
            }
            PlatformEvent::ModifiersChanged(modifiers) => {
                state.modifiers_state = modifiers;
                Ok(())
            }
            PlatformEvent::SecondaryTouchStarted => {
                ui.scene.note_secondary_touch();
                ui.scene.cancel_primary_touch(&ui.tree)
            }
            PlatformEvent::PrimaryTouch {
                id,
                phase,
                x,
                y,
                sample_time,
            } => {
                let scale = state.window.scale_factor()?;
                let position = (
                    physical_to_logical_coord(x as f32, scale),
                    physical_to_logical_coord(y as f32, scale),
                );
                input_dispatch::primary_touch(
                    ui,
                    &state.window,
                    crate::interaction::touch::TouchInput {
                        id,
                        phase,
                        position,
                        modifiers: state.modifiers_state,
                        sample_time,
                    },
                )
            }
            PlatformEvent::TouchFrame(mut frame) => {
                let scale = state.window.scale_factor()?;
                for contact in &mut frame.contacts {
                    contact.position = (
                        physical_to_logical_coord(contact.position.0, scale),
                        physical_to_logical_coord(contact.position.1, scale),
                    );
                }
                input_dispatch::touch_frame(ui, &state.window, frame, state.modifiers_state)
            }
            PlatformEvent::PointerCaptureLost => {
                input_dispatch::cancel_pointer_transactions(ui, &state.window, async_executor)
                    .map(|_| ())
            }
            PlatformEvent::WindowFocused(focused) => {
                #[cfg(target_os = "macos")]
                state.window.update_accessibility_focus(focused);
                let changed = ui.scene.window_focused != focused;
                ui.scene.window_focused = focused;
                if changed {
                    ui.redraw_signal.set(true);
                }
                if !focused {
                    state.modifiers_state = Default::default();
                    input_dispatch::cancel_input_transactions(ui, &state.window, async_executor)
                        .map(|_| ())
                } else {
                    if changed {
                        state.window.request_redraw();
                    }
                    Ok(())
                }
            }
            #[cfg(target_os = "macos")]
            PlatformEvent::NativeCommand(id) => ui
                .invoke_command(&id, crate::command::CommandSource::Control, async_executor)
                .map(|_| ())
                .map_err(Into::into),
            PlatformEvent::KeyboardInput(event) => input_dispatch::keyboard(
                ui,
                &state.window,
                event,
                state.modifiers_state,
                async_executor,
            )
            .map_err(Into::into),
            PlatformEvent::Ime(ime_event) => {
                input_dispatch::ime(ui, &state.window, ime_event, async_executor)
                    .map_err(Into::into)
            }
            PlatformEvent::MouseInput {
                device: PointerDevice::Touch,
                state: button_state,
                button,
                ..
            } if ui.scene.suppress_promoted_touch_click() => {
                // A genuine left press may have acquired capture before the gesture was
                // recognized. Retire that transaction without turning its release into a click.
                if button_state == ElementState::Released && button == MouseButton::Left {
                    input_dispatch::cancel_mouse_press(ui, &state.window, button, async_executor)
                        .map(|_| ())
                } else {
                    Ok(())
                }
            }
            PlatformEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                device,
                x,
                y,
                #[cfg(target_os = "windows")]
                double_click,
            } => {
                // A button message carries an authoritative client position even when Windows did
                // not emit a preceding WM_MOUSEMOVE.
                let ppp = state.window.scale_factor()?;
                let position = (
                    physical_to_logical_coord(x as f32, ppp),
                    physical_to_logical_coord(y as f32, ppp),
                );
                let result = input_dispatch::pointer_down(
                    ui,
                    &state.window,
                    position,
                    button,
                    state.modifiers_state,
                    device,
                    async_executor,
                );
                if ui.scene.take_native_window_drag_request() {
                    // Enter the native loop only after this visitor releases its application
                    // borrow. The runner can then service bounded application wakes as well as
                    // render-state events through one full-app modal dispatcher.
                    // Preserve the originating press across the released App borrow. A native
                    // double click must reach Win32 as caption double click, not a second drag.
                    self.native_drag_request = Some(NativeWindowDragRequest {
                        window: state.window.clone(),
                        #[cfg(target_os = "windows")]
                        double_click,
                    });
                }
                result.map(|_| ())
            }
            PlatformEvent::MouseInput {
                state: ElementState::Released,
                button,
                device,
                x,
                y,
                ..
            } => {
                let ppp = state.window.scale_factor()?;
                let position = (
                    physical_to_logical_coord(x as f32, ppp),
                    physical_to_logical_coord(y as f32, ppp),
                );
                input_dispatch::pointer_up(
                    ui,
                    &state.window,
                    position,
                    button,
                    state.modifiers_state,
                    device,
                    async_executor,
                )
                .map(|_| ())
            }
            PlatformEvent::CursorMoved { x, y, device } => {
                let ppp = state.window.scale_factor()?;
                let x = physical_to_logical_coord(x as f32, ppp);
                let y = physical_to_logical_coord(y as f32, ppp);
                let device = device.unwrap_or_else(|| ui.scene.pointer_device());
                input_dispatch::pointer_move_from_device(
                    ui,
                    &state.window,
                    (x, y),
                    device,
                    async_executor,
                )
                .map(|_| ())
            }
            PlatformEvent::MouseWheel {
                delta_x: dx,
                delta_y: dy,
            } => input_dispatch::mouse(
                ui,
                &state.window,
                MouseEvent::Wheel {
                    delta_x: dx,
                    delta_y: dy,
                    modifiers: state.modifiers_state,
                },
                state.modifiers_state,
                async_executor,
            )
            .map(|_| ()),
            PlatformEvent::RedrawRequested(source) => {
                render_requested_frame(state, source, log_render_error, &mut self.presented_size);
                Ok(())
            }
            _ => Ok(()),
        };

        if may_change_semantics {
            input_dispatch::request_accessibility_sync(&state.ui, &state.window);
        }

        dispatch_result
    }
}

fn prepare_render_state_event<W: Widget + WidgetInit + 'static>(
    state: &mut WindowState<W>,
    event: PlatformEvent,
) -> crate::errors::Result<Option<PlatformEvent>> {
    if matches!(
        &event,
        PlatformEvent::Resized { .. }
            | PlatformEvent::ScaleFactorChanged
            | PlatformEvent::Moved
            | PlatformEvent::DisplayChanged
    ) {
        state.refresh_frame_interval()?;
    }
    match event {
        PlatformEvent::Resized { width, height } => {
            if width > 0 && height > 0 {
                let sizes = crate::window::surface_sizes::SurfaceSizes::from_physical(
                    (width, height),
                    state.window.scale_factor()?,
                )?;
                input_dispatch::queue_viewport_resize(
                    state,
                    sizes,
                    input_dispatch::ResizeRedraw::Paired,
                );
            }
            Ok(None)
        }
        PlatformEvent::ScaleFactorChanged => {
            let sizes = state.window.surface_sizes()?;
            if !sizes.is_empty() {
                input_dispatch::queue_viewport_resize(
                    state,
                    sizes,
                    input_dispatch::ResizeRedraw::Paired,
                );
            }
            Ok(None)
        }
        event => Ok(Some(event)),
    }
}

fn render_accessibility_refresh<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut WindowState<W>,
    log_render_error: &impl Fn(&crate::window::ui::UI<W>, &AppError),
    presented_size: &mut Option<(u32, u32)>,
) {
    // Root-cause fix: WM_GETOBJECT can arrive after state or resize work has been queued. Reuse the
    // frame transaction so the first native tree is published only after those changes have
    // completed layout and presentation; a direct snapshot would mix live state with old geometry.
    match frame_transaction::render_frame(state, Instant::now()) {
        Ok(FrameTransaction::Presented(())) => {
            *presented_size = Some(state.ui.physical_size());
        }
        Ok(FrameTransaction::Deferred(_)) => {}
        Err(error) => {
            log_render_error(&state.ui, &error);
        }
    }
}

fn render_requested_frame<W: Widget + WidgetInit + crate::build::FrameWidget + 'static>(
    state: &mut WindowState<W>,
    source: RedrawSource,
    log_render_error: &impl Fn(&crate::window::ui::UI<W>, &AppError),
    presented_size: &mut Option<(u32, u32)>,
) {
    let resize_pending = state.pending_viewport_resize.is_some();
    let new_work = redraw_starts_new_work(source, state.ui.redraw_signal.get(), resize_pending);
    // Exposure repairs the native surface even when the retained scene is unchanged.
    // It is not a model invalidation and must not revive a stalled frame transaction.
    let exposed = matches!(source, RedrawSource::NativeExposure);
    if !(new_work || exposed) || !state.frame_coordinator.begin_redraw(new_work) {
        state.window.cancel_scheduled_redraw();
        return;
    }
    let now = Instant::now();
    let next_frame = state.last_frame_time + state.frame_interval;
    let native_size_move = state.window.is_native_size_move();
    if should_defer_redraw(now, next_frame, native_size_move) {
        // DefWindowProc runs its own modal loop for native Snap. Its loop does not poll our normal
        // waitable timer, so arm an HWND timer as well.
        state.ui.redraw_signal.set(true);
        state.window.request_redraw_at(next_frame);
        return;
    }
    state.window.cancel_scheduled_redraw();
    let cadence_anchor = if native_size_move {
        now
    } else if now.saturating_duration_since(next_frame) < state.frame_interval {
        next_frame
    } else {
        now
    };
    match frame_transaction::render_frame(state, cadence_anchor) {
        Ok(FrameTransaction::Presented(())) => {
            *presented_size = Some(state.ui.physical_size());
        }
        Ok(FrameTransaction::Deferred(_)) => {}
        Err(error) => {
            log_render_error(&state.ui, &error);
        }
    }
}

fn redraw_starts_new_work(
    source: RedrawSource,
    reactively_invalidated: bool,
    resize_pending: bool,
) -> bool {
    reactively_invalidated || resize_pending || matches!(source, RedrawSource::Explicit)
}

fn should_defer_redraw(now: Instant, next_frame: Instant, native_size_move: bool) -> bool {
    !native_size_move && now < next_frame
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "windows")]
    mod native_exposure;

    use std::time::Duration;

    use super::{redraw_starts_new_work, should_defer_redraw};
    use crate::window::platform_event::RedrawSource;

    #[test]
    fn explicit_redraw_is_new_work_even_without_a_reactive_invalidation() {
        assert!(!redraw_starts_new_work(
            RedrawSource::Native(7),
            false,
            false
        ));
        assert!(redraw_starts_new_work(RedrawSource::Explicit, false, false));
    }

    #[test]
    fn reactive_invalidation_makes_a_native_redraw_new_work() {
        assert!(redraw_starts_new_work(RedrawSource::Native(7), true, false));
    }

    #[test]
    fn pending_resize_makes_its_paired_native_redraw_new_work() {
        assert!(redraw_starts_new_work(RedrawSource::Native(7), false, true));
    }

    #[test]
    fn native_size_move_never_exposes_a_new_window_rect_with_an_old_texture() {
        let now = std::time::Instant::now();
        let next_frame = now + Duration::from_millis(7);

        assert!(should_defer_redraw(now, next_frame, false));
        assert!(!should_defer_redraw(now, next_frame, true));
    }
}
