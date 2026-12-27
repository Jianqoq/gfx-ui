//! Semantic metadata and immutable automation snapshots.
//!
//! Element metadata stays on the UI thread and may read reactive state directly. Snapshots clone
//! only plain values, making them safe to return through [`crate::automation::UiAutomation`].

mod metadata;
mod source;
mod table;

pub(crate) use metadata::SemanticProperties;
pub use metadata::{AssociatedLabelPolicy, SemanticNodeRef, SemanticsHandle};
pub use source::{
    SemanticBool, SemanticChildren, SemanticCount, SemanticTarget, SemanticTargets, SemanticText,
    SemanticValue,
};
pub(crate) use table::AutomationTables;
pub use table::{
    AutomationTable, AutomationTableCell, SemanticTablePart, SemanticTableSource, TableCellPosition,
};

/// A finite, ordered numeric domain published by value-bearing controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticNumericRange {
    min: f64,
    max: f64,
}

impl SemanticNumericRange {
    /// The normalized domain used by controls whose semantic value is in `0..=1`.
    pub const NORMALIZED: Self = Self { min: 0.0, max: 1.0 };

    pub fn new(min: f64, max: f64) -> Result<Self, InvalidSemanticNumericRange> {
        if min.is_finite() && max.is_finite() && min <= max {
            Ok(Self { min, max })
        } else {
            Err(InvalidSemanticNumericRange { min, max })
        }
    }

    pub const fn min(self) -> f64 {
        self.min
    }

    pub const fn max(self) -> f64 {
        self.max
    }
}

/// Error returned when a semantic numeric range is non-finite or reversed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvalidSemanticNumericRange {
    pub min: f64,
    pub max: f64,
}

impl std::fmt::Display for InvalidSemanticNumericRange {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "semantic numeric range must be finite and ordered, got {}..={}",
            self.min, self.max
        )
    }
}

impl std::error::Error for InvalidSemanticNumericRange {}

/// The user-facing purpose of a semantic element.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum SemanticRole {
    #[default]
    Generic,
    /// A semantic group that remains exposed even without a name or action.
    Group,
    /// A composite toolbar; roving focus and activation remain explicit interaction policies.
    Toolbar,
    /// A named navigation landmark, such as pagination or breadcrumbs.
    Navigation,
    /// A named document region, such as an expanded disclosure panel.
    Region,
    /// A paragraph container; it does not imply editing, activation, or a focus target.
    Paragraph,
    /// A hyperlink; focus and activation remain explicit native interaction policies.
    Link,
    /// A noninteractive image; its alternative name and decorative exclusion are independent.
    Image,
    /// A document or dialog heading; an explicit positive level is optional.
    Heading,
    Button,
    Checkbox,
    RadioButton,
    RadioGroup,
    Switch,
    Slider,
    Splitter,
    /// A static visual separator without an adjustable value.
    Separator,
    TabList,
    Tab,
    /// The content controlled by a tab; focus and labelled-by remain independent policies.
    TabPanel,
    Tree,
    TreeItem,
    ComboBox,
    EditableComboBox,
    TextField,
    ProgressBar,
    /// An ordered stream of updates; polite and non-atomic, without implicit input actions.
    Log,
    /// A non-interrupting live status message, such as a loading indicator.
    Status,
    /// An urgent live message. It does not imply a modal dialog or focus movement.
    Alert,
    /// An interrupting dialog. Focus, modality and actions remain explicit native policies.
    AlertDialog,
    Dialog,
    /// A menu bar whose trigger focus and menu coordination are authored separately.
    MenuBar,
    Menu,
    MenuItem,
    MenuItemCheckbox,
    MenuItemRadio,
    /// The logical option popup owned by a native-style single select.
    MenuListPopup,
    /// One option in a native-style single-select popup.
    MenuListOption,
    ListBox,
    ListBoxOption,
    Label,
    List,
    ListItem,
    /// A document data table, without the keyboard interaction contract of Grid.
    Table,
    /// A table header, body or footer grouping its rows.
    RowGroup,
    /// A static document-table cell; input capabilities remain independently authored.
    Cell,
    /// The caption of a document table or another captioned visual.
    Caption,
    Grid,
    Row,
    RowHeader,
    ColumnHeader,
    GridCell,
}

/// Kind of popup controlled by a trigger, independently of expansion and invocation policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticPopup {
    Menu,
    ListBox,
    Tree,
    Grid,
    Dialog,
}

/// Visual axis exposed by directional semantic controls such as splitters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticOrientation {
    Horizontal,
    Vertical,
}

