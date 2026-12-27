use std::time::Duration;

use crate::{
    command::CommandId,
    input::{Ime, Key, ModifiersState},
    interaction::{keyboard::input::KeyInput, mouse_handler::MouseButton},
    rendering::screenshot::{Screenshot, ScreenshotRegion},
    semantics::{AutomationNode, AutomationSnapshot, AutomationValue},
};

use super::AutomationSelector;

/// A recordable UI operation understood by [`UiAutomation`](super::UiAutomation).
///
/// Pointer coordinates are logical UI points. Resize dimensions and screenshot
/// regions are physical backing pixels. The explicitly named logical variants
/// convert layout points using the current window scale on the UI thread.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum UiAction {
    MoveMouse {
        position: (f32, f32),
    },
    MouseDown {
        button: MouseButton,
    },
    MouseUp {
        button: MouseButton,
    },
    /// Move and press at one logical position without native pointer events interleaving.
    MouseDownAt {
        position: (f32, f32),
        button: MouseButton,
    },
    /// Move and release at one logical position without native pointer events interleaving.
    MouseUpAt {
        position: (f32, f32),
        button: MouseButton,
    },
    /// Move, press, and release as one UI-thread transaction.
    Click {
        position: (f32, f32),
        button: MouseButton,
    },
    /// Move, press, interpolate, and release as one UI-thread transaction.
    Drag {
        from: (f32, f32),
        to: (f32, f32),
        steps: usize,
    },
    Scroll {
        delta_x: f32,
        delta_y: f32,
    },
    ModifiersChanged(ModifiersState),
    Key(KeyInput),
    /// Deliver a matching key press and release without another action interleaving.
    PressKey {
        logical_key: Key,
    },
    /// Deliver one text press/release pair without another action interleaving.
    TypeText {
        text: String,
    },
    Ime(Ime),
    /// Invoke the currently routed command without synthesizing a platform key chord.
    InvokeCommand {
        id: CommandId,
    },
    /// Resize using logical layout points at the current window scale.
    ResizeLogical {
        width: u32,
        height: u32,
    },
    /// Capture a logical region; conversion happens atomically on the UI thread.
    ScreenshotLogical {
        region: ScreenshotRegion,
    },
    Resize {
        width: u32,
        height: u32,
    },
    /// Resize one native edge while preserving the opposite edge's screen position.
    ResizeFromEdge {
        edge: ResizeEdge,
        /// Target client height for top/bottom, or width for left/right.
        extent: u32,
    },
    Screenshot {
        region: ScreenshotRegion,
    },
    /// Capture the complete current physical render target.
    ScreenshotFull,
    /// Release synthetic presses and modifiers without producing clicks or activations.
    ResetInput,
    /// Render one frame immediately and complete after it is presented.
    RenderFrame,
    /// Capture the current semantic hierarchy and control state.
    SnapshotSemantics,
    /// Click the current center of the uniquely matched semantic element.
    ClickElement {
        selector: AutomationSelector,
    },
    /// Move programmatic focus to the matched element with an explicit keyboard affordance.
    FocusElement {
        selector: AutomationSelector,
        focus_visible: bool,
    },
    /// Move the pointer to the current center of the uniquely matched element.
    HoverElement {
        selector: AutomationSelector,
    },
    /// Scroll standard ancestor scroll containers until the element center reaches its viewport.
    ScrollElementIntoView {
        selector: AutomationSelector,
    },
    /// Ask a virtualized collection to materialize its logical item at `index`.
    ScrollElementToIndex {
        selector: AutomationSelector,
        index: usize,
    },
    /// Drag from the current element center to one logical window coordinate.
    DragElement {
        selector: AutomationSelector,
        to: (f32, f32),
        steps: usize,
    },
    /// Focus one semantic element and deliver text without another action interleaving.
    TypeTextElement {
        selector: AutomationSelector,
        text: String,
    },
    /// Replace a control value through its semantic setter, without synthesizing key presses.
    SetElementValue {
        selector: AutomationSelector,
        value: AutomationValue,
    },
}

