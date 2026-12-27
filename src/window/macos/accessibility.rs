//! Main-thread AccessKit bridge for the AppKit content view.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    rc::Rc,
};

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_macos::SubclassingAdapter;
use crossbeam::channel::Sender;

use crate::{
    accessibility::{AccessibilityTree, action_from_request},
    semantics::AutomationSnapshot,
    window::{
        platform_event::{PlatformEvent, PlatformEventEnvelope},
        platform_window_id::PlatformWindowId,
    },
};

use super::ffi;

thread_local! {
    // AppKit and SubclassingAdapter are main-thread objects. PlatformWindow can be
    // dropped on another thread, so its native-owner teardown removes this entry on main.
    static ADAPTERS: RefCell<HashMap<PlatformWindowId, PlatformAccessibility>> = RefCell::new(HashMap::new());
}

struct State {
    tree: RefCell<AccessibilityTree>,
    active: Cell<bool>,
}

struct PlatformAccessibility {
    adapter: SubclassingAdapter,
    state: Rc<State>,
    title: String,
}

#[derive(Clone)]
struct NativeEventSender {
    window_id: PlatformWindowId,
    sender: Sender<PlatformEventEnvelope>,
}

impl NativeEventSender {
    fn send(&self, event: PlatformEvent) {
        if self
            .sender
            .send(PlatformEventEnvelope {
                window_id: self.window_id,
                event,
            })
            .is_ok()
        {
            unsafe { ffi::gfx_app_wake() };
        }
    }
}

struct NativeActivationHandler {
    state: Rc<State>,
    events: NativeEventSender,
}

impl ActivationHandler for NativeActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let initial = self.state.tree.borrow().full_update();
        if !self.state.active.replace(true) && initial.is_none() {
            // The placeholder is temporary. The UI thread must publish geometry
            // after a successful frame, not capture an old semantic-only layout.
            self.events
                .send(PlatformEvent::AccessibilityRefreshRequested);
        }
        initial
    }
}

struct NativeActionHandler(NativeEventSender);

impl ActionHandler for NativeActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        if let Some(action) = action_from_request(request) {
            self.0.send(PlatformEvent::AccessibilityAction(action));
        }
    }
}

pub(in crate::window) fn register(
    owner: *mut c_void,
    window_id: PlatformWindowId,
    title: &str,
    sender: Sender<PlatformEventEnvelope>,
) {
    assert!(
        unsafe { ffi::gfx_is_main() },
        "AccessKit requires AppKit main"
    );
    let state = Rc::new(State {
        tree: RefCell::new(AccessibilityTree::default()),
        active: Cell::new(false),
    });
    let events = NativeEventSender { window_id, sender };
    let adapter = unsafe {
        SubclassingAdapter::new(
            ffi::gfx_window_view(owner),
            NativeActivationHandler {
                state: state.clone(),
                events: events.clone(),
            },
            NativeActionHandler(events),
        )
    };
    let previous = ADAPTERS.with(|adapters| {
        adapters.borrow_mut().insert(
            window_id,
            PlatformAccessibility {
                adapter,
                state,
                title: title.to_owned(),
            },
        )
    });
    assert!(
        previous.is_none(),
        "native accessibility adapter initialized twice"
    );
}

pub(in crate::window) extern "C" fn release(window_id: u64) {
    // A panic must not unwind through Objective-C while its view is closing.
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert!(
            unsafe { ffi::gfx_is_main() },
            "AccessKit requires AppKit main"
        );
        let adapter = ADAPTERS.with(|adapters| {
            adapters
                .borrow_mut()
                .remove(&PlatformWindowId::from_u64(window_id))
        });
        drop(adapter);
    }))
    .is_err()
    {
        std::process::abort();
    }
}

pub(in crate::window) fn is_active(window_id: PlatformWindowId) -> bool {
    debug_assert!(unsafe { ffi::gfx_is_main() });
    ADAPTERS.with(|adapters| {
        adapters
            .borrow()
            .get(&window_id)
            .is_some_and(|entry| entry.state.active.get())
    })
}

pub(in crate::window) fn publish(
    window_id: PlatformWindowId,
    snapshot: &AutomationSnapshot,
    sizes: crate::window::surface_sizes::SurfaceSizes,
) {
    debug_assert!(unsafe { ffi::gfx_is_main() });
    let events = ADAPTERS.with(|adapters| {
        let mut adapters = adapters.borrow_mut();
        let entry = adapters.get_mut(&window_id)?;
        if !entry.state.active.get() {
            return None;
        }
        let update = entry
            .state
            .tree
            .borrow_mut()
            .update(snapshot, &entry.title, sizes);
        entry.adapter.update_if_active(|| update)
    });
    if let Some(events) = events {
        events.raise();
    }
}