/// A semantic value captured in an automation snapshot.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AutomationValue {
    Text(String),
    Number(f64),
}

impl From<String> for AutomationValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for AutomationValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<f64> for AutomationValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

macro_rules! numeric_automation_value {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl From<$ty> for AutomationValue {
                fn from(value: $ty) -> Self {
                    Self::Number(value as f64)
                }
            }
        )+
    };
}

numeric_automation_value!(f32, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

/// Axis-aligned logical bounds relative to the window client area.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutomationBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl AutomationBounds {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(self) -> Option<(f32, f32)> {
        if !(self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0)
        {
            return None;
        }
        let center = (self.x + self.width * 0.5, self.y + self.height * 0.5);
        (center.0.is_finite() && center.1.is_finite()).then_some(center)
    }
}

/// Opaque identity valid for the lifetime of the element in one window.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AutomationNodeId(pub(crate) u64);

impl AutomationNodeId {
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

pub(crate) fn protected_value(value: AutomationValue, protected: bool) -> AutomationValue {
    match value {
        AutomationValue::Text(text) if protected => {
            AutomationValue::Text("•".repeat(text.encode_utf16().count()))
        }
        value => value,
    }
}

/// One immutable node returned by an automation snapshot.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AutomationNode {
    pub id: AutomationNodeId,
    pub parent: Option<AutomationNodeId>,
    pub children: Vec<AutomationNodeId>,
    /// The currently navigated descendant while DOM focus remains on this composite control.
    pub active_descendant: Option<AutomationNodeId>,
    /// Ordered, unique elements controlled by this node in the published accessibility domain.
    pub controls: Vec<AutomationNodeId>,
    /// Ordered, unique semantic labels in the current accessibility domain.
    pub labelled_by: Vec<AutomationNodeId>,
    /// Ordered, unique semantic descriptions in the current accessibility domain.
    pub described_by: Vec<AutomationNodeId>,
    /// A currently exposed validation error element, independent of invalid state.
    pub error_message: Option<AutomationNodeId>,
    /// Popup kind declared by this control; it does not imply an available expansion action.
    pub has_popup: Option<SemanticPopup>,
    /// Whether the container permits multiple independently selected descendants.
    pub multiselectable: Option<bool>,
    pub read_only: Option<bool>,
    /// Whether the control requires a value; absence remains distinct from explicit false.
    pub required: Option<bool>,
    pub multiline: Option<bool>,
    /// Whether this text field conceals its value and uses native password semantics.
    pub protected: Option<bool>,
    /// Whether this item denotes the current page; independent of selection or focus.
    pub current_page: Option<bool>,
    /// Whether descendants are clipped to this node's visual and hit-test viewport.
    pub clips_children: bool,
    /// Whether this node owns the active modal interaction and accessibility domain.
    pub modal: bool,
    pub automation_id: Option<String>,
    pub role: SemanticRole,
    /// Localized role text used by native assistive technology.
    pub role_description: Option<String>,
    pub heading_level: Option<usize>,
    /// Explicit visual orientation; absent for controls without a directional semantic contract.
    pub orientation: Option<SemanticOrientation>,
    pub name: Option<String>,
    /// Application-provided destination, separate from the accessible name and control value.
    pub url: Option<String>,
    pub value: Option<AutomationValue>,
    /// The authored editing hint, independent of the current name and value.
    pub placeholder: Option<String>,
    /// Optional readable text for a numeric value; the raw value and setter remain numeric.
    pub value_text: Option<String>,
    /// Explicit numeric domain for `value`; absent when the component did not publish one.
    pub numeric_range: Option<SemanticNumericRange>,
    /// Whether the current enabled control accepts semantic SetValue requests.
    pub value_settable: bool,
    pub bounds: AutomationBounds,
    /// Presentation visibility, independent of logical semantic ownership and nonzero bounds.
    /// Explicitly owned logical rows can remain in the snapshot while visually hidden.
    pub visible: bool,
    pub focused: bool,
    pub disabled: bool,
    pub focusable: bool,
    /// Whether a native semantic invoke action has an actual click or activation callback.
    pub invokable: bool,
    /// Whether pointer automation may press this element at its bounds.
    pub clickable: bool,
    pub checked: Option<bool>,
    /// Pressed state of a toggle button; absent on ordinary push buttons.
    pub pressed: Option<bool>,
    /// A mixed checkbox state, independent of the underlying checked value.
    pub indeterminate: Option<bool>,
    /// Whether user input currently fails validation.
    pub invalid: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    /// Whether native automation may request a change to `expanded`.
    pub expandable: bool,
    /// Total logical children, including virtualized items absent from `children`.
    pub item_count: Option<usize>,
    /// Whether automation may request materialization by logical item index.
    pub index_scrollable: bool,
}