impl UiAction {
    pub(crate) fn validate(&self) -> Result<(), UiAutomationError> {
        match self {
            Self::MoveMouse { position }
            | Self::MouseDownAt { position, .. }
            | Self::MouseUpAt { position, .. }
            | Self::Click { position, .. }
                if !position.0.is_finite() || !position.1.is_finite() =>
            {
                Err(UiAutomationError::InvalidPointerPosition {
                    x: position.0,
                    y: position.1,
                })
            }
            Self::Drag { from, .. } if !from.0.is_finite() || !from.1.is_finite() => {
                Err(UiAutomationError::InvalidPointerPosition {
                    x: from.0,
                    y: from.1,
                })
            }
            Self::Drag { to, .. } if !to.0.is_finite() || !to.1.is_finite() => {
                Err(UiAutomationError::InvalidPointerPosition { x: to.0, y: to.1 })
            }
            Self::Drag { steps: 0, .. } => Err(UiAutomationError::InvalidDragSteps),
            Self::Scroll { delta_x, delta_y } if !delta_x.is_finite() || !delta_y.is_finite() => {
                Err(UiAutomationError::InvalidScrollDelta {
                    x: *delta_x,
                    y: *delta_y,
                })
            }
            Self::Resize { width, height } | Self::ResizeLogical { width, height }
                if *width == 0 || *height == 0 =>
            {
                Err(UiAutomationError::InvalidWindowSize {
                    width: *width,
                    height: *height,
                })
            }
            Self::ResizeFromEdge { edge, extent } if *extent == 0 => {
                Err(UiAutomationError::InvalidResizeExtent {
                    edge: *edge,
                    extent: *extent,
                })
            }
            Self::Screenshot { region } | Self::ScreenshotLogical { region }
                if region.width == 0 || region.height == 0 =>
            {
                Err(UiAutomationError::InvalidScreenshotSize {
                    width: region.width,
                    height: region.height,
                })
            }
            Self::Screenshot { region } | Self::ScreenshotLogical { region }
                if region.checked_end().is_none() =>
            {
                Err(UiAutomationError::InvalidScreenshotRegion { region: *region })
            }
            Self::ClickElement { selector }
            | Self::FocusElement { selector, .. }
            | Self::HoverElement { selector }
            | Self::ScrollElementIntoView { selector }
            | Self::ScrollElementToIndex { selector, .. }
                if !selector.validate() =>
            {
                Err(UiAutomationError::InvalidSelector)
            }
            Self::DragElement { to, .. } if !to.0.is_finite() || !to.1.is_finite() => {
                Err(UiAutomationError::InvalidPointerPosition { x: to.0, y: to.1 })
            }
            Self::DragElement { selector, .. } if !selector.validate() => {
                Err(UiAutomationError::InvalidSelector)
            }
            Self::DragElement { steps: 0, .. } => Err(UiAutomationError::InvalidDragSteps),
            Self::TypeTextElement { selector, .. } if !selector.validate() => {
                Err(UiAutomationError::InvalidSelector)
            }
            Self::SetElementValue { selector, .. } if !selector.validate() => {
                Err(UiAutomationError::InvalidSelector)
            }
            Self::SetElementValue {
                value: AutomationValue::Number(value),
                ..
            } if !value.is_finite() => {
                Err(UiAutomationError::InvalidSemanticNumber { value: *value })
            }
            _ => Ok(()),
        }
    }

