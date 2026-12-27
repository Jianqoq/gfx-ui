use crate::{core::id::ElementId, semantics::AutomationValue};

use crate::{interaction::mouse_handler::MouseButton, scene::scene::SceneEvent};

pub struct Mounted {
    pub id: ElementId,
}

pub struct LayoutUpdated {
    pub id: ElementId,
}

pub struct LayoutUpdatedAfterVisible {
    pub id: ElementId,
}

pub struct PosUpdated {
    pub id: ElementId,
}

/// Logical client extent changed.
///
/// [`crate::build::Widget::on_viewport_resize_before_layout`] delivers this before layout for
/// responsive state that selects the layout itself. [`crate::build::Widget::on_viewport_resize`]
/// delivers it after layout for geometry that depends on committed positions and sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportResized {
    pub id: ElementId,
    pub width: f32,
    pub height: f32,
}

pub struct VisibleChanged {
    pub id: ElementId,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clicked {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    pub button: MouseButton,
    /// Modifier state at the matching pointer release.
    pub modifiers: crate::input::ModifiersState,
}

impl From<Clicked> for SceneEvent {
    fn from(clicked: Clicked) -> SceneEvent {
        SceneEvent::Clicked(clicked)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseDown {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    pub button: MouseButton,
    /// Modifier state at this pointer press, independent of the later release.
    pub modifiers: crate::input::ModifiersState,
}

impl From<MouseDown> for SceneEvent {
    fn from(mouse_down: MouseDown) -> SceneEvent {
        SceneEvent::MouseDown(mouse_down)
    }
}

/// Pointer release delivered to the component that received the matching press.
///
/// Unlike `Clicked`, this is emitted even when the pointer is released outside the component. That
/// guarantee lets controls reliably clear visual pressed state. `id` is the current bubbling owner;
/// `press_target` remains the component that owned the press, and `released_over_target` reports
/// whether the release still hit that original owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseUp {
    pub id: ElementId,
    pub press_target: ElementId,
    pub released_over_target: bool,
    pub x: f32,
    pub y: f32,
    pub button: MouseButton,
    /// Modifier snapshot at the native release; cancellation cleanup has no release modifiers.
    pub modifiers: crate::input::ModifiersState,
    /// Capture loss or explicit press cancellation, rather than a real button release.
    pub cancelled: bool,
}

impl From<MouseUp> for SceneEvent {
    fn from(mouse_up: MouseUp) -> SceneEvent {
        SceneEvent::MouseUp(mouse_up)
    }
}

/// Origin of a semantic control activation.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ActivationSource {
    Pointer {
        x: f32,
        y: f32,
        button: MouseButton,
        /// Modifier state at pointer release.
        modifiers: crate::input::ModifiersState,
    },
    Keyboard,
    /// An application or associated label requested this semantic activation.
    Programmatic,
    /// A platform accessibility client invoked the control through its semantic provider.
    Accessibility,
}

/// Platform-independent activation shared by pointer, keyboard, and accessibility input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Activated {
    pub id: ElementId,
    pub source: ActivationSource,
}

impl From<Activated> for SceneEvent {
    fn from(activated: Activated) -> SceneEvent {
        SceneEvent::Activated(activated)
    }
}

/// The operation that committed a focus transition; independent of visible-focus styling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FocusOrigin {
    Pointer,
    KeyboardNavigation {
        reverse: bool,
    },
    /// Keyboard interaction changed visible modality without moving focus.
    KeyboardInput,
    Programmatic,
    ScopeEntry,
    Restoration,
}

/// Origin of a request to dismiss the active transient interaction scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DismissSource {
    Escape,
    Backdrop,
    /// A pointer press landed outside the active non-modal transient surface.
    OutsidePointer,
    /// Committed keyboard/programmatic/pointer focus moved from inside the scope to outside.
    FocusOut {
        origin: FocusOrigin,
    },
}

/// Request delivered to the root of the active modal or non-modal dismiss scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissRequested {
    pub id: ElementId,
    pub source: DismissSource,
}

impl From<DismissRequested> for SceneEvent {
    fn from(request: DismissRequested) -> SceneEvent {
        SceneEvent::DismissRequested(request)
    }
}

/// Native accessibility focus request, independent of pointer and sequential keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessibilityFocusRequested {
    pub id: ElementId,
}
impl From<AccessibilityFocusRequested> for SceneEvent {
    fn from(request: AccessibilityFocusRequested) -> SceneEvent {
        SceneEvent::AccessibilityFocusRequested(request)
    }
}

/// Origin of a semantic value replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValueActionSource {
    Automation,
    Accessibility,
}

/// Request to replace a control's product-facing value through its normal state transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct SetValueRequested {
    pub id: ElementId,
    pub value: AutomationValue,
    pub source: ValueActionSource,
}

