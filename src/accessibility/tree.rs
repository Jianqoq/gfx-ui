mod related_text;
use crate::window::surface_sizes::SurfaceSizes;
use accesskit::{
    Action, Node, NodeId, Orientation, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use rustc_hash::FxHashMap;

use crate::semantics::{
    AutomationBounds, AutomationNode, AutomationNodeId, AutomationSnapshot, AutomationValue,
    SemanticOrientation, SemanticPopup, SemanticRole,
};

// Taffy's slotmap-backed IDs never issue the reserved u32::MAX slot index, so this value cannot
// collide with a live ElementId and remains stable for the synthetic native window root.
const ROOT_ID: NodeId = NodeId(u64::MAX);

/// Last tree published to a native accessibility adapter.
///
/// The full tree services lazy adapter activation. Subsequent updates contain only changed nodes;
/// removing a subtree is represented by its changed parent's child list, as required by AccessKit.
#[derive(Default)]
pub(crate) struct AccessibilityTree {
    published: Option<PublishedTree>,
}

// Nodes, traversal order and focus belong to one publication. Keeping them together makes an
// absent initial snapshot explicit without inventing focus for a partially installed tree.
struct PublishedTree {
    nodes: FxHashMap<NodeId, Node>,
    order: Vec<NodeId>,
    focus: NodeId,
}

impl AccessibilityTree {
    pub(crate) fn update(
        &mut self,
        snapshot: &AutomationSnapshot,
        title: &str,
        sizes: SurfaceSizes,
    ) -> TreeUpdate {
        let published = build_tree(snapshot, title, sizes);
        let changed = published
            .order
            .iter()
            .filter_map(|id| {
                let node = &published.nodes[id];
                let previous = self.published.as_ref().and_then(|tree| tree.nodes.get(id));
                (previous != Some(node)).then(|| (*id, node.clone()))
            })
            .collect();
        let incremental = TreeUpdate {
            nodes: changed,
            tree: self.published.is_none().then(tree_data),
            tree_id: TreeId::ROOT,
            focus: published.focus,
        };
        self.published = Some(published);
        incremental
    }

    pub(crate) fn full_update(&self) -> Option<TreeUpdate> {
        self.published.as_ref().map(|published| TreeUpdate {
            nodes: published
                .order
                .iter()
                .map(|id| (*id, published.nodes[id].clone()))
                .collect(),
            tree: Some(tree_data()),
            tree_id: TreeId::ROOT,
            focus: published.focus,
        })
    }
}

fn tree_data() -> TreeInfo {
    let mut tree = TreeInfo::new(ROOT_ID);
    tree.toolkit_name = Some("gfx_ui".into());
    tree
}

fn build_tree(snapshot: &AutomationSnapshot, title: &str, sizes: SurfaceSizes) -> PublishedTree {
    // Native publication and layout consume the same checked dimensions and DPR.
    let scale = f64::from(sizes.scale_factor());
    let physical_size = sizes.physical();
    let mut nodes = FxHashMap::default();
    let mut order = Vec::with_capacity(snapshot.nodes.len() + 1);
    let mut root = Node::new(Role::Window);
    root.set_label(title);
    root.set_bounds(Rect {
        x0: 0.0,
        y0: 0.0,
        x1: physical_size.0 as f64,
        y1: physical_size.1 as f64,
    });
    root.set_children(
        snapshot
            .roots
            .iter()
            .map(|id| node_id(*id))
            .collect::<Vec<_>>(),
    );
    nodes.insert(ROOT_ID, root);
    order.push(ROOT_ID);

    let mut focus = ROOT_ID;
    let mut active_targets = Vec::new();
    for semantic in &snapshot.nodes {
        let id = node_id(semantic.id);
        debug_assert_ne!(
            id, ROOT_ID,
            "semantic IDs must not use the reserved root ID"
        );
        if semantic.focused && semantic.visible {
            focus = id;
        }
        let mut node = convert_node(semantic, scale);
        if let Some(table) = snapshot.table(semantic.id) {
            node.set_row_count(table.row_count());
            node.set_column_count(table.column_count());
        }
        if let Some(row) = snapshot.table_row_index(semantic.id) {
            node.set_row_index(row);
        }
        if let Some((_, cell)) = snapshot.table_cell(semantic.id) {
            node.set_row_index(cell.position.row);
            node.set_column_index(cell.position.column);
            node.set_row_span(cell.position.row_span);
            node.set_column_span(cell.position.column_span);
        }
        if let Some(target) = node.active_descendant() {
            active_targets.push((id, target));
        }
        nodes.insert(id, node);
        order.push(id);
    }
    // Logical descendants can outlive popup presentation. Native focus must never resolve to
    // their hidden providers; retain the complete relation only in the shared logical snapshot.
    for (id, target) in active_targets {
        if !nodes.get(&target).is_some_and(|node| !node.is_hidden()) {
            nodes.get_mut(&id).unwrap().clear_active_descendant();
        }
    }
    related_text::project(&mut nodes, &order, &snapshot.name_sources);
    PublishedTree {
        nodes,
        order,
        focus,
    }
}

fn convert_node(semantic: &AutomationNode, scale: f64) -> Node {
    let mut node = Node::new(role(semantic));
    if let Some(description) = &semantic.role_description {
        node.set_role_description(description.as_str());
    }
    // A projected editor can publish its value without exposing native text runs.
    // AccessKit's emptiness check only looks at runs, so honor the actual value here.
    if let Some(placeholder) = &semantic.placeholder
        && semantic
            .value
            .as_ref()
            .is_none_or(|value| matches!(value, AutomationValue::Text(text) if text.is_empty()))
    {
        node.set_placeholder(placeholder.as_str());
    }
    // Logical ownership does not make an unpainted popup an on-screen native control.
    // Keep its identity in the shared snapshot/tree, while the provider filters hidden UI.
    if !semantic.visible {
        node.set_hidden();
    }
    if semantic.role == SemanticRole::Heading
        && let Some(level) = semantic.heading_level
    {
        node.set_level(level);
    }
    // Preserve role-specific live semantics: a transcript must not re-announce its
    // whole history as an atomic status message when one child is appended.
    match semantic.role {
        SemanticRole::Log => node.set_live(accesskit::Live::Polite),
        SemanticRole::Status => {
            node.set_live(accesskit::Live::Polite);
            node.set_live_atomic();
        }
        SemanticRole::Alert => {
            node.set_live(accesskit::Live::Assertive);
            node.set_live_atomic();
        }
        _ => {}
    }
    node.set_children(
        semantic
            .children
            .iter()
            .map(|id| node_id(*id))
            .collect::<Vec<_>>(),
    );
    if let Some(active_descendant) = semantic.active_descendant {
        node.set_active_descendant(node_id(active_descendant));
    }
    node.set_controls(
        semantic
            .controls
            .iter()
            .copied()
            .map(node_id)
            .collect::<Vec<_>>(),
    );
    node.set_labelled_by(
        semantic
            .labelled_by
            .iter()
            .copied()
            .map(node_id)
            .collect::<Vec<_>>(),
    );
    node.set_described_by(
        semantic
            .described_by
            .iter()
            .copied()
            .map(node_id)
            .collect::<Vec<_>>(),
    );
    if let Some(error) = semantic.error_message {
        node.set_error_message(node_id(error));
    }
    if let Some(kind) = semantic.has_popup {
        node.set_has_popup(match kind {
            SemanticPopup::Menu => accesskit::HasPopup::Menu,
            SemanticPopup::ListBox => accesskit::HasPopup::Listbox,
            SemanticPopup::Tree => accesskit::HasPopup::Tree,
            SemanticPopup::Grid => accesskit::HasPopup::Grid,
            SemanticPopup::Dialog => accesskit::HasPopup::Dialog,
        });
    }
    if semantic.multiselectable == Some(true) {
        node.set_multiselectable();
    }
    if semantic.current_page == Some(true) {
        node.set_aria_current(accesskit::AriaCurrent::Page);
    }
    if semantic.required == Some(true) {
        node.set_required();
    }
    if semantic.read_only == Some(true) {
        node.set_read_only();
    }
    if semantic.clips_children {
        node.set_clips_children();
    }
    if semantic.modal {
        node.set_modal();
    }
    if let Some(id) = &semantic.automation_id {
        node.set_author_id(id.as_str());
    }
    if let Some(name) = &semantic.name {
        if semantic.role == SemanticRole::Label {
            node.set_value(name.as_str());
        } else {
            node.set_label(name.as_str());
        }
    }
    if let Some(url) = &semantic.url {
        node.set_url(url.as_str());
    }
    if let Some(orientation) = semantic.orientation {
        node.set_orientation(match orientation {
            SemanticOrientation::Horizontal => Orientation::Horizontal,
            SemanticOrientation::Vertical => Orientation::Vertical,
        });
    }
    match &semantic.value {
        Some(AutomationValue::Text(value)) => {
            // Also guard manually authored snapshots; already-masked values preserve length.
            let value = crate::semantics::protected_value(
                AutomationValue::Text(value.clone()),
                semantic.protected == Some(true),
            );
            if let AutomationValue::Text(value) = value {
                node.set_value(value);
            }
        }
        Some(AutomationValue::Number(value)) if value.is_finite() => {
            node.set_numeric_value(*value);
            // Keep the numeric channel for range actions while exposing the authored spoken
            // value independently (for example a formatted unit or an endpoint description).
            if let Some(text) = &semantic.value_text {
                node.set_value(text.as_str());
            }
            if let Some(range) = semantic.numeric_range {
                node.set_min_numeric_value(range.min());
                node.set_max_numeric_value(range.max());
            }
        }
        _ if semantic.role == SemanticRole::ProgressBar => {
            // An indeterminate progress bar has no numeric value or range provider. Its
            // authored status still belongs to the independent, read-only string channel.
            if let Some(text) = &semantic.value_text {
                node.set_value(text.as_str());
                node.set_read_only();
            }
        }
        _ => {}
    }
    if let Some(bounds) = physical_bounds(semantic.bounds, scale) {
        node.set_bounds(bounds);
    }
    if semantic.disabled {
        node.set_disabled();
    }
    if semantic.focusable {
        node.add_action(Action::Focus);
    }
    if semantic.invokable {
        node.add_action(Action::Click);
    }
    if let Some(pressed) = semantic
        .pressed
        .filter(|_| semantic.role == SemanticRole::Button)
    {
        node.set_toggled(Toggled::from(pressed));
    } else if semantic.indeterminate == Some(true) {
        node.set_toggled(Toggled::Mixed);
    } else if let Some(checked) = semantic.checked {
        node.set_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        });
    }
    if semantic.invalid == Some(true) {
        node.set_invalid(accesskit::Invalid::True);
    }
    if let Some(selected) = semantic.selected {
        node.set_selected(selected);
    }
    if let Some(expanded) = semantic.expanded {
        node.set_expanded(expanded);
        if semantic.expandable {
            node.add_action(if expanded {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
    }
    if let Some(count) = semantic.item_count {
        if matches!(semantic.role, SemanticRole::Table | SemanticRole::Grid) {
            // Table/Grid counts describe rows. `size_of_set` is a list contract and gives
            // native table providers the wrong structural metadata.
            node.set_row_count(count);
        } else {
            node.set_size_of_set(count);
        }
    }
    if semantic.value_settable {
        node.add_action(Action::SetValue);
    } else if semantic.value.is_some() {
        node.set_read_only();
    }
    node
}

fn physical_bounds(bounds: AutomationBounds, scale: f64) -> Option<Rect> {
    let x0 = bounds.x as f64 * scale;
    let y0 = bounds.y as f64 * scale;
    let x1 = (bounds.x + bounds.width) as f64 * scale;
    let y1 = (bounds.y + bounds.height) as f64 * scale;
    (x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite() && x1 >= x0 && y1 >= y0)
        .then_some(Rect { x0, y0, x1, y1 })
}

fn node_id(id: AutomationNodeId) -> NodeId {
    NodeId(id.as_u64())
}

fn role(node: &AutomationNode) -> Role {
    match node.role {
        SemanticRole::Generic
            if node.invokable
                || node.automation_id.is_some()
                || node.name.is_some()
                || node.url.is_some()
                || node.value.is_some() =>
        {
            // GenericContainer is filtered from native trees. Explicitly named/identified groups
            // and anonymous invokable nodes must remain addressable, while anonymous structural
            // nodes can still be flattened. This preserves the declared generic semantic role
            // instead of guessing that every legacy click handler represents a button.
            Role::Group
        }
        SemanticRole::Generic => Role::GenericContainer,
        SemanticRole::Group => Role::Group,
        SemanticRole::Toolbar => Role::Toolbar,
        SemanticRole::Navigation => Role::Navigation,
        SemanticRole::Region => Role::Region,
        SemanticRole::Paragraph => Role::Paragraph,
        SemanticRole::Link => Role::Link,
        SemanticRole::Image => Role::Image,
        SemanticRole::Button => Role::Button,
        SemanticRole::Checkbox => Role::CheckBox,
        SemanticRole::RadioButton => Role::RadioButton,
        SemanticRole::RadioGroup => Role::RadioGroup,
        SemanticRole::Switch => Role::Switch,
        SemanticRole::Slider => Role::Slider,
        SemanticRole::Splitter | SemanticRole::Separator => Role::Splitter,
        SemanticRole::TabList => Role::TabList,
        SemanticRole::Tab => Role::Tab,
        SemanticRole::TabPanel => Role::TabPanel,
        SemanticRole::Tree => Role::Tree,
        SemanticRole::TreeItem => Role::TreeItem,
        SemanticRole::ComboBox => Role::ComboBox,
        SemanticRole::EditableComboBox => Role::EditableComboBox,
        SemanticRole::TextField if node.protected == Some(true) => Role::PasswordInput,
        SemanticRole::TextField if node.multiline == Some(true) => Role::MultilineTextInput,
        SemanticRole::TextField => Role::TextInput,
        SemanticRole::ProgressBar => Role::ProgressIndicator,
        SemanticRole::Log => Role::Log,
        SemanticRole::Status => Role::Status,
        SemanticRole::Alert => Role::Alert,
        SemanticRole::AlertDialog => Role::AlertDialog,
        SemanticRole::Dialog => Role::Dialog,
        SemanticRole::MenuBar => Role::MenuBar,
        SemanticRole::Menu => Role::Menu,
        SemanticRole::MenuItem => Role::MenuItem,
        SemanticRole::MenuItemCheckbox => Role::MenuItemCheckBox,
        SemanticRole::MenuItemRadio => Role::MenuItemRadio,
        SemanticRole::MenuListPopup => Role::MenuListPopup,
        SemanticRole::MenuListOption => Role::MenuListOption,
        SemanticRole::ListBox => Role::ListBox,
        SemanticRole::ListBoxOption => Role::ListBoxOption,
        SemanticRole::Heading => Role::Heading,
        SemanticRole::Label => Role::Label,
        SemanticRole::List => Role::List,
        SemanticRole::ListItem => Role::ListItem,
        SemanticRole::Table => Role::Table,
        SemanticRole::RowGroup => Role::RowGroup,
        SemanticRole::Cell => Role::Cell,
        SemanticRole::Caption => Role::Caption,
        SemanticRole::Grid => Role::Grid,
        SemanticRole::Row => Role::Row,
        SemanticRole::RowHeader => Role::RowHeader,
        SemanticRole::ColumnHeader => Role::ColumnHeader,
        SemanticRole::GridCell => Role::Cell,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod names;
    mod table;

    fn semantic_node(id: u64, role: SemanticRole) -> AutomationNode {
        AutomationNode {
            automation_id: Some(format!("node-{id}")),
            name: Some("Control".into()),
            bounds: AutomationBounds::new(2.0, 3.0, 10.0, 20.0),
            focusable: true,
            invokable: true,
            clickable: true,
            ..AutomationNode::for_test(AutomationNodeId(id), role)
        }
    }

    #[test]
    fn toolbar_preserves_composite_role_and_children_without_inventing_actions() {
        let mut toolbar = semantic_node(40, SemanticRole::Toolbar);
        toolbar.name = Some("Selected values".into());
        toolbar.children = vec![AutomationNodeId(41), AutomationNodeId(42)];
        toolbar.focusable = false;
        toolbar.invokable = false;
        toolbar.clickable = false;
        let native = convert_node(&toolbar, 1.0);
        assert_eq!(native.role(), Role::Toolbar);
        assert_eq!(native.label(), Some("Selected values"));
        assert_eq!(native.children(), &[NodeId(41), NodeId(42)]);
        assert!(!native.supports_action(Action::Focus));
        assert!(!native.supports_action(Action::Click));
        toolbar.focusable = true;
        assert!(convert_node(&toolbar, 1.0).supports_action(Action::Focus));
    }

    #[test]
    fn menu_bar_preserves_orientation_and_menu_items_without_inventing_actions() {
        let mut bar = semantic_node(40, SemanticRole::MenuBar);
        bar.name = Some("Workspace".into());
        bar.orientation = Some(SemanticOrientation::Vertical);
        bar.children = vec![AutomationNodeId(41)];
        bar.focusable = false;
        bar.invokable = false;
        bar.clickable = false;
        let native = convert_node(&bar, 1.0);
        assert_eq!(native.role(), Role::MenuBar);
        assert_eq!(native.label(), Some("Workspace"));
        assert_eq!(native.orientation(), Some(accesskit::Orientation::Vertical));
        assert_eq!(native.children(), &[NodeId(41)]);
        assert!(!native.supports_action(Action::Focus));
        assert!(!native.supports_action(Action::Click));
    }

    #[test]
    fn tab_panels_preserve_their_role_label_relation_and_focus_without_becoming_buttons() {
        let mut panel = semantic_node(33, SemanticRole::TabPanel);
        panel.invokable = false;
        panel.clickable = false;
        panel.labelled_by = vec![AutomationNodeId(32)];
        let node = convert_node(&panel, 1.0);
        assert_eq!(node.role(), Role::TabPanel);
        assert_eq!(node.labelled_by(), &[NodeId(32)]);
        assert!(node.supports_action(Action::Focus));
        assert!(!node.supports_action(Action::Click));
        panel.focusable = false;
        assert!(!convert_node(&panel, 1.0).supports_action(Action::Focus));
    }

    #[test]
    fn alert_dialog_preserves_its_distinct_role_name_and_modal_metadata() {
        let mut semantic = semantic_node(29, SemanticRole::AlertDialog);
        semantic.name = Some("Delete account?".to_owned());
        semantic.modal = true;
        semantic.focusable = false;
        semantic.invokable = false;
        semantic.clickable = false;
        let node = convert_node(&semantic, 1.0);
        assert_eq!(node.role(), Role::AlertDialog);
        assert_eq!(node.label(), Some("Delete account?"));
        assert!(node.is_modal());
        assert!(!node.supports_action(Action::Click));
        semantic.role = SemanticRole::Dialog;
        assert_eq!(convert_node(&semantic, 1.0).role(), Role::Dialog);
        semantic.role = SemanticRole::Alert;
        assert_eq!(convert_node(&semantic, 1.0).role(), Role::Alert);
    }
    #[test]
    fn hyperlinks_publish_addresses_without_overloading_labels_or_control_values() {
        let mut semantic = semantic_node(24, SemanticRole::Link);
        semantic.name = Some("Documentation".into());
        semantic.url = Some("https://example.test/docs#intro".into());
        let link = convert_node(&semantic, 1.0);
        assert_eq!(link.role(), Role::Link);
        assert_eq!(link.label(), Some("Documentation"));
        assert_eq!(link.url(), Some("https://example.test/docs#intro"));
        assert_eq!(link.value(), None);
        assert!(link.supports_action(Action::Click));
        semantic.role = SemanticRole::Generic;
        semantic.name = None;
        semantic.focusable = false;
        semantic.invokable = false;
        let plain = convert_node(&semantic, 1.0);
        assert_eq!(plain.role(), Role::Group);
        assert_eq!(plain.url(), Some("https://example.test/docs#intro"));
        assert!(!plain.supports_action(Action::Click));
        assert!(!plain.supports_action(Action::Focus));
    }

    #[test]
    fn link_address_changes_and_clears_are_incremental_native_updates() {
        let mut semantic = semantic_node(25, SemanticRole::Link);
        semantic.url = Some("#first".into());
        let mut snapshot = AutomationSnapshot {
            roots: vec![semantic.id],
            nodes: vec![semantic],
            ..Default::default()
        };
        let sizes = SurfaceSizes::from_physical((300, 100), 1.0).unwrap();
        let mut tree = AccessibilityTree::default();
        tree.update(&snapshot, "Links", sizes);
        assert!(tree.update(&snapshot, "Links", sizes).nodes.is_empty());
        snapshot.nodes[0].url = Some("../next".into());
        let changed = tree.update(&snapshot, "Links", sizes);
        assert_eq!(changed.nodes.len(), 1);
        assert_eq!(changed.nodes[0].0, NodeId(25));
        assert_eq!(changed.nodes[0].1.url(), Some("../next"));
        snapshot.nodes[0].url = None;
        let cleared = tree.update(&snapshot, "Links", sizes);
        assert_eq!(cleared.nodes.len(), 1);
        assert_eq!(cleared.nodes[0].1.url(), None);
        assert!(tree.update(&snapshot, "Links", sizes).nodes.is_empty());
    }

    #[test]
    fn paragraph_maps_to_native_paragraph_without_control_actions() {
        let mut semantic = semantic_node(23, SemanticRole::Paragraph);
        semantic.focusable = false;
        semantic.invokable = false;
        let paragraph = convert_node(&semantic, 1.0);
        assert_eq!(paragraph.role(), Role::Paragraph);
        assert!(!paragraph.supports_action(Action::Click));
        assert!(!paragraph.supports_action(Action::Focus));
    }

    #[test]
    fn an_empty_published_snapshot_is_distinct_from_no_snapshot() {
        let mut tree = AccessibilityTree::default();
        assert!(tree.full_update().is_none());

        let delta = tree.update(
            &AutomationSnapshot::default(),
            "Empty",
            SurfaceSizes::from_physical((0, 0), 1.0).unwrap(),
        );
        let full = tree.full_update().unwrap();
        assert_eq!(full.focus, ROOT_ID);
        assert_eq!(full.nodes.len(), 1);
        assert_eq!(full.nodes, delta.nodes);
        assert!(delta.tree.is_some());

        let unchanged = tree.update(
            &AutomationSnapshot::default(),
            "Empty",
            SurfaceSizes::from_physical((0, 0), 1.0).unwrap(),
        );
        assert!(unchanged.nodes.is_empty());
        assert!(unchanged.tree.is_none());
        assert_eq!(unchanged.focus, ROOT_ID);
    }

    #[test]
    fn full_update_uses_the_focus_of_the_current_published_tree() {
        let mut control = semantic_node(7, SemanticRole::Button);
        control.focused = true;
        let snapshot = AutomationSnapshot {
            roots: vec![control.id],
            nodes: vec![control],
            ..Default::default()
        };
        let mut tree = AccessibilityTree::default();
        tree.update(
            &snapshot,
            "Focus",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );
        assert_eq!(tree.full_update().unwrap().focus, NodeId(7));

        let removed = tree.update(
            &AutomationSnapshot::default(),
            "Focus",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );
        let full = tree.full_update().unwrap();
        assert_eq!(removed.focus, ROOT_ID);
        assert_eq!(full.focus, ROOT_ID);
        assert_eq!(full.nodes.len(), 1);
        assert!(full.nodes[0].1.children().is_empty());
        assert!(removed.tree.is_none());
    }

    #[test]
    fn converts_semantics_to_physical_accessibility_nodes() {
        let mut button = semantic_node(7, SemanticRole::Button);
        button.focused = true;
        button.clips_children = true;
        button.role_description = Some("custom control".into());
        let snapshot = AutomationSnapshot {
            roots: vec![button.id],
            nodes: vec![button],
            ..Default::default()
        };
        let mut tree = AccessibilityTree::default();
        let delta = tree.update(
            &snapshot,
            "Example",
            SurfaceSizes::from_physical((800, 600), 2.0).unwrap(),
        );
        let full = tree.full_update().unwrap();

        assert_eq!(full.focus, NodeId(7));
        assert_eq!(full.nodes.len(), 2);
        assert_eq!(delta.nodes, full.nodes);
        let button = full.nodes.iter().find(|(id, _)| *id == NodeId(7)).unwrap();
        assert_eq!(button.1.role(), Role::Button);
        assert_eq!(button.1.author_id(), Some("node-7"));
        assert_eq!(button.1.role_description(), Some("custom control"));
        assert_eq!(
            button.1.bounds(),
            Some(Rect {
                x0: 4.0,
                y0: 6.0,
                x1: 24.0,
                y1: 46.0,
            })
        );
        assert!(button.1.supports_action(Action::Focus));
        assert!(button.1.supports_action(Action::Click));
        assert!(button.1.clips_children());
    }

    #[test]
    fn pressed_buttons_keep_button_roles_and_native_toggle_state() {
        let mut button = semantic_node(1, SemanticRole::Button);
        for pressed in [false, true] {
            button.pressed = Some(pressed);
            let node = convert_node(&button, 1.0);
            assert_eq!(node.role(), Role::Button);
            assert_eq!(node.toggled(), Some(Toggled::from(pressed)));
            assert!(node.supports_action(Action::Click));
            assert_eq!(button.checked, None);
        }
        button.pressed = None;
        assert_eq!(convert_node(&button, 1.0).toggled(), None);
    }

    #[test]
    fn mixed_and_invalid_states_reach_native_accessibility() {
        let mut checkbox = semantic_node(1, SemanticRole::Checkbox);
        // Mixed is independent of the underlying checked value, as in native HTML inputs.
        for checked in [false, true] {
            checkbox.checked = Some(checked);
            checkbox.indeterminate = Some(true);
            checkbox.invalid = Some(true);
            let native = convert_node(&checkbox, 1.0);
            assert_eq!(native.toggled(), Some(Toggled::Mixed));
            assert_eq!(native.invalid(), Some(accesskit::Invalid::True));
            checkbox.indeterminate = Some(false);
            checkbox.invalid = Some(false);
            let native = convert_node(&checkbox, 1.0);
            assert_eq!(native.toggled(), Some(Toggled::from(checked)));
            assert_eq!(native.invalid(), None);
        }
        let separator = semantic_node(2, SemanticRole::Separator);
        assert_eq!(convert_node(&separator, 1.0).role(), Role::Splitter);
    }

    #[test]
    fn logs_publish_non_atomic_polite_updates_without_inventing_input_actions() {
        for visible in [true, false] {
            let mut source = semantic_node(30, SemanticRole::Log);
            source.visible = visible;
            source.children = vec![AutomationNodeId(31), AutomationNodeId(32)];
            source.focusable = false;
            source.invokable = false;
            source.clickable = false;
            let native = convert_node(&source, 1.0);
            assert_eq!(native.role(), Role::Log);
            assert_eq!(native.live(), Some(accesskit::Live::Polite));
            assert!(
                !native.is_live_atomic(),
                "A transcript announces additions, not its entire history"
            );
            assert_eq!(
                native.children(),
                &[node_id(AutomationNodeId(31)), node_id(AutomationNodeId(32))]
            );
            assert_eq!(native.is_hidden(), !visible);
            assert!(!native.supports_action(Action::Click));
            assert!(!native.supports_action(Action::Focus));
        }
        let authored = convert_node(&semantic_node(33, SemanticRole::Log), 1.0);
        assert!(authored.supports_action(Action::Click));
        assert!(authored.supports_action(Action::Focus));
    }

    #[test]
    fn status_and_alert_publish_atomic_live_regions_without_implicit_actions() {
        for (semantic, role, live) in [
            (SemanticRole::Status, Role::Status, accesskit::Live::Polite),
            (SemanticRole::Alert, Role::Alert, accesskit::Live::Assertive),
        ] {
            let mut source = semantic_node(20, semantic);
            source.focusable = false;
            source.invokable = false;
            source.clickable = false;
            let native = convert_node(&source, 1.0);
            assert_eq!(native.role(), role);
            assert_eq!(native.live(), Some(live));
            assert!(native.is_live_atomic());
            assert!(!native.supports_action(Action::Click));
            assert!(!native.supports_action(Action::Focus));
        }
        let label = convert_node(&semantic_node(21, SemanticRole::Label), 1.0);
        assert!(!label.is_live_atomic());
    }

    #[test]
    fn modal_dialog_state_reaches_the_native_accessibility_node() {
        let mut dialog = semantic_node(8, SemanticRole::Dialog);
        dialog.modal = true;

        let node = convert_node(&dialog, 1.0);

        assert_eq!(node.role(), Role::Dialog);
        assert!(node.is_modal());
    }

    #[test]
    fn menu_and_combo_roles_keep_their_native_control_semantics() {
        let roles = [
            (SemanticRole::EditableComboBox, Role::EditableComboBox),
            (SemanticRole::MenuItemCheckbox, Role::MenuItemCheckBox),
            (SemanticRole::MenuItemRadio, Role::MenuItemRadio),
            (SemanticRole::ListBox, Role::ListBox),
            (SemanticRole::ListBoxOption, Role::ListBoxOption),
            (SemanticRole::MenuListPopup, Role::MenuListPopup),
            (SemanticRole::MenuListOption, Role::MenuListOption),
        ];

        for (semantic, native) in roles {
            assert_eq!(
                convert_node(&semantic_node(1, semantic), 1.0).role(),
                native
            );
        }
    }

    #[test]
    fn splitter_keeps_its_native_adjustable_control_semantics() {
        let mut splitter = semantic_node(1, SemanticRole::Splitter);
        splitter.orientation = Some(SemanticOrientation::Horizontal);
        let node = convert_node(&splitter, 1.0);

        assert_eq!(node.role(), Role::Splitter);
        // Root-cause regression: omitting orientation made a horizontal separator indistinguishable
        // from a vertical one to native accessibility clients.
        assert_eq!(node.orientation(), Some(Orientation::Horizontal));

        splitter.orientation = Some(SemanticOrientation::Vertical);
        assert_eq!(
            convert_node(&splitter, 1.0).orientation(),
            Some(Orientation::Vertical)
        );
    }

    #[test]
    fn grid_roles_keep_their_native_table_semantics() {
        let roles = [
            (SemanticRole::Grid, Role::Grid),
            (SemanticRole::Row, Role::Row),
            (SemanticRole::RowHeader, Role::RowHeader),
            (SemanticRole::ColumnHeader, Role::ColumnHeader),
            (SemanticRole::GridCell, Role::Cell),
        ];

        for (semantic, native) in roles {
            assert_eq!(
                convert_node(&semantic_node(1, semantic), 1.0).role(),
                native
            );
        }

        let mut grid = semantic_node(1, SemanticRole::Grid);
        grid.item_count = Some(20_000);
        let grid = convert_node(&grid, 1.0);
        assert_eq!(grid.row_count(), Some(20_000));
        assert_eq!(grid.size_of_set(), None);
    }

    #[test]
    fn active_descendant_reaches_the_native_composite_node() {
        let mut combo = semantic_node(1, SemanticRole::EditableComboBox);
        combo.active_descendant = Some(AutomationNodeId(2));

        let node = convert_node(&combo, 1.0);

        assert_eq!(node.active_descendant(), Some(NodeId(2)));
    }

    #[test]
    fn unchanged_tree_produces_an_empty_incremental_update() {
        let node = semantic_node(1, SemanticRole::Checkbox);
        let snapshot = AutomationSnapshot {
            roots: vec![node.id],
            nodes: vec![node],
            ..Default::default()
        };
        let mut tree = AccessibilityTree::default();
        tree.update(
            &snapshot,
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );
        let delta = tree.update(
            &snapshot,
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );

        assert!(delta.nodes.is_empty());
        assert!(delta.tree.is_none());
    }

    #[test]
    fn state_and_child_removal_update_only_changed_nodes() {
        let mut parent = semantic_node(1, SemanticRole::List);
        let child = semantic_node(2, SemanticRole::ListItem);
        parent.children.push(child.id);
        let first = AutomationSnapshot {
            roots: vec![parent.id],
            nodes: vec![parent.clone(), child],
            ..Default::default()
        };
        let mut tree = AccessibilityTree::default();
        tree.update(
            &first,
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );

        parent.children.clear();
        let second = AutomationSnapshot {
            roots: vec![parent.id],
            nodes: vec![parent],
            ..Default::default()
        };
        let delta = tree.update(
            &second,
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );

        assert_eq!(delta.nodes.len(), 1);
        assert_eq!(delta.nodes[0].0, NodeId(1));
        assert!(delta.nodes[0].1.children().is_empty());
    }

    #[test]
    fn values_are_read_only_until_components_expose_semantic_setters() {
        let mut input = semantic_node(3, SemanticRole::TextField);
        input.value = Some(AutomationValue::Text("hello".into()));
        let node = convert_node(&input, 1.0);
        assert_eq!(node.value(), Some("hello"));
        assert!(node.is_read_only());
    }

    #[test]
    fn controls_publish_only_their_explicit_numeric_range() {
        let mut slider = semantic_node(4, SemanticRole::Slider);
        slider.value = Some(AutomationValue::Number(0.4));
        let node_without_range = convert_node(&slider, 1.0);

        assert_eq!(node_without_range.min_numeric_value(), None);
        assert_eq!(node_without_range.max_numeric_value(), None);

        slider.numeric_range =
            Some(crate::semantics::SemanticNumericRange::new(-5.0, 20.0).unwrap());
        let node = convert_node(&slider, 1.0);

        assert_eq!(node.numeric_value(), Some(0.4));
        assert_eq!(node.min_numeric_value(), Some(-5.0));
        assert_eq!(node.max_numeric_value(), Some(20.0));
        assert!(node.is_read_only());
    }

    #[test]
    fn readable_numeric_value_text_keeps_the_raw_value_domain_and_setter() {
        let mut slider = semantic_node(4, SemanticRole::Slider);
        slider.value = Some(AutomationValue::Number(25.));
        slider.value_text = Some("25 start range".into());
        slider.numeric_range = Some(crate::semantics::SemanticNumericRange::new(0., 100.).unwrap());
        slider.value_settable = true;
        let native = convert_node(&slider, 1.);
        assert_eq!(native.value(), Some("25 start range"));
        assert_eq!(native.numeric_value(), Some(25.));
        assert_eq!(native.min_numeric_value(), Some(0.));
        assert_eq!(native.max_numeric_value(), Some(100.));
        assert!(native.supports_action(Action::SetValue));
        assert!(!native.is_read_only());
    }

    #[test]
    fn progress_without_a_numeric_value_keeps_its_authored_readable_value() {
        let mut progress = semantic_node(4, SemanticRole::ProgressBar);
        progress.numeric_range =
            Some(crate::semantics::SemanticNumericRange::new(0., 100.).unwrap());
        progress.value_text = Some("indeterminate progress".into());

        for value in [None, Some(f64::NAN), Some(f64::INFINITY)] {
            progress.value = value.map(AutomationValue::Number);
            let node = convert_node(&progress, 1.0);
            assert_eq!(node.value(), Some("indeterminate progress"));
            assert_eq!(node.numeric_value(), None);
            assert_eq!(node.min_numeric_value(), None);
            assert_eq!(node.max_numeric_value(), None);
            assert!(node.is_read_only());
            assert!(!node.supports_action(Action::SetValue));
        }

        progress.value_text = Some(String::new());
        assert_eq!(convert_node(&progress, 1.0).value(), Some(""));
        progress.value_text = None;
        assert_eq!(convert_node(&progress, 1.0).value(), None);
    }

    #[test]
    fn readable_numeric_value_text_preserves_empty_absent_and_non_numeric_distinctions() {
        let mut control = semantic_node(4, SemanticRole::Slider);
        control.value = Some(AutomationValue::Number(0.));
        control.value_text = Some(String::new());
        let native = convert_node(&control, 1.);
        assert_eq!(native.value(), Some(""));
        assert_eq!(native.numeric_value(), Some(0.));
        assert_eq!(native.min_numeric_value(), None);
        assert!(!native.supports_action(Action::SetValue));

        control.value_text = None;
        assert_eq!(convert_node(&control, 1.).value(), None);
        control.value_text = Some("formatted numeric value".into());
        control.value = Some(AutomationValue::Text("ordinary text value".into()));
        let text = convert_node(&control, 1.);
        assert_eq!(text.value(), Some("ordinary text value"));
        assert_eq!(text.numeric_value(), None);
        for value in [
            None,
            Some(AutomationValue::Number(f64::NAN)),
            Some(AutomationValue::Number(f64::INFINITY)),
        ] {
            control.value = value;
            let invalid = convert_node(&control, 1.);
            assert_eq!(invalid.value(), None);
            assert_eq!(invalid.numeric_value(), None);
        }
    }

    #[test]
    fn readable_numeric_value_text_updates_only_the_changed_native_node() {
        let mut slider = semantic_node(4, SemanticRole::Slider);
        slider.value = Some(AutomationValue::Number(25.));
        slider.value_text = Some("25 start range".into());
        let mut snapshot = AutomationSnapshot {
            roots: vec![slider.id],
            nodes: vec![slider],
            ..Default::default()
        };
        let sizes = SurfaceSizes::from_physical((300, 100), 1.).unwrap();
        let mut tree = AccessibilityTree::default();
        assert_eq!(
            tree.update(&snapshot, "Numeric control", sizes).nodes.len(),
            2
        );
        snapshot.nodes[0].value_text = Some("25 percent".into());
        let update = tree.update(&snapshot, "Numeric control", sizes);
        assert_eq!(update.nodes.len(), 1);
        assert_eq!(update.nodes[0].0, NodeId(4));
        assert_eq!(update.nodes[0].1.value(), Some("25 percent"));
        assert_eq!(update.nodes[0].1.numeric_value(), Some(25.));
        assert!(
            tree.update(&snapshot, "Numeric control", sizes)
                .nodes
                .is_empty()
        );
        snapshot.nodes[0].value_text = None;
        let cleared = tree.update(&snapshot, "Numeric control", sizes);
        assert_eq!(cleared.nodes.len(), 1);
        assert_eq!(cleared.nodes[0].1.value(), None);
        assert_eq!(cleared.nodes[0].1.numeric_value(), Some(25.));
    }

    #[test]
    fn native_actions_require_an_invocation_contract() {
        let mut control = semantic_node(10, SemanticRole::TreeItem);
        control.invokable = false;
        control.expanded = Some(false);
        let pointer_only = convert_node(&control, 1.0);
        assert!(!pointer_only.supports_action(Action::Click));
        assert!(!pointer_only.supports_action(Action::Expand));

        control.invokable = true;
        control.expandable = true;
        let invokable = convert_node(&control, 1.0);
        assert!(invokable.supports_action(Action::Click));
        assert!(invokable.supports_action(Action::Expand));

        control.expandable = false;
        let read_only = convert_node(&control, 1.0);
        assert_eq!(read_only.is_expanded(), Some(false));
        assert!(!read_only.supports_action(Action::Expand));
    }

    #[test]
    fn writable_values_advertise_set_value_without_read_only_state() {
        let mut input = semantic_node(9, SemanticRole::TextField);
        input.value = Some(AutomationValue::Text("old".into()));
        input.value_settable = true;
        let node = convert_node(&input, 1.0);

        assert!(node.supports_action(Action::SetValue));
        assert!(!node.is_read_only());
    }

    #[test]
    fn explicit_generic_groups_survive_native_tree_filtering() {
        let explicit = semantic_node(5, SemanticRole::Generic);
        assert_eq!(convert_node(&explicit, 1.0).role(), Role::Group);

        let mut structural = explicit;
        structural.automation_id = None;
        structural.name = None;
        structural.invokable = false;
        assert_eq!(
            convert_node(&structural, 1.0).role(),
            Role::GenericContainer
        );

        structural.invokable = true;
        let invokable = convert_node(&structural, 1.0);
        assert_eq!(invokable.role(), Role::Group);
        assert!(invokable.supports_action(Action::Click));
    }

    #[test]
    fn control_state_maps_to_native_patterns() {
        let mut control = semantic_node(6, SemanticRole::TreeItem);
        control.disabled = true;
        control.checked = Some(true);
        control.selected = Some(false);
        control.expanded = Some(true);
        control.expandable = true;
        let node = convert_node(&control, 1.0);

        assert!(node.is_disabled());
        assert_eq!(node.toggled(), Some(Toggled::True));
        assert_eq!(node.is_selected(), Some(false));
        assert_eq!(node.is_expanded(), Some(true));
        assert!(node.supports_action(Action::Collapse));
        assert!(!node.supports_action(Action::Expand));
    }

    #[test]
    fn focus_only_changes_do_not_resend_unchanged_nodes() {
        let first = semantic_node(7, SemanticRole::Button);
        let mut second = semantic_node(8, SemanticRole::Button);
        second.focused = true;
        let mut tree = AccessibilityTree::default();
        tree.update(
            &AutomationSnapshot {
                roots: vec![first.id, second.id],
                nodes: vec![first.clone(), second.clone()],
                ..Default::default()
            },
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );

        let mut first = first;
        first.focused = true;
        second.focused = false;
        let update = tree.update(
            &AutomationSnapshot {
                roots: vec![first.id, second.id],
                nodes: vec![first, second],
                ..Default::default()
            },
            "Example",
            SurfaceSizes::from_physical((100, 100), 1.0).unwrap(),
        );

        assert_eq!(update.focus, NodeId(7));
        assert!(update.nodes.is_empty());
    }
    #[test]
    fn native_fields_keep_group_labels_descriptions_errors_and_editing_metadata() {
        let mut source = semantic_node(1, SemanticRole::Group);
        source.name = None;
        source.invokable = false;
        source.focusable = false;
        let group = convert_node(&source, 1.0);
        assert_eq!(group.role(), Role::Group);
        assert!(!group.supports_action(Action::Click));
        assert!(!group.supports_action(Action::Focus));
        let mut input = semantic_node(2, SemanticRole::TextField);
        input.labelled_by = vec![AutomationNodeId(3), AutomationNodeId(4)];
        input.described_by = vec![AutomationNodeId(5)];
        input.error_message = Some(AutomationNodeId(6));
        input.read_only = Some(true);
        input.multiline = Some(true);
        let node = convert_node(&input, 1.0);
        assert_eq!(node.role(), Role::MultilineTextInput);
        assert_eq!(node.labelled_by(), &[NodeId(3), NodeId(4)]);
        assert_eq!(node.described_by(), &[NodeId(5)]);
        assert_eq!(node.error_message(), Some(NodeId(6)));
        assert!(node.is_read_only());
        input.multiline = Some(false);
        input.read_only = Some(false);
        input.labelled_by.clear();
        input.described_by.clear();
        input.error_message = None;
        let node = convert_node(&input, 1.0);
        assert_eq!(node.role(), Role::TextInput);
        assert!(!node.is_read_only());
        assert!(node.labelled_by().is_empty());
        assert!(node.described_by().is_empty());
        assert_eq!(node.error_message(), None);
    }
    #[test]
    fn protected_text_uses_password_role_and_never_exports_the_raw_value() {
        let mut source = semantic_node(2, SemanticRole::TextField);
        source.value = Some(AutomationValue::Text("A😀B".into()));
        source.protected = Some(true);
        source.value_settable = true;
        let native = convert_node(&source, 1.0);
        assert_eq!(native.role(), Role::PasswordInput);
        assert_eq!(native.value(), Some("••••"));
        assert!(native.supports_action(Action::SetValue));
        source.protected = Some(false);
        let revealed = convert_node(&source, 1.0);
        assert_eq!(revealed.role(), Role::TextInput);
        assert_eq!(revealed.value(), Some("A😀B"));
    }
    #[test]
    fn controls_relations_reach_the_native_accessibility_tree_and_can_be_cleared() {
        let mut button = semantic_node(1, SemanticRole::Button);
        button.controls = vec![AutomationNodeId(2), AutomationNodeId(3)];
        assert_eq!(
            convert_node(&button, 1.0).controls(),
            &[NodeId(2), NodeId(3)]
        );
        button.controls.clear();
        assert!(convert_node(&button, 1.0).controls().is_empty());
    }

    #[test]
    fn named_regions_keep_their_native_landmark_role_and_label_relation() {
        let mut region = semantic_node(2, SemanticRole::Region);
        region.labelled_by = vec![AutomationNodeId(1)];
        let node = convert_node(&region, 1.0);
        assert_eq!(node.role(), Role::Region);
        assert_eq!(node.labelled_by(), &[NodeId(1)]);
    }

    #[test]
    fn navigation_landmarks_and_current_page_reach_the_native_tree() {
        let navigation = semantic_node(1, SemanticRole::Navigation);
        assert_eq!(convert_node(&navigation, 1.0).role(), Role::Navigation);
        let mut item = semantic_node(2, SemanticRole::Button);
        item.current_page = Some(true);
        let node = convert_node(&item, 1.0);
        assert_eq!(node.aria_current(), Some(accesskit::AriaCurrent::Page));
        assert_eq!(node.is_selected(), None);
        for value in [Some(false), None] {
            item.current_page = value;
            assert_eq!(convert_node(&item, 1.0).aria_current(), None);
        }
    }
    #[test]
    fn radio_groups_required_and_focusable_disabled_radios_reach_native_accessibility() {
        let mut group = semantic_node(1, SemanticRole::RadioGroup);
        group.focusable = false;
        group.invokable = false;
        group.required = Some(true);
        let node = convert_node(&group, 1.0);
        assert_eq!(node.role(), Role::RadioGroup);
        assert!(node.is_required());
        assert!(!node.supports_action(Action::Focus));
        for required in [Some(false), None] {
            group.required = required;
            assert!(!convert_node(&group, 1.0).is_required());
        }
        let mut radio = semantic_node(2, SemanticRole::RadioButton);
        radio.disabled = true;
        radio.invokable = false;
        radio.clickable = false;
        let node = convert_node(&radio, 1.0);
        assert_eq!(node.role(), Role::RadioButton);
        assert!(node.is_disabled());
        assert!(node.supports_action(Action::Focus));
        assert!(!node.supports_action(Action::Click));
    }
    #[test]
    fn headings_retain_positive_levels_in_the_native_tree() {
        for level in [1, 2, 6, 10] {
            let mut semantic = semantic_node(71, SemanticRole::Heading);
            semantic.focusable = false;
            semantic.invokable = false;
            semantic.clickable = false;
            semantic.heading_level = Some(level);
            let node = convert_node(&semantic, 1.0);
            assert_eq!(node.role(), Role::Heading);
            assert_eq!(node.level(), Some(level));
            assert!(!node.supports_action(Action::Focus));
        }
    }

    #[test]
    fn document_tables_preserve_static_roles_and_row_counts_without_grid_actions() {
        for (native, expected) in [
            (SemanticRole::Table, Role::Table),
            (SemanticRole::RowGroup, Role::RowGroup),
            (SemanticRole::Cell, Role::Cell),
            (SemanticRole::Caption, Role::Caption),
        ] {
            let mut semantic = semantic_node(91, native);
            semantic.focusable = false;
            semantic.invokable = false;
            semantic.clickable = false;
            if native == SemanticRole::Table {
                semantic.item_count = Some(7);
            }
            let node = convert_node(&semantic, 1.0);
            assert_eq!(node.role(), expected);
            assert!(!node.supports_action(Action::Focus));
            assert!(!node.supports_action(Action::Click));
            if native == SemanticRole::Table {
                assert_eq!(node.row_count(), Some(7));
                assert_eq!(node.size_of_set(), None);
            }
        }
        let mut list = semantic_node(92, SemanticRole::List);
        list.item_count = Some(7);
        let node = convert_node(&list, 1.0);
        assert_eq!(node.size_of_set(), Some(7));
        assert_eq!(node.row_count(), None);
    }

    #[test]
    fn images_keep_their_alternative_name_without_implicit_control_actions() {
        let mut image = semantic_node(93, SemanticRole::Image);
        image.name = Some("A profile picture".to_owned());
        image.focusable = false;
        image.invokable = false;
        image.clickable = false;
        let node = convert_node(&image, 1.0);
        assert_eq!(node.role(), Role::Image);
        assert_eq!(node.label(), Some("A profile picture"));
        assert!(!node.supports_action(Action::Focus));
        assert!(!node.supports_action(Action::Click));
    }
    #[test]
    fn popup_kinds_and_multiple_selection_policy_reach_the_real_native_nodes() {
        let mut semantic = semantic_node(97, SemanticRole::ComboBox);
        semantic.invokable = false;
        semantic.expandable = false;
        for (kind, native) in [
            (SemanticPopup::Menu, accesskit::HasPopup::Menu),
            (SemanticPopup::ListBox, accesskit::HasPopup::Listbox),
            (SemanticPopup::Tree, accesskit::HasPopup::Tree),
            (SemanticPopup::Grid, accesskit::HasPopup::Grid),
            (SemanticPopup::Dialog, accesskit::HasPopup::Dialog),
        ] {
            semantic.has_popup = Some(kind);
            let node = convert_node(&semantic, 1.);
            assert_eq!(node.has_popup(), Some(native));
            assert!(!node.supports_action(Action::Expand));
            assert!(!node.supports_action(Action::Click));
        }
        semantic.has_popup = None;
        assert_eq!(convert_node(&semantic, 1.).has_popup(), None);
        semantic.role = SemanticRole::ListBox;
        for multiple in [None, Some(false), Some(true)] {
            semantic.multiselectable = multiple;
            let node = convert_node(&semantic, 1.);
            assert_eq!(node.is_multiselectable(), multiple == Some(true));
            assert_eq!(semantic.selected, None);
        }
    }
    #[test]
    fn changing_multiple_selection_updates_only_the_native_container() {
        let list = semantic_node(98, SemanticRole::ListBox);
        let mut snapshot = AutomationSnapshot {
            roots: vec![list.id],
            nodes: vec![list],
            ..Default::default()
        };
        let sizes = SurfaceSizes::from_physical((800, 600), 1.).unwrap();
        let mut tree = AccessibilityTree::default();
        tree.update(&snapshot, "List", sizes);
        snapshot.nodes[0].multiselectable = Some(true);
        let delta = tree.update(&snapshot, "List", sizes);
        assert_eq!(delta.nodes.len(), 1);
        assert_eq!(delta.nodes[0].0, NodeId(98));
        assert!(delta.nodes[0].1.is_multiselectable());
        assert!(tree.update(&snapshot, "List", sizes).nodes.is_empty());
        snapshot.nodes[0].multiselectable = Some(false);
        let delta = tree.update(&snapshot, "List", sizes);
        assert_eq!(delta.nodes.len(), 1);
        assert!(!delta.nodes[0].1.is_multiselectable());
        snapshot.nodes[0].multiselectable = None;
        assert!(tree.update(&snapshot, "List", sizes).nodes.is_empty());
    }
    #[test]
    fn native_publication_hides_unpainted_owned_rows_but_keeps_the_logical_snapshot() {
        use crate::{
            build::Widget,
            elements::Rect,
            layout::StyleExt,
            macros::component,
            prelude::*,
            testing::{semantic_snapshot, with_build_context},
        };
        #[component(hierarchy:root {popup {option}})]
        struct Select {
            #[child]
            root: Rect,
            #[child]
            popup: Rect,
            #[child]
            option: Rect,
        }
        with_build_context(|ctx| {
            let mut widget = Select::build(ctx).unwrap();
            widget
                .root
                .width(px(160.))
                .height(px(32.))
                .semantic_role(SemanticRole::ComboBox);
            widget
                .popup
                .visible(false)
                .semantic_role(SemanticRole::MenuListPopup);
            widget
                .option
                .width(px(100.))
                .height(px(24.))
                .semantic_role(SemanticRole::MenuListOption);
            let option = widget.option.semantic_node_ref();
            widget
                .popup
                .semantics_handle()
                .set_logical_children([option]);
            let popup = widget.popup.semantic_node_ref();
            widget.root.semantics_handle().set_logical_children([popup]);
            let snapshot = semantic_snapshot(widget.as_mut(), ctx, (300., 200.)).unwrap();
            assert_eq!(snapshot.nodes.len(), 3);
            let mut tree = AccessibilityTree::default();
            let sizes = SurfaceSizes::from_physical((300, 200), 1.).unwrap();
            let update = tree.update(&snapshot, "Select", sizes);
            for id in [widget.popup.id(), widget.option.id()] {
                assert!(
                    update
                        .nodes
                        .iter()
                        .find(|(node, _)| node.0 == id.as_u64())
                        .unwrap()
                        .1
                        .is_hidden(),
                    "an unpainted logical row must not appear as an on-screen native control"
                );
            }
            widget.popup.visible(true);
            let snapshot = semantic_snapshot(widget.as_mut(), ctx, (300., 200.)).unwrap();
            let shown = tree.update(&snapshot, "Select", sizes);
            for id in [widget.popup.id(), widget.option.id()] {
                assert!(
                    !shown
                        .nodes
                        .iter()
                        .find(|(node, _)| node.0 == id.as_u64())
                        .unwrap()
                        .1
                        .is_hidden()
                );
            }
            widget.popup.visible(false);
            let snapshot = semantic_snapshot(widget.as_mut(), ctx, (300., 200.)).unwrap();
            let hidden = tree.update(&snapshot, "Select", sizes);
            assert!(
                hidden
                    .nodes
                    .iter()
                    .find(|(node, _)| node.0 == widget.popup.id().as_u64())
                    .unwrap()
                    .1
                    .is_hidden()
            );
        });
    }
    #[test]
    fn native_active_descendant_never_redirects_focus_to_an_unpainted_logical_row() {
        let mut owner = semantic_node(1, SemanticRole::ComboBox);
        let mut option = semantic_node(2, SemanticRole::MenuListOption);
        owner.focused = true;
        owner.children = vec![option.id];
        owner.active_descendant = Some(option.id);
        option.parent = Some(owner.id);
        option.visible = false;
        let mut snapshot = AutomationSnapshot {
            roots: vec![owner.id],
            nodes: vec![owner, option],
            ..Default::default()
        };
        let sizes = SurfaceSizes::from_physical((300, 200), 1.).unwrap();
        let mut tree = AccessibilityTree::default();
        let hidden = tree.update(&snapshot, "Select", sizes);
        let native_owner = hidden
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(1))
            .unwrap();
        assert_eq!(
            native_owner.1.active_descendant(),
            None,
            "logical ownership cannot move native focus into a hidden option"
        );
        assert_eq!(
            snapshot.nodes[0].active_descendant,
            Some(snapshot.nodes[1].id)
        );
        snapshot.nodes[1].visible = true;
        let shown = tree.update(&snapshot, "Select", sizes);
        assert_eq!(
            shown
                .nodes
                .iter()
                .find(|(id, _)| *id == NodeId(1))
                .unwrap()
                .1
                .active_descendant(),
            Some(NodeId(2))
        );
        snapshot.nodes[1].visible = false;
        let hidden = tree.update(&snapshot, "Select", sizes);
        assert_eq!(
            hidden
                .nodes
                .iter()
                .find(|(id, _)| *id == NodeId(1))
                .unwrap()
                .1
                .active_descendant(),
            None
        );
    }
}