pub(in crate::window) fn update_focus(window_id: PlatformWindowId, focused: bool) {
    debug_assert!(unsafe { ffi::gfx_is_main() });
    let events = ADAPTERS.with(|adapters| {
        adapters
            .borrow_mut()
            .get_mut(&window_id)
            .and_then(|entry| entry.adapter.update_view_focus_state(focused))
    });
    if let Some(events) = events {
        events.raise();
    }
}

#[cfg(feature = "native-window-tests")]
pub(crate) fn verify_native_accessibility<T: Send + 'static>(
    window: &crate::window::platform_window::PlatformWindow,
    event_loop: &super::NativeEventLoop<T>,
) {
    use crate::{
        accessibility::{AccessibilityAction, AccessibilityActionKind},
        semantics::{AutomationBounds, AutomationNode, AutomationNodeId, SemanticRole},
        window::platform_event::PlatformEvent,
    };
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSString;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().unwrap();
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        panic!("expected AppKit view");
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    let _: *mut AnyObject = unsafe { msg_send![&*view, accessibilityChildren] };
    assert!(window.accessibility_is_active());
    assert!(
        std::iter::from_fn(|| event_loop.try_window_event()).any(|event| {
            event.window_id == window.id()
                && matches!(event.event, PlatformEvent::AccessibilityRefreshRequested)
        })
    );

    let id = AutomationNodeId(42);
    let button = AutomationNode {
        visible: true,
        url: None,
        id,
        parent: None,
        children: Vec::new(),
        active_descendant: None,
        controls: Vec::new(),
        labelled_by: Vec::new(),
        described_by: Vec::new(),
        error_message: None,
        read_only: None,
        required: None,
        multiline: None,
        protected: None,
        current_page: None,
        role_description: None,
        heading_level: None,
        clips_children: false,
        modal: false,
        automation_id: Some("native-button".into()),
        role: SemanticRole::Button,
        orientation: None,
        name: Some("Open report".into()),
        value: None,
        placeholder: None,
        value_text: None,
        numeric_range: None,
        value_settable: false,
        bounds: AutomationBounds::new(2.0, 3.0, 40.0, 20.0),
        focused: false,
        disabled: false,
        focusable: true,
        invokable: true,
        clickable: true,
        checked: None,
        pressed: None,
        indeterminate: None,
        invalid: None,
        selected: None,
        expanded: None,
        has_popup: None,
        multiselectable: None,
        expandable: false,
        item_count: None,
        index_scrollable: false,
    };
    window
        .publish_accessibility(&AutomationSnapshot {
            roots: vec![id],
            nodes: vec![button],
            ..Default::default()
        })
        .unwrap();
    let children: *mut AnyObject = unsafe { msg_send![&*view, accessibilityChildren] };
    let root: *mut AnyObject = unsafe { msg_send![&*children, objectAtIndex: 0usize] };
    let children: *mut AnyObject = unsafe { msg_send![&*root, accessibilityChildren] };
    let count: usize = unsafe { msg_send![&*children, count] };
    assert_eq!(count, 1);
    let button: *mut AnyObject = unsafe { msg_send![&*children, objectAtIndex: 0usize] };
    let title: *mut NSString = unsafe { msg_send![&*button, accessibilityTitle] };
    assert_eq!(unsafe { &*title }.to_string(), "Open report");
    let pressed: bool = unsafe { msg_send![&*button, accessibilityPerformPress] };
    assert!(pressed);
    assert!(
        std::iter::from_fn(|| event_loop.try_window_event()).any(|event| {
            event.window_id == window.id()
                && matches!(
                    event.event,
                    PlatformEvent::AccessibilityAction(AccessibilityAction {
                        target: AutomationNodeId(42),
                        kind: AccessibilityActionKind::Activate,
                    })
                )
        })
    );

    window
        .publish_accessibility(&AutomationSnapshot::default())
        .unwrap();
    let children: *mut AnyObject = unsafe { msg_send![&*root, accessibilityChildren] };
    let count: usize = unsafe { msg_send![&*children, count] };
    assert_eq!(
        count, 0,
        "removed semantic nodes must disappear from VoiceOver"
    );
}

#[cfg(feature = "native-window-tests")]
pub(crate) fn assert_released(window_id: PlatformWindowId) {
    ADAPTERS.with(|adapters| assert!(!adapters.borrow().contains_key(&window_id)));
}
