use super::{DevtoolsComputedStyle, DevtoolsStyleSnapshot};
use crate::{ids::ElementId, window::platform_window::PlatformWindowId};
use std::fmt;

/// Source declaration captured by the widget/component macro.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DevtoolsSource {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

/// A stable snapshot of the element currently hovered or selected.
#[derive(Clone, Debug, PartialEq)]
pub struct DevtoolsSelection {
    pub window_id: PlatformWindowId,
    pub element_id: ElementId,
    /// Stable position within the component/widget trace entries that share this layout element.
    pub trace_ordinal: usize,
    pub widget: String,
    pub component_path: String,
    pub source: DevtoolsSource,
    /// World-space x, y, width, and height in logical pixels.
    pub bounds: [f32; 4],
    pub computed: DevtoolsComputedStyle,
    pub style: DevtoolsStyleSnapshot,
}

impl DevtoolsSelection {
    /// Stable element identity independent of its current component path or layout geometry.
    pub fn element_key(&self) -> DevtoolsElementKey {
        DevtoolsElementKey {
            window_id: self.window_id,
            element_id: self.element_id,
        }
    }

    /// Stable identity of one row in the widget trace.
    ///
    /// A component and its concrete root intentionally share one layout [`ElementId`], so tree
    /// identity also includes their stable order within that element's trace entries.
    pub fn trace_key(&self) -> DevtoolsTraceKey {
        DevtoolsTraceKey {
            element: self.element_key(),
            trace_ordinal: self.trace_ordinal,
        }
    }

    pub fn is_same_trace(&self, other: &Self) -> bool {
        self.trace_key() == other.trace_key()
    }
}

/// Stable identity shared by tree expansion, highlighting, and inspected-element selection.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DevtoolsElementKey {
    pub(super) window_id: PlatformWindowId,
    pub(super) element_id: ElementId,
}

/// Stable identity of one component or widget row in the Devtools hierarchy.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DevtoolsTraceKey {
    pub(super) element: DevtoolsElementKey,
    pub(super) trace_ordinal: usize,
}

impl fmt::Display for DevtoolsElementKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}",
            self.window_id.as_u64(),
            self.element_id.as_u64()
        )
    }
}

impl fmt::Display for DevtoolsTraceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}@{}", self.element, self.trace_ordinal)
    }
}

/// Validation failures returned by live layout editing.
#[derive(Clone, Copy, Debug, thiserror::Error, Eq, PartialEq)]
pub enum DevtoolsOverrideError {
    #[error("select an element before editing its layout")]
    NoSelection,
    #[error("layout override is not a finite value valid for this property")]
    InvalidValue,
    #[error("the selected unit is not supported by this layout property")]
    UnsupportedUnit,
    #[error("the selected option is not supported by this layout property")]
    UnsupportedOption,
    #[error("the selected primitive does not expose this style property")]
    UnsupportedProperty,
}