#[cfg(test)]
impl AutomationNode {
    /// Visible leaf with no actions or relationships. Tests specify the capabilities they use.
    pub(crate) fn for_test(id: AutomationNodeId, role: SemanticRole) -> Self {
        Self {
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
            current_page: None,
            has_popup: None,
            multiselectable: None,
            heading_level: None,
            clips_children: false,
            modal: false,
            automation_id: None,
            role,
            orientation: None,
            name: None,
            protected: None,
            role_description: None,
            placeholder: None,
            value_text: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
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
            item_count: None,
            index_scrollable: false,
        }
    }
}

/// Sparse name provenance used when publishing the semantic tree to the platform.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SemanticNameSources {
    pub(crate) from_contents: rustc_hash::FxHashSet<AutomationNodeId>,
    pub(crate) label_content_exclusions: rustc_hash::FxHashSet<AutomationNodeId>,
    pub(crate) related_text: SemanticRelatedText,
}

/// Text-only reference data. Hidden targets never become public node or relation identities.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SemanticRelatedText {
    pub(crate) hidden: rustc_hash::FxHashMap<AutomationNodeId, String>,
    pub(crate) labels: rustc_hash::FxHashMap<AutomationNodeId, Vec<AutomationNodeId>>,
    pub(crate) descriptions: rustc_hash::FxHashMap<AutomationNodeId, Vec<AutomationNodeId>>,
}

/// A coherent semantic view of one rendered window.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AutomationSnapshot {
    /// True when this snapshot left no redraw or animation work queued for the next frame.
    pub idle: bool,
    pub roots: Vec<AutomationNodeId>,
    pub nodes: Vec<AutomationNode>,
    pub(crate) name_sources: SemanticNameSources,
    pub(crate) tables: Option<std::sync::Arc<AutomationTables>>,
}

impl AutomationSnapshot {
    /// Return the published coordinates and header relationships for this table or grid.
    pub fn table(&self, id: AutomationNodeId) -> Option<&AutomationTable> {
        self.tables.as_ref()?.tables.get(&id)
    }

    /// Return the owning table identity and this cell's logical position.
    pub fn table_cell(
        &self,
        id: AutomationNodeId,
    ) -> Option<(AutomationNodeId, &AutomationTableCell)> {
        self.tables.as_ref()?.cell(id)
    }

    /// Return a declared, valid row index in the owning table.
    pub fn table_row_index(&self, id: AutomationNodeId) -> Option<usize> {
        self.tables.as_ref()?.rows.get(&id).copied()
    }

    pub fn node(&self, id: AutomationNodeId) -> Option<&AutomationNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn nodes_by_automation_id<'a>(
        &'a self,
        automation_id: &'a str,
    ) -> impl Iterator<Item = &'a AutomationNode> + 'a {
        self.nodes
            .iter()
            .filter(move |node| node.automation_id.as_deref() == Some(automation_id))
    }

    /// Return a node only when the automation id identifies exactly one element.
    pub fn unique_node_by_automation_id<'a>(
        &'a self,
        automation_id: &'a str,
    ) -> Option<&'a AutomationNode> {
        let mut matches = self.nodes_by_automation_id(automation_id);
        let node = matches.next()?;
        matches.next().is_none().then_some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::{AutomationBounds, SemanticNumericRange};

    #[test]
    fn automation_bounds_reject_non_actionable_geometry() {
        assert_eq!(
            AutomationBounds::new(10.0, 20.0, 30.0, 40.0).center(),
            Some((25.0, 40.0))
        );
        assert_eq!(AutomationBounds::new(0.0, 0.0, 0.0, 10.0).center(), None);
        assert_eq!(
            AutomationBounds::new(f32::NAN, 0.0, 10.0, 10.0).center(),
            None
        );
        assert_eq!(
            AutomationBounds::new(f32::MAX, 0.0, f32::MAX, 10.0).center(),
            None
        );
    }

    #[test]
    fn semantic_numeric_ranges_reject_invalid_domains() {
        let range = SemanticNumericRange::new(-10.0, 25.0).unwrap();
        assert_eq!((range.min(), range.max()), (-10.0, 25.0));
        assert!(SemanticNumericRange::new(2.0, 1.0).is_err());
        assert!(SemanticNumericRange::new(f64::NAN, 1.0).is_err());
        assert!(SemanticNumericRange::new(0.0, f64::INFINITY).is_err());
    }
}