impl From<SetValueRequested> for SceneEvent {
    fn from(request: SetValueRequested) -> SceneEvent {
        SceneEvent::SetValueRequested(request)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseMove {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    /// Logical-coordinate delta since the last dispatched move in this window.
    pub movement_x: f32,
    pub movement_y: f32,
}

impl From<MouseMove> for SceneEvent {
    fn from(mouse_move: MouseMove) -> SceneEvent {
        SceneEvent::MouseMove(mouse_move)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hovered {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
}

impl From<Hovered> for SceneEvent {
    fn from(hovered: Hovered) -> SceneEvent {
        SceneEvent::Hovered(hovered)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoveredOut {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
}
impl From<HoveredOut> for SceneEvent {
    fn from(hovered_out: HoveredOut) -> SceneEvent {
        SceneEvent::HoveredOut(hovered_out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragStarted {
    pub id: ElementId,
    /// Window-space pointer origin retained from the matching primary-button press.
    pub start_x: f32,
    pub start_y: f32,
    pub x: f32,
    pub y: f32,
    /// Modifier state retained from the matching primary-button press.
    pub modifiers: crate::input::ModifiersState,
}
impl From<DragStarted> for SceneEvent {
    fn from(drag_started: DragStarted) -> SceneEvent {
        SceneEvent::DragStarted(drag_started)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dragging {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub total_dx: f32,
    pub total_dy: f32,
}
impl From<Dragging> for SceneEvent {
    fn from(dragging: Dragging) -> SceneEvent {
        SceneEvent::Dragging(dragging)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragEnded {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    pub total_dx: f32,
    pub total_dy: f32,
    /// True when capture ended because the input transaction was cancelled rather than released.
    pub cancelled: bool,
}
impl From<DragEnded> for SceneEvent {
    fn from(drag_ended: DragEnded) -> SceneEvent {
        SceneEvent::DragEnded(drag_ended)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selected {
    pub id: ElementId,
}
impl From<Selected> for SceneEvent {
    fn from(selected: Selected) -> SceneEvent {
        SceneEvent::Selected(selected)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Deselected {
    pub id: ElementId,
}
impl From<Deselected> for SceneEvent {
    fn from(deselected: Deselected) -> SceneEvent {
        SceneEvent::Deselected(deselected)
    }
}
/// Reports focus ownership and whether the current input modality should reveal it visually.
///
/// A focused element can receive this event again when only `focus_visible` changes. This lets a
/// pointer press hide a keyboard focus indicator without emitting a false blur/focus transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Focused {
    pub id: ElementId,
    /// Previous native focus owner. A visible-modality-only update names the current owner.
    /// This provenance is an immutable event snapshot and survives retargeting to an ancestor.
    pub related_target: Option<ElementId>,
    /// Immutable cause of this transition. Programmatic focus can also be visible, so
    /// keyboard direction must never be inferred from `focus_visible` or the current scene.
    pub origin: FocusOrigin,
    /// Whether focus should have a visible keyboard affordance.
    ///
    /// Pointer focus reports `false` and Tab navigation reports `true`. Programmatic requests
    /// choose this affordance independently of their immutable Programmatic origin.
    pub focus_visible: bool,
}
impl Focused {
    pub const fn is_focus_visible(&self) -> bool {
        self.focus_visible
    }
}
impl From<Focused> for SceneEvent {
    fn from(focused: Focused) -> SceneEvent {
        SceneEvent::Focused(focused)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blurred {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
}
impl From<Blurred> for SceneEvent {
    fn from(blurred: Blurred) -> SceneEvent {
        SceneEvent::Blurred(blurred)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wheel {
    pub id: ElementId,
    pub x: f32,
    pub y: f32,
    pub delta_x: f32,
    pub delta_y: f32,
    pub modifiers: crate::input::ModifiersState,
}

/// Deterministic content-space scrolling that is independent of wheel sensitivity.
///
/// Positive deltas move content right/down and therefore reduce the corresponding logical scroll
/// offset. This is the semantic counterpart to [`Wheel`], whose deltas remain device input and
/// may be scaled by a component's configured sensitivity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollBy {
    pub id: ElementId,
    pub delta_x: f32,
    pub delta_y: f32,
}

/// Physical direction of a Left or Right arrow key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HorizontalScrollDirection {
    Left,
    Right,
}

/// Default scroll action from an unclaimed horizontal arrow on the focused element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HorizontalScrollKey {
    pub focused: ElementId,
    pub direction: HorizontalScrollDirection,
}

/// A physical scroll navigation request left unclaimed by the focused control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollNavigation {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    /// Upward page navigation from Shift+Space.
    SpacePageUp,
    /// Downward page navigation from Space.
    SpacePageDown,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollKey {
    pub focused: ElementId,
    pub navigation: ScrollNavigation,
    /// The modifier state of the original key press.
    pub modifiers: crate::input::ModifiersState,
}

/// Semantic request to materialize a logical collection item by index.
///
/// Unlike pointer wheel input, this action is deterministic and works when the target item does
/// not yet have layout bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollToIndex {
    pub id: ElementId,
    pub index: usize,
}
impl From<Wheel> for SceneEvent {
    fn from(wheel: Wheel) -> SceneEvent {
        SceneEvent::Wheel(Wheel {
            id: wheel.id,
            x: wheel.x,
            y: wheel.y,
            delta_x: wheel.delta_x,
            delta_y: wheel.delta_y,
            modifiers: wheel.modifiers,
        })
    }
}
