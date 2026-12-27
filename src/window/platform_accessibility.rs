//! Win32 UI Automation adapter backed by gfx_ui's immutable semantic snapshot.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_windows::{self as uia, Adapter};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};

use crate::{
    accessibility::{AccessibilityTree, action_from_request},
    semantics::AutomationSnapshot,
};

use super::{
    native_error::{EventLoopClosed, native_state},
    platform_event::{PlatformEvent, PlatformEventEnvelope},
    platform_event_loop::EventLoopHandle,
    platform_window::PlatformWindowId,
};

pub(crate) struct PlatformAccessibility {
    adapter: Mutex<Adapter>,
    tree: Mutex<AccessibilityTree>,
    title: String,
    active: AtomicBool,
    native_events: NativeEventSender,
}

impl PlatformAccessibility {
    pub(crate) fn new(
        hwnd: HWND,
        title: String,
        window_id: PlatformWindowId,
        events: EventLoopHandle,
    ) -> Self {
        let native_events = NativeEventSender { window_id, events };
        Self {
            adapter: Mutex::new(Adapter::new(
                // AccessKit wraps these native handles with its own windows crate version.
                uia::HWND(hwnd.0),
                false,
                NativeActionHandler(native_events.clone()),
            )),
            tree: Mutex::new(AccessibilityTree::default()),
            title,
            active: AtomicBool::new(false),
            native_events,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub(crate) fn publish(
        &self,
        snapshot: &AutomationSnapshot,
        sizes: super::surface_sizes::SurfaceSizes,
    ) -> anyhow::Result<()> {
        let incremental = native_state(&self.tree, "accessibility snapshot")?.update(
            snapshot,
            &self.title,
            sizes,
        );
        let events =
            native_state(&self.adapter, "accessibility adapter")?.update_if_active(|| incremental);
        // Raising events may synchronously re-enter WM_GETOBJECT. Never retain either mutex here.
        if let Some(events) = events {
            events.raise();
        }
        Ok(())
    }

    pub(crate) fn handle_wm_getobject(
        &self,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> anyhow::Result<Option<LRESULT>> {
        let initial = native_state(&self.tree, "accessibility snapshot")?.full_update();
        let mut activation = SnapshotActivation(initial);
        let mut adapter = native_state(&self.adapter, "accessibility adapter")?;
        let result = adapter.handle_wm_getobject(
            uia::WPARAM(wparam.0),
            uia::LPARAM(lparam.0),
            &mut activation,
        );
        drop(adapter);
        if result.is_some() && !self.active.swap(true, Ordering::AcqRel) {
            // Activation may happen while no frame is pending. Queue a UI-thread snapshot now;
            // AccessKit keeps a placeholder root until that full update arrives. Unsupported
            // legacy object IDs must not turn on per-frame accessibility work.
            self.native_events
                .send(PlatformEvent::AccessibilityRefreshRequested)?;
        }
        Ok(result.map(|result| LRESULT(result.into().0)))
    }

    pub(crate) fn update_window_focus(&self, focused: bool) -> anyhow::Result<()> {
        let events = native_state(&self.adapter, "accessibility adapter")?
            .update_window_focus_state(focused);
        if let Some(events) = events {
            events.raise();
        }
        Ok(())
    }
}

struct SnapshotActivation(Option<TreeUpdate>);

impl ActivationHandler for SnapshotActivation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.take()
    }
}

#[derive(Clone)]
struct NativeEventSender {
    window_id: PlatformWindowId,
    events: EventLoopHandle,
}

impl NativeEventSender {
    fn send(&self, event: PlatformEvent) -> anyhow::Result<()> {
        self.events.send_window_event(PlatformEventEnvelope {
            window_id: self.window_id,
            event,
        })
    }
}

struct NativeActionHandler(NativeEventSender);

impl ActionHandler for NativeActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        if let Some(action) = action_from_request(request)
            && let Err(error) = self.0.send(PlatformEvent::AccessibilityAction(action))
            && !error.is::<EventLoopClosed>()
        {
            // COM callbacks cannot return the queue/wake failure. A closed application has
            // retired this handler; other failures must remain observable at the callback edge.
            log::error!("native accessibility action delivery failed: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        platform_event_loop::NativeEventLoop,
        platform_window::{PlatformWindow, PlatformWindowOptions},
        platform_window_events::dispatch_for,
        surface_sizes::SurfaceSizes,
    };
    use super::*;
    use crate::{
        accessibility::{AccessibilityAction, AccessibilityActionKind},
        semantics::AutomationNodeId,
    };
    use accesskit::{Action, ActionData, NodeId, TreeId};

    fn window(events: &NativeEventLoop<()>) -> std::sync::Arc<PlatformWindow> {
        PlatformWindow::create(
            events.handle(),
            PlatformWindowOptions {
                title: "Native accessibility publication regression",
                inner_size: Some((320, 240)),
                minimum_inner_size: (0, 0),
                position: None,
                resizable: true,
                transparent: false,
                custom_title_bar: false,
                always_on_top: false,
            },
        )
        .unwrap()
    }

    #[test]
    fn poisoned_accessibility_state_reports_failure_without_unwinding_through_window_proc() {
        use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_GETOBJECT};
        for poison_tree in [true, false] {
            let events = NativeEventLoop::<()>::new().unwrap();
            let window = window(&events);
            let dispatch = unsafe { dispatch_for(window.hwnd()) }.unwrap();
            let accessibility = dispatch.accessibility().unwrap();
            let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if poison_tree {
                    let _tree = accessibility.tree.lock().unwrap();
                    panic!("interrupted semantic publication");
                } else {
                    let _adapter = accessibility.adapter.lock().unwrap();
                    panic!("interrupted native publication");
                }
            }));
            assert!(interrupted.is_err());
            assert!(
                accessibility
                    .publish(
                        &AutomationSnapshot::default(),
                        SurfaceSizes::from_physical((320, 240), 1.0).unwrap()
                    )
                    .is_err()
            );
            assert!(
                accessibility
                    .handle_wm_getobject(WPARAM(0), LPARAM(0))
                    .is_err()
            );
            assert_eq!(
                accessibility.update_window_focus(true).is_err(),
                !poison_tree
            );
            unsafe {
                SendMessageW(
                    window.hwnd(),
                    WM_GETOBJECT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                )
            };
            assert!(std::iter::from_fn(|| events.try_window_event()).any(|event| matches!(event.event, PlatformEvent::NativeFailure(error) if error.to_string().contains("poisoned"))));
        }
    }

    #[test]
    fn late_focus_and_object_messages_cannot_reenter_a_retired_adapter() {
        use windows::Win32::UI::WindowsAndMessaging::{
            SendMessageW, WM_GETOBJECT, WM_KILLFOCUS, WM_SETFOCUS,
        };

        let events = NativeEventLoop::<()>::new().unwrap();
        let window = window(&events);
        let dispatch = unsafe { dispatch_for(window.hwnd()) }.unwrap();
        let adapter = dispatch.accessibility().unwrap();
        // Poisoning makes any late call observable without tearing down TLS inside WindowProc.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = adapter.adapter.lock().unwrap();
            panic!("mark native adapter access");
        }));
        let failures = |message| {
            unsafe { SendMessageW(window.hwnd(), message, Some(WPARAM(0)), Some(LPARAM(0))) };
            std::iter::from_fn(|| events.try_window_event())
                .filter(|event| matches!(event.event, PlatformEvent::NativeFailure(_)))
                .count()
        };
        assert_eq!(failures(WM_SETFOCUS), 1);
        events.shutdown().unwrap();
        assert_eq!(failures(WM_KILLFOCUS), 0);
        assert_eq!(failures(WM_GETOBJECT), 0);
    }

    #[test]
    fn native_actions_are_queued_for_the_ui_thread() {
        let event_loop = NativeEventLoop::<()>::new().unwrap();
        let window_id = PlatformWindowId::next().unwrap();
        let mut handler = NativeActionHandler(NativeEventSender {
            window_id,
            events: event_loop.handle().clone(),
        });
        handler.do_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data: None,
        });

        let event = event_loop.try_window_event().unwrap();
        assert_eq!(event.window_id, window_id);
        let PlatformEvent::AccessibilityAction(action) = event.event else {
            panic!("expected an accessibility action");
        };
        assert_eq!(
            action,
            AccessibilityAction {
                target: AutomationNodeId(42),
                kind: AccessibilityActionKind::Activate,
            }
        );
    }

    #[test]
    fn unsupported_native_actions_are_not_forwarded() {
        let event_loop = NativeEventLoop::<()>::new().unwrap();
        let mut handler = NativeActionHandler(NativeEventSender {
            window_id: PlatformWindowId::next().unwrap(),
            events: event_loop.handle().clone(),
        });
        handler.do_action(ActionRequest {
            action: Action::SetTextSelection,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data: None,
        });

        assert!(event_loop.try_window_event().is_none());
    }

    #[test]
    fn native_text_and_numeric_values_preserve_their_types() {
        let event_loop = NativeEventLoop::<()>::new().unwrap();
        let window_id = PlatformWindowId::next().unwrap();
        let mut handler = NativeActionHandler(NativeEventSender {
            window_id,
            events: event_loop.handle().clone(),
        });
        for data in [
            ActionData::Value("hello".into()),
            ActionData::NumericValue(0.75),
        ] {
            handler.do_action(ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: NodeId(42),
                data: Some(data),
            });
        }

        let values: Vec<_> = std::iter::from_fn(|| event_loop.try_window_event())
            .map(|event| match event.event {
                PlatformEvent::AccessibilityAction(AccessibilityAction {
                    kind: AccessibilityActionKind::SetValue(value),
                    ..
                }) => value,
                _ => panic!("expected a SetValue accessibility action"),
            })
            .collect();
        assert_eq!(
            values,
            [
                crate::semantics::AutomationValue::Text("hello".into()),
                crate::semantics::AutomationValue::Number(0.75),
            ]
        );
    }
}
