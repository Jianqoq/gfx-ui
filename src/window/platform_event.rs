use std::time::Duration;

use crate::accessibility::AccessibilityAction;
use crate::input::{ElementState, Ime, ModifiersState, MouseButton};
use crate::interaction::{PointerDevice, TouchPhase, keyboard::input::KeyInput};

use super::platform_window::PlatformWindowId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum ModalWakeReason {
    Application,
    Deadline,
}

pub(crate) const MODAL_DEADLINE_HEADROOM: Duration = Duration::from_millis(1);

/// Identifies whether a redraw came from the native paint scheduler or an explicit public API.
///
/// Native paint messages may already be queued when a non-converging frame is latched. They must
/// not restart that same frame indefinitely, while a later explicit request represents new work
/// and must be able to recover the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RedrawSource {
    /// A scheduler wake. Nonzero identifies a framework paint epoch with no exposed region;
    /// zero denotes a wake without that token, such as `WM_SIZE` or the retry timer.
    Native(u64),
    /// A nonempty Windows paint region, independent of application invalidation.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    NativeExposure,
    Explicit,
}

/// Platform-neutral events emitted by the native window backend.
///
/// Windows builds produce these directly from Win32 messages. Keeping this small event vocabulary
/// outside the runner prevents the UI dispatcher from depending on a particular event-loop crate.
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum PlatformEvent {
    NativeFailure(super::native_error::NativeFailure),
    #[cfg(target_os = "windows")]
    NativeResizeFailed {
        request: super::native_resize::NativeResizeId,
        error: super::automation::UiAutomationError,
    },
    #[cfg(target_os = "windows")]
    NativeResizeFinished {
        request: super::native_resize::NativeResizeId,
        result: Result<(u32, u32), super::native_error::NativeFailure>,
    },
    CloseRequested,
    #[cfg(target_os = "macos")]
    NativeCommand(crate::command::CommandId),
    Destroyed,
    Resized {
        width: u32,
        height: u32,
    },
    ScaleFactorChanged,
    DisplayChanged,
    Moved,
    WindowFocused(bool),
    PointerCaptureLost,
    SecondaryTouchStarted,
    PrimaryTouch {
        id: u32,
        phase: TouchPhase,
        x: f64,
        y: f64,
        sample_time: Option<std::time::Duration>,
    },
    TouchFrame(crate::interaction::touch::TouchFrame),
    ModifiersChanged(ModifiersState),
    KeyboardInput(KeyInput),
    Ime(Ime),
    MouseInput {
        state: ElementState,
        button: MouseButton,
        device: PointerDevice,
        x: f64,
        y: f64,
        #[cfg(target_os = "windows")]
        double_click: bool,
    },
    CursorMoved {
        x: f64,
        y: f64,
        /// Native samples without device metadata retain the last input source.
        device: Option<PointerDevice>,
    },
    MouseWheel {
        delta_x: f32,
        delta_y: f32,
    },
    AccessibilityRefreshRequested,
    AccessibilityAction(AccessibilityAction),
    /// The normal thread-message wake is not dispatched while DefWindowProc owns a nested native
    /// move/size loop. This HWND wake gives the runner one bounded application/scheduler turn.
    ModalLoopWake(ModalWakeReason),
    RedrawRequested(RedrawSource),
}

impl PlatformEvent {
    /// Input callbacks and native accessibility actions may mutate semantic-only state even when
    /// no paint property changes. The runner uses this to schedule one coherent published frame.
    pub(crate) const fn may_change_semantics(&self) -> bool {
        #[cfg(target_os = "macos")]
        if matches!(self, Self::NativeCommand(_)) {
            return true;
        }
        matches!(
            self,
            Self::WindowFocused(false)
                | Self::PointerCaptureLost
                | Self::KeyboardInput(_)
                | Self::Ime(_)
                | Self::PrimaryTouch { .. }
                | Self::TouchFrame(_)
                | Self::MouseInput { .. }
                | Self::CursorMoved { .. }
                | Self::MouseWheel { .. }
                | Self::AccessibilityAction(_)
        )
    }
}

#[cfg(target_os = "windows")]
impl PlatformEvent {
    /// Events that are safe and necessary to dispatch from a Win32 modal move/resize loop.
    /// Input, close, and lifecycle events stay queued. `ModalLoopWake` is the sole bounded
    /// application scheduling boundary. NativeResizeFailed only retires automation bookkeeping;
    /// NativeResizeFinished stays queued until the real native call and its cleanup have ended.
    pub(crate) const fn is_native_modal_dispatch_safe(&self) -> bool {
        matches!(
            self,
            Self::Resized { .. }
                | Self::NativeResizeFailed { .. }
                | Self::ScaleFactorChanged
                | Self::DisplayChanged
                | Self::ModalLoopWake(_)
                | Self::RedrawRequested(_)
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PlatformEventEnvelope {
    pub window_id: PlatformWindowId,
    pub event: PlatformEvent,
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::{ModalWakeReason, PlatformEvent, RedrawSource};

    #[test]
    fn only_explicitly_safe_events_may_dispatch_from_a_native_modal_loop() {
        assert!(
            PlatformEvent::Resized {
                width: 800,
                height: 600,
            }
            .is_native_modal_dispatch_safe()
        );
        assert!(PlatformEvent::ScaleFactorChanged.is_native_modal_dispatch_safe());
        assert!(PlatformEvent::DisplayChanged.is_native_modal_dispatch_safe());
        assert!(
            PlatformEvent::ModalLoopWake(ModalWakeReason::Application)
                .is_native_modal_dispatch_safe()
        );
        assert!(
            PlatformEvent::RedrawRequested(RedrawSource::Native(7)).is_native_modal_dispatch_safe()
        );
        assert!(!PlatformEvent::CloseRequested.is_native_modal_dispatch_safe());
        assert!(!PlatformEvent::Destroyed.is_native_modal_dispatch_safe());
        let request = crate::window::native_resize::NativeResizeId::next().unwrap();
        assert!(
            PlatformEvent::NativeResizeFailed {
                request,
                error: crate::window::automation::UiAutomationError::WindowClosed
            }
            .is_native_modal_dispatch_safe()
        );
        assert!(
            !PlatformEvent::NativeResizeFinished {
                request,
                result: Ok((800, 600))
            }
            .is_native_modal_dispatch_safe()
        );
    }

    #[test]
    fn input_and_accessibility_actions_may_change_semantics() {
        use crate::{
            accessibility::{AccessibilityAction, AccessibilityActionKind},
            input::{Key, NamedKey},
            semantics::AutomationNodeId,
        };

        assert!(
            PlatformEvent::KeyboardInput(crate::interaction::keyboard::input::KeyInput::pressed(
                Key::Named(NamedKey::Space)
            ))
            .may_change_semantics()
        );
        assert!(
            PlatformEvent::AccessibilityAction(AccessibilityAction {
                target: AutomationNodeId(7),
                kind: AccessibilityActionKind::Focus,
            })
            .may_change_semantics()
        );
        assert!(!PlatformEvent::ModifiersChanged(Default::default()).may_change_semantics());
        assert!(!PlatformEvent::RedrawRequested(RedrawSource::Native(7)).may_change_semantics());
    }
}