    /// Whether applying this action can change the native semantic tree without necessarily
    /// producing a visual invalidation of its own.
    pub(crate) const fn may_change_semantics(&self) -> bool {
        !matches!(
            self,
            Self::ModifiersChanged(_)
                | Self::Resize { .. }
                | Self::ResizeLogical { .. }
                | Self::ScreenshotLogical { .. }
                | Self::ResizeFromEdge { .. }
                | Self::Screenshot { .. }
                | Self::ScreenshotFull
                | Self::RenderFrame
                | Self::SnapshotSemantics
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResizeEdge {
    Top,
    Right,
    Bottom,
    Left,
}

impl ResizeEdge {
    pub(crate) fn requested_size(self, current: (u32, u32), extent: u32) -> (u32, u32) {
        match self {
            Self::Top | Self::Bottom => (current.0, extent),
            Self::Left | Self::Right => (extent, current.1),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum UiActionOutput {
    Applied,
    Resized { width: u32, height: u32 },
    Screenshot(Screenshot),
    Semantics(AutomationSnapshot),
}

#[derive(Clone, Debug, thiserror::Error, PartialEq)]
#[non_exhaustive]
pub enum UiAutomationError {
    #[error("UI event loop is closed")]
    EventLoopClosed,
    #[error("target window was not found")]
    WindowNotFound,
    #[error("target window is closed")]
    WindowClosed,
    #[error("UI action completion channel was dropped")]
    CompletionDropped,
    #[error("pointer position must be finite, got ({x}, {y})")]
    InvalidPointerPosition { x: f32, y: f32 },
    #[error("scroll delta must be finite, got ({x}, {y})")]
    InvalidScrollDelta { x: f32, y: f32 },
    #[error("window size must be non-zero, got {width}x{height}")]
    InvalidWindowSize { width: u32, height: u32 },
    #[error("{edge:?} resize extent must be non-zero, got {extent}")]
    InvalidResizeExtent { edge: ResizeEdge, extent: u32 },
    #[error("screenshot size must be non-zero, got {width}x{height}")]
    InvalidScreenshotSize { width: u32, height: u32 },
    #[error("screenshot region overflows physical pixel coordinates: {region:?}")]
    InvalidScreenshotRegion { region: ScreenshotRegion },
    #[error(
        "screenshot region {region:?} is outside the {surface_width}x{surface_height} render target"
    )]
    ScreenshotOutOfBounds {
        region: ScreenshotRegion,
        surface_width: u32,
        surface_height: u32,
    },
    #[error("drag step count must be greater than zero")]
    InvalidDragSteps,
    #[error("automation selector must contain a nonempty id, role, name, text, or ancestor")]
    InvalidSelector,
    #[error("no visible semantic element matches {selector}")]
    ElementNotFound { selector: AutomationSelector },
    #[error("automation selector {selector} matches {count} visible semantic elements")]
    AmbiguousElement {
        selector: AutomationSelector,
        count: usize,
    },
    #[error("no visible semantic ancestor has automation id '{automation_id}'")]
    AncestorNotFound { automation_id: String },
    #[error("automation ancestor id '{automation_id}' matches {count} visible semantic elements")]
    AmbiguousAncestor { automation_id: String, count: usize },
    #[error("semantic element matching {selector} is not currently clickable")]
    ElementNotClickable { selector: AutomationSelector },
    #[error("semantic element matching {selector} is not currently focusable")]
    ElementNotFocusable { selector: AutomationSelector },
    #[error("semantic element matching {selector} does not expose a writable value")]
    ElementValueReadOnly { selector: AutomationSelector },
    #[error("semantic element matching {selector} redirected or rejected the focus request")]
    ElementDidNotFocus { selector: AutomationSelector },
    #[error("semantic element matching {selector} has no finite positive bounds")]
    ElementHasNoBounds { selector: AutomationSelector },
    #[error(
        "semantic element matching {selector} is occluded or its center is outside its hit shape"
    )]
    ElementNotHit { selector: AutomationSelector },
    #[error("timed out after {timeout:?} waiting for {selector} to become {conditions}")]
    WaitTimeout {
        selector: AutomationSelector,
        conditions: String,
        timeout: Duration,
    },
    #[error("automation wait_for_any requires at least one target")]
    EmptyWaitAnySet,
    #[error("automation wait_for_all requires at least one target")]
    EmptyWaitAllSet,
    #[error("timed out after {timeout:?} waiting for any of: {targets}")]
    WaitAnyTimeout { targets: String, timeout: Duration },
    #[error("timed out after {timeout:?} waiting for all of: {targets}")]
    WaitAllTimeout { targets: String, timeout: Duration },
    #[error("semantic element matching {selector} has no scrollable path into the window")]
    ElementNotScrollable { selector: AutomationSelector },
    #[error("scrolling semantic element matching {selector} did not converge")]
    ScrollDidNotConverge { selector: AutomationSelector },
    #[error("semantic element matching {selector} does not support scrolling by item index")]
    ElementNotIndexScrollable { selector: AutomationSelector },
    #[error(
        "item index {index} is outside semantic element {selector} with {item_count} logical items"
    )]
    ItemIndexOutOfBounds {
        selector: AutomationSelector,
        index: usize,
        item_count: usize,
    },
    #[error("UI did not become idle within {timeout:?}")]
    IdleWaitTimeout { timeout: Duration },
    #[error("semantic numeric value must be finite, got {value}")]
    InvalidSemanticNumber { value: f64 },
    #[error("semantic text matcher must not be empty")]
    EmptySemanticTextMatcher,
    #[error("semantic numeric tolerance must be finite and non-negative, got {tolerance}")]
    InvalidSemanticTolerance { tolerance: f64 },
    #[error("semantic numeric range must have finite ordered bounds, got {min}..={max}")]
    InvalidSemanticRange { min: f64, max: f64 },
    #[error("command '{id}' is not available in the current focus scope")]
    CommandUnavailable { id: CommandId },
    #[error("UI action failed: {0}")]
    ActionFailed(String),
}

impl UiAutomationError {
    pub(super) fn from_event_loop(error: anyhow::Error) -> Self {
        if error.is::<crate::window::native_error::EventLoopClosed>() {
            Self::EventLoopClosed
        } else {
            Self::ActionFailed(format!("{error:#}"))
        }
    }
}

pub(super) fn validate_index_scroll_target(
    node: &AutomationNode,
    selector: &AutomationSelector,
    index: usize,
) -> Result<(), UiAutomationError> {
    let Some(item_count) = node.item_count.filter(|_| node.index_scrollable) else {
        return Err(UiAutomationError::ElementNotIndexScrollable {
            selector: selector.clone(),
        });
    };
    if index >= item_count {
        return Err(UiAutomationError::ItemIndexOutOfBounds {
            selector: selector.clone(),
            index,
            item_count,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantics::{AutomationBounds, AutomationNodeId, SemanticRole};

    #[test]
    fn native_event_loop_wake_failure_is_distinct_from_a_closed_loop() {
        assert_eq!(
            UiAutomationError::from_event_loop(crate::window::native_error::EventLoopClosed.into()),
            UiAutomationError::EventLoopClosed
        );
        let error = UiAutomationError::from_event_loop(anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "native wake rejected",
        )));
        assert!(
            matches!(error, UiAutomationError::ActionFailed(message) if message.contains("native wake rejected"))
        );
    }

    #[test]
    fn actions_reject_values_that_would_corrupt_interaction_state() {
        assert!(
            UiAction::MoveMouse {
                position: (f32::NAN, 2.0)
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::MouseDownAt {
                position: (f32::INFINITY, 2.0),
                button: MouseButton::Left,
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::MouseUpAt {
                position: (2.0, f32::NAN),
                button: MouseButton::Left,
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::Scroll {
                delta_x: 0.0,
                delta_y: f32::INFINITY
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::Resize {
                width: 100,
                height: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::ResizeFromEdge {
                edge: ResizeEdge::Top,
                extent: 0,
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::Screenshot {
                region: ScreenshotRegion::new(0, 0, 0, 10)
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::SetElementValue {
                selector: AutomationSelector::by_id("slider"),
                value: AutomationValue::Number(f64::NAN),
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::ClickElement {
                selector: AutomationSelector::new()
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::DragElement {
                selector: AutomationSelector::by_id("thumb"),
                to: (f32::INFINITY, 20.0),
                steps: 4,
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::DragElement {
                selector: AutomationSelector::by_id("thumb"),
                to: (20.0, 20.0),
                steps: 0,
            }
            .validate()
            .is_err()
        );
        assert!(
            UiAction::Screenshot {
                region: ScreenshotRegion::new(u32::MAX, 0, 2, 1)
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn semantic_invalidation_distinguishes_observation_from_mutation() {
        assert!(
            UiAction::Click {
                position: (1.0, 2.0),
                button: MouseButton::Left,
            }
            .may_change_semantics()
        );
        assert!(
            UiAction::FocusElement {
                selector: AutomationSelector::by_id("field"),
                focus_visible: true,
            }
            .may_change_semantics()
        );
        assert!(!UiAction::ScreenshotFull.may_change_semantics());
        assert!(
            !UiAction::Resize {
                width: 800,
                height: 600,
            }
            .may_change_semantics()
        );
        assert!(!UiAction::SnapshotSemantics.may_change_semantics());
    }

    #[test]
    fn resize_edges_change_only_their_axis() {
        assert_eq!(ResizeEdge::Top.requested_size((800, 600), 420), (800, 420));
        assert_eq!(
            ResizeEdge::Right.requested_size((800, 600), 1024),
            (1024, 600)
        );
    }

    #[test]
    fn index_scroll_requires_a_capable_collection_and_in_bounds_item() {
        let selector = AutomationSelector::by_id("rows");
        let mut node = AutomationNode {
            visible: true,
            url: None,
            id: AutomationNodeId(1),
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
            current_page: None,
            has_popup: None,
            multiselectable: None,
            heading_level: None,
            clips_children: false,
            modal: false,
            automation_id: Some(String::from("rows")),
            role: SemanticRole::List,
            orientation: None,
            name: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 100.0, 100.0),
            focused: false,
            disabled: false,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: Some(10),
            index_scrollable: false,
        };

        assert!(matches!(
            validate_index_scroll_target(&node, &selector, 0),
            Err(UiAutomationError::ElementNotIndexScrollable { .. })
        ));
        node.index_scrollable = true;
        assert!(validate_index_scroll_target(&node, &selector, 9).is_ok());
        assert!(matches!(
            validate_index_scroll_target(&node, &selector, 10),
            Err(UiAutomationError::ItemIndexOutOfBounds {
                index: 10,
                item_count: 10,
                ..
            })
        ));
        node.item_count = None;
        assert!(matches!(
            validate_index_scroll_target(&node, &selector, 0),
            Err(UiAutomationError::ElementNotIndexScrollable { .. })
        ));
    }
}

impl UiAction {
    pub(crate) fn physical_coordinates(self, scale: f32) -> Result<Self, UiAutomationError> {
        match self {
            Self::ResizeLogical { width, height } => {
                let (width, height) =
                    crate::window::surface_sizes::physical_extent((width, height), scale)
                        .ok_or_else(|| {
                            UiAutomationError::ActionFailed(
                                "logical resize has invalid physical extent".into(),
                            )
                        })?;
                Ok(Self::Resize { width, height })
            }
            Self::ScreenshotLogical { region } => {
                let convert = |n: u32| {
                    let p = (n as f64 * scale as f64).round();
                    (p >= 0. && p <= u32::MAX as f64).then_some(p as u32)
                };
                let converted = (|| {
                    if !scale.is_finite() || scale <= 0. {
                        return None;
                    }
                    let (right, bottom) = region.checked_end()?;
                    let (x, y) = (convert(region.x)?, convert(region.y)?);
                    let result = ScreenshotRegion::new(
                        x,
                        y,
                        convert(right)?.checked_sub(x)?,
                        convert(bottom)?.checked_sub(y)?,
                    );
                    (result.width > 0 && result.height > 0).then_some(result)
                })()
                .ok_or(UiAutomationError::InvalidScreenshotRegion { region })?;
                Ok(Self::Screenshot { region: converted })
            }
            other => Ok(other),
        }
    }
}
#[cfg(test)]
mod logical_coordinate_tests {
    #[test]
    fn logical_actions_reject_invalid_regions_before_dispatch() {
        for action in [
            UiAction::ResizeLogical {
                width: 0,
                height: 10,
            },
            UiAction::ScreenshotLogical {
                region: ScreenshotRegion::new(0, 0, 0, 1),
            },
            UiAction::ScreenshotLogical {
                region: ScreenshotRegion::new(u32::MAX, 0, 1, 1),
            },
        ] {
            assert!(action.validate().is_err());
        }
    }

    use super::*;
    #[test]
    fn logical_actions_convert_on_the_window_thread_and_physical_actions_stay_exact() {
        assert_eq!(
            UiAction::ResizeLogical {
                width: 632,
                height: 1024
            }
            .physical_coordinates(2.)
            .unwrap(),
            UiAction::Resize {
                width: 1264,
                height: 2048
            }
        );
        assert_eq!(
            UiAction::ScreenshotLogical {
                region: ScreenshotRegion::new(3, 1, 17, 3)
            }
            .physical_coordinates(1.5)
            .unwrap(),
            UiAction::Screenshot {
                region: ScreenshotRegion::new(5, 2, 25, 4)
            }
        );
        assert_eq!(
            UiAction::Resize {
                width: 17,
                height: 3
            }
            .physical_coordinates(2.)
            .unwrap(),
            UiAction::Resize {
                width: 17,
                height: 3
            }
        );
        assert!(
            UiAction::ResizeLogical {
                width: u32::MAX,
                height: 1
            }
            .physical_coordinates(2.)
            .is_err()
        );
        assert!(
            UiAction::ScreenshotLogical {
                region: ScreenshotRegion::new(u32::MAX, 0, 2, 1)
            }
            .physical_coordinates(2.)
            .is_err()
        );
    }
}
