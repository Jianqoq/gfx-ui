use rustc_hash::{FxHashMap, FxHashSet};

use crate::{
    ids::ElementId,
    interaction::flags::Interaction,
    layout::LayoutTree,
    semantics::{
        AssociatedLabelPolicy, AutomationBounds, AutomationNode, AutomationNodeId,
        AutomationSnapshot, SemanticNodeRef, SemanticRole, SemanticsHandle,
    },
};

use super::{Scene, presentation::SemanticPresence};

mod text_references;

pub(super) struct SemanticRecord {
    metadata: Option<SemanticsHandle>,
    bounds: AutomationBounds,
}

impl Scene {
    pub(crate) fn update_semantics(
        &mut self,
        id: ElementId,
        metadata: Option<SemanticsHandle>,
        bounds: AutomationBounds,
    ) {
        let interaction = self
            .flags
            .get(&id)
            .map(|flags| flags.interaction_flags.get())
            .unwrap_or(Interaction::NONE);
        if metadata.is_some() || interaction.exposes_semantics() {
            self.semantic_records
                .insert(id, SemanticRecord { metadata, bounds });
        } else {
            self.semantic_records.remove(&id);
        }
    }

    pub(crate) fn accessibility_activation_focus(
        &self,
        id: ElementId,
    ) -> Option<crate::semantics::SemanticTarget> {
        self.semantic_records
            .get(&id)?
            .metadata
            .as_ref()?
            .read()
            .accessibility_activation_focus
    }

    pub(crate) fn published_semantic_role(&self, id: ElementId) -> Option<SemanticRole> {
        Some(self.semantic_records.get(&id)?.metadata.as_ref()?.role())
    }

    pub(crate) fn focus_is_text_input(
        &self,
        tree: &LayoutTree,
        focused: Option<ElementId>,
    ) -> bool {
        let mut current = focused;
        while let Some(id) = current {
            if matches!(
                self.published_semantic_role(id),
                Some(SemanticRole::TextField | SemanticRole::EditableComboBox)
            ) {
                return true;
            }
            current = tree.parent(id).ok().flatten();
        }
        false
    }

    pub(crate) fn automation_snapshot(
        &self,
        tree: &LayoutTree,
        root: ElementId,
    ) -> crate::errors::Result<AutomationSnapshot> {
        let modal = self.active_semantic_scope_root(tree);
        let root = modal.unwrap_or(root);
        if !tree.has_node(root) {
            return Ok(AutomationSnapshot::default());
        }
        if self.semantic_presence(tree, root) == SemanticPresence::Hidden {
            return Ok(AutomationSnapshot::default());
        }

        let mut snapshot = AutomationSnapshot::default();
        // Root cause: a single modal seed dropped visible global portals from accessibility.
        // Add only explicitly declared independent branches; never reopen background traversal.
        let branches = modal
            .map(|modal| self.modal_branch_roots(tree, modal))
            .unwrap_or_default();
        let mut pending = Vec::with_capacity(1 + branches.len());
        for seed in std::iter::once(root).chain(branches).rev() {
            // A subtree/modal snapshot may start below a disabled structural ancestor.
            let ancestors_enabled = tree
                .node(seed)?
                .ancestors()
                .skip(1)
                .all(|node| self.interaction_enabled(node.id()));
            let ancestors_semantically_disabled =
                tree.node(seed)?.ancestors().skip(1).any(|node| {
                    self.semantic_records
                        .get(&node.id())
                        .and_then(|record| record.metadata.as_ref())
                        .is_some_and(|metadata| {
                            metadata.read().disabled.is_some_and(|value| value.read())
                        })
                });
            pending.push((
                seed,
                None::<SemanticNodeRef>,
                None::<usize>,
                ancestors_enabled,
                ancestors_semantically_disabled,
                false,
            ));
        }
        let mut seen = FxHashSet::default();
        let mut associated_labels = Vec::new();
        let mut table_parts = FxHashMap::default();
        let mut hidden_frontier = FxHashSet::default();
        while let Some((
            id,
            logical,
            semantic_parent,
            ancestors_enabled,
            semantic_disabled,
            text_for_name,
        )) = pending.pop()
        {
            if !seen.insert(id) {
                continue;
            }
            let presence = self.semantic_presence(tree, id);
            if presence == SemanticPresence::Hidden {
                continue;
            }
            let flags = self.flags.get(&id);
            let layout_visible = flags.is_some_and(|flags| flags.visible.is_visible());
            if logical.is_none() && !layout_visible {
                hidden_frontier.insert(id);
                continue;
            }
            let physical = logical.is_none();
            let paint_visible = self.is_paint_visible(id);
            let painted = layout_visible && paint_visible;
            if physical && !paint_visible {
                // Referenced hidden titles can still name controls. Keep traversing for
                // descendants with an explicit visible override.
                hidden_frontier.insert(id);
            }
            let record = self.semantic_records.get(&id);
            let metadata = if let Some(reference) = logical {
                let Some(metadata) = reference.read() else {
                    continue;
                };
                metadata
            } else {
                record
                    .and_then(|record| record.metadata.as_ref())
                    .map(SemanticsHandle::read)
                    .unwrap_or_default()
            };
            if metadata.excluded {
                continue;
            }
            let passive_exit = presence == SemanticPresence::PassiveRoot;
            let metadata = if passive_exit {
                let Some(metadata) = metadata.into_passive_exit_root().filter(|_| painted) else {
                    continue;
                };
                metadata
            } else {
                metadata
            };
            let logical_children = metadata
                .logical_children
                .as_ref()
                .map(|children| children.read());
            // Logical rows keep their source metadata, never stale hit bounds or actions from a
            // previous popup frame. Normal visually hidden subtrees remain absent by default.
            let interaction = if painted && !passive_exit {
                flags.unwrap().interaction_flags.get()
            } else {
                Interaction::NONE
            };
            let enabled = ancestors_enabled && flags.is_none_or(|flags| flags.is_enabled());
            let mut child_parent = semantic_parent;
            let mut child_semantically_disabled = semantic_disabled;
            child_semantically_disabled |=
                metadata.disabled.as_ref().is_some_and(|value| value.read());
            let semantically_enabled = enabled && !child_semantically_disabled;
            let protected = metadata.protected.as_ref().map(|value| value.read());
            let name = metadata.name.as_ref().map(|name| name.read());
            // Text drawing has no default semantic node. Read retained logical captions only
            // inside a declared naming scope, and omit protected or detached descendants.
            let in_text_scope = physical && painted && protected != Some(true);
            let text_label = if in_text_scope
                && text_for_name
                && !metadata.exclude_from_descendant_text
                && metadata.role == SemanticRole::Generic
                && !interaction.exposes_semantics()
                && metadata.value.is_none()
                && name.is_none()
            {
                tree.accessible_text(id)
            } else {
                None
            };
            // A content-derived prefix is part of the composed name. Continue
            // collecting eligible descendants unless the owner has an explicit name.
            let child_text_for_name = if physical && !paint_visible {
                text_for_name
            } else {
                in_text_scope
                    && (metadata.name_from_content
                        || name.as_deref().is_none_or(|name| name.trim().is_empty()))
                    && (text_for_name || metadata.name_from_descendant_text)
            };
            if (!physical || paint_visible)
                && (metadata.is_explicit()
                    || interaction.exposes_semantics()
                    || text_label.is_some())
            {
                let role = if text_label.is_some() {
                    SemanticRole::Label
                } else {
                    resolved_role(metadata.role, interaction)
                };
                let name = name.or(text_label);
                let index = snapshot.nodes.len();
                let node_id = AutomationNodeId(id.as_u64());
                if painted
                    && let Some(part) = metadata
                        .table_part
                        .as_ref()
                        .and_then(|source| source.read())
                {
                    table_parts.insert(node_id, part);
                }
                let parent = semantic_parent.map(|index| snapshot.nodes[index].id);
                let focusable = enabled && interaction.contains(Interaction::FOCUSABLE)
                    || semantically_enabled
                        && interaction.contains(Interaction::ACCESSIBILITY_FOCUSABLE);
                let clickable = semantically_enabled
                    && interaction.contains(
                        Interaction::CLICKABLE | Interaction::PRESSABLE | Interaction::ACTIVATABLE,
                    );
                let invokable = semantically_enabled
                    && interaction.contains(Interaction::CLICKABLE | Interaction::ACTIVATABLE);
                let expandable = enabled
                    && invokable
                    && metadata.expansion_action
                    && metadata.expanded.is_some();
                if metadata.name_from_content {
                    snapshot.name_sources.from_contents.insert(node_id);
                }
                let label_policy = metadata.associated_label_policy;
                if let Some(targets) = metadata.associated_labels
                    && match label_policy {
                        AssociatedLabelPolicy::AfterResolvedReferences => true,
                        AssociatedLabelPolicy::GeneratedReference => metadata.labelled_by.is_none(),
                        AssociatedLabelPolicy::NativeFallback => {
                            name.as_deref().is_none_or(|name| name.trim().is_empty())
                        }
                    }
                {
                    let targets = targets.read();
                    if !targets.is_empty() {
                        associated_labels.push((index, targets, label_policy));
                    }
                }
                snapshot.nodes.push(AutomationNode {
                    visible: painted,
                    id: node_id,
                    parent,
                    children: Vec::new(),
                    active_descendant: metadata
                        .active_descendant
                        .and_then(|target| target.read())
                        .map(|id| AutomationNodeId(id.as_u64())),
                    controls: metadata
                        .controls
                        .map(|targets| {
                            targets
                                .read()
                                .into_iter()
                                .map(|id| AutomationNodeId(id.as_u64()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    labelled_by: metadata
                        .labelled_by
                        .map(|targets| {
                            targets
                                .read()
                                .into_iter()
                                .map(|id| AutomationNodeId(id.as_u64()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    described_by: metadata
                        .described_by
                        .map(|targets| {
                            targets
                                .read()
                                .into_iter()
                                .map(|id| AutomationNodeId(id.as_u64()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    error_message: metadata
                        .error_message
                        .and_then(|target| target.read())
                        .map(|id| AutomationNodeId(id.as_u64())),
                    has_popup: metadata.has_popup,
                    multiselectable: metadata.multiselectable.map(|value| value.read()),
                    read_only: metadata.read_only.map(|value| value.read()),
                    required: metadata.required.map(|value| value.read()),
                    multiline: metadata.multiline.map(|value| value.read()),
                    protected,
                    current_page: metadata.current_page.map(|value| value.read()),
                    clips_children: metadata.clips_children,
                    modal: metadata.modal,
                    automation_id: metadata.automation_id,
                    role,
                    role_description: metadata
                        .role_description
                        .map(|description| description.read())
                        .filter(|description| !description.trim().is_empty()),
                    heading_level: metadata.heading_level.map(std::num::NonZeroUsize::get),
                    orientation: metadata.orientation,
                    name,
                    url: metadata.url.map(|url| url.read()),
                    value: metadata.value.map(|value| {
                        crate::semantics::protected_value(value.read(), protected == Some(true))
                    }),
                    placeholder: metadata
                        .placeholder
                        .map(|text| text.read())
                        .filter(|hint| !hint.is_empty()),
                    value_text: metadata
                        .value_text
                        .filter(|_| protected != Some(true))
                        .map(|text| text.read()),
                    numeric_range: metadata.numeric_range,
                    value_settable: painted && semantically_enabled && metadata.value_settable,
                    bounds: record
                        .filter(|_| painted)
                        .map(|record| record.bounds)
                        .unwrap_or_default(),
                    focused: !passive_exit && self.focused_component == Some(id),
                    disabled: !semantically_enabled,
                    focusable,
                    invokable,
                    clickable,
                    checked: metadata.checked.map(|checked| checked.read()),
                    pressed: metadata.pressed.map(|pressed| pressed.read()),
                    indeterminate: metadata.indeterminate.map(|value| value.read()),
                    invalid: metadata.invalid.map(|value| value.read()),
                    selected: metadata.selected.map(|selected| selected.read()),
                    expanded: metadata.expanded.map(|expanded| expanded.read()),
                    expandable,
                    item_count: metadata.item_count.map(|count| count.read()),
                    index_scrollable: painted && metadata.index_scrollable,
                });
                if let Some(parent) = semantic_parent {
                    snapshot.nodes[parent].children.push(node_id);
                } else {
                    snapshot.roots.push(node_id);
                }
                child_parent = Some(index);
            }

            if let Some(children) = logical_children {
                for child in children.into_iter().rev() {
                    // Ownership is bounded by the live layout hierarchy. It cannot resurrect a
                    // removed part, create cycles, or import another control/modal's subtree.
                    if tree.has_node(child.id)
                        && tree
                            .node(child.id)?
                            .ancestors()
                            .skip(1)
                            .any(|node| node.id() == id)
                    {
                        pending.push((
                            child.id,
                            Some(child),
                            child_parent,
                            enabled,
                            child_semantically_disabled,
                            false,
                        ));
                    }
                }
            } else {
                pending.extend(tree.children(id)?.into_iter().rev().map(|child| {
                    (
                        child,
                        None,
                        child_parent,
                        enabled,
                        child_semantically_disabled,
                        child_text_for_name && !tree.is_window_layout_root(child),
                    )
                }));
            }
        }
        if snapshot
            .nodes
            .iter()
            .any(|node| node.active_descendant.is_some())
        {
            let semantic_nodes: FxHashMap<_, _> = snapshot
                .nodes
                .iter()
                .map(|node| (node.id, (node.parent, node.role)))
                .collect();
            for node in &mut snapshot.nodes {
                if node.active_descendant.is_some_and(|target| {
                    !active_descendant_is_owned(node, target, &semantic_nodes)
                }) {
                    node.active_descendant = None;
                }
            }
        }
        text_references::resolve(
            self,
            tree,
            &hidden_frontier,
            &mut snapshot,
            associated_labels,
        );
        snapshot.tables =
            crate::semantics::AutomationTables::resolve(&snapshot.nodes, &table_parts);
        Ok(snapshot)
    }
}

fn active_descendant_is_owned(
    node: &AutomationNode,
    target: AutomationNodeId,
    nodes: &FxHashMap<AutomationNodeId, (Option<AutomationNodeId>, SemanticRole)>,
) -> bool {
    if is_semantic_descendant(node.id, target, nodes) {
        return true;
    }
    // ARIA 1.2 also permits an editable owner to retain focus while its explicitly
    // controlled composite popup owns the active row. Reparenting the AX tree is unnecessary.
    matches!(
        node.role,
        SemanticRole::ComboBox | SemanticRole::EditableComboBox | SemanticRole::TextField
    ) && node.controls.iter().any(|owner| {
        nodes.get(owner).is_some_and(|(_, role)| {
            matches!(
                role,
                SemanticRole::ComboBox
                    | SemanticRole::EditableComboBox
                    | SemanticRole::TextField
                    | SemanticRole::Group
                    | SemanticRole::RadioGroup
                    | SemanticRole::TabList
                    | SemanticRole::Tree
                    | SemanticRole::Grid
                    | SemanticRole::Row
                    | SemanticRole::Menu
                    | SemanticRole::MenuListPopup
                    | SemanticRole::ListBox
            )
        }) && is_semantic_descendant(*owner, target, nodes)
    })
}

fn is_semantic_descendant(
    ancestor: AutomationNodeId,
    mut node: AutomationNodeId,
    nodes: &FxHashMap<AutomationNodeId, (Option<AutomationNodeId>, SemanticRole)>,
) -> bool {
    while let Some((Some(parent), _)) = nodes.get(&node) {
        if *parent == ancestor {
            return true;
        }
        node = *parent;
    }
    false
}

fn resolved_role(role: SemanticRole, interaction: Interaction) -> SemanticRole {
    if role != SemanticRole::Generic {
        return role;
    }
    if interaction.contains(Interaction::EDITABLE) {
        SemanticRole::TextField
    } else if interaction.contains(Interaction::ACTIVATABLE) {
        SemanticRole::Button
    } else {
        SemanticRole::Generic
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use crate::{
        core::event::NO_BUBBLE,
        layout::visibility::Visibility,
        semantics::{AutomationValue, SemanticOrientation, SemanticRole, SemanticsHandle},
    };

    use super::*;

    fn visible(value: bool) -> Visibility {
        Visibility {
            self_visible: Rc::new(Cell::new(value)).into(),
            parent_visible: Rc::new(Cell::new(true)),
        }
    }

    fn register(scene: &mut Scene, id: ElementId, interaction: Interaction) {
        scene.update(
            id,
            Rc::new(Cell::new(NO_BUBBLE)),
            Rc::new(Cell::new(interaction)),
            visible(true),
        );
    }

    #[test]
    fn associated_labels_preserve_native_and_generated_reference_precedence() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let switch = tree.new_leaf(Default::default()).unwrap();
        let label = tree.new_leaf(Default::default()).unwrap();
        let reference = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[switch, label, reference])
            .unwrap();
        let mut scene = Scene::default();
        for id in [root, switch, label, reference] {
            register(&mut scene, id, Interaction::NONE);
        }
        let control = SemanticsHandle::default();
        control.set_role(SemanticRole::Switch);
        control.set_name("Explicit name");
        control.set_associated_labels([label]);
        control.set_associated_labels_fallback(true);
        scene.update_semantics(switch, Some(control.clone()), AutomationBounds::default());
        for (id, name) in [(label, "Visible label"), (reference, "Explicit reference")] {
            let metadata = SemanticsHandle::default();
            metadata.set_role(SemanticRole::Label);
            metadata.set_name(name);
            scene.update_semantics(id, Some(metadata), AutomationBounds::default());
        }

        let snapshot = || scene.automation_snapshot(&tree, root).unwrap();
        let switch_id = AutomationNodeId(switch.as_u64());
        let label_id = AutomationNodeId(label.as_u64());
        let reference_id = AutomationNodeId(reference.as_u64());

        let first = snapshot();
        let node = first.node(switch_id).unwrap();
        assert_eq!(node.name.as_deref(), Some("Explicit name"));
        assert!(node.labelled_by.is_empty());

        control.set_labelled_by([reference]);
        assert_eq!(
            snapshot().node(switch_id).unwrap().labelled_by,
            [reference_id]
        );

        control.set_labelled_by([switch]);
        assert!(snapshot().node(switch_id).unwrap().labelled_by.is_empty());
        control.set_name("  ");
        assert_eq!(snapshot().node(switch_id).unwrap().labelled_by, [label_id]);

        control.set_name("Explicit name");
        control.set_associated_labels_fallback(false);
        assert_eq!(snapshot().node(switch_id).unwrap().labelled_by, [label_id]);
        control.set_labelled_by([reference]);
        assert_eq!(
            snapshot().node(switch_id).unwrap().labelled_by,
            [reference_id]
        );

        // Resolve generated fallback eligibility from declaration presence before removing
        // missing targets. An authored empty relation also suppresses the generated reference.
        control.set_associated_label_policy(AssociatedLabelPolicy::GeneratedReference);
        assert_eq!(
            snapshot().node(switch_id).unwrap().labelled_by,
            [reference_id]
        );
        control.set_labelled_by([root]);
        assert!(snapshot().node(switch_id).unwrap().labelled_by.is_empty());
        control.set_labelled_by([]);
        assert!(snapshot().node(switch_id).unwrap().labelled_by.is_empty());
        control.clear_labelled_by();
        assert_eq!(snapshot().node(switch_id).unwrap().labelled_by, [label_id]);
    }

    #[test]
    fn snapshot_flattens_unexposed_layout_nodes_and_preserves_semantic_hierarchy() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let layout_only = tree.new_leaf(Default::default()).unwrap();
        let button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[layout_only]).unwrap();
        tree.set_children(layout_only, &[button]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, layout_only, Interaction::NONE);
        register(
            &mut scene,
            button,
            Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
        );
        let root_semantics = SemanticsHandle::default();
        root_semantics.set_role(SemanticRole::Dialog);
        root_semantics.set_automation_id("root");
        root_semantics.set_item_count(25);
        root_semantics.set_active_descendant(button);
        root_semantics.set_index_scrollable(true);
        root_semantics.set_clips_children(true);
        scene.update_semantics(
            root,
            Some(root_semantics),
            AutomationBounds::new(0.0, 0.0, 400.0, 300.0),
        );
        let button_semantics = SemanticsHandle::default();
        button_semantics.set_automation_id("save");
        button_semantics.set_name("Save");
        button_semantics.set_value(7_u32);
        scene.update_semantics(
            button,
            Some(button_semantics),
            AutomationBounds::new(20.0, 30.0, 80.0, 32.0),
        );

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert_eq!(snapshot.nodes.len(), 2);
        let root_node = snapshot.unique_node_by_automation_id("root").unwrap();
        let button_node = snapshot.unique_node_by_automation_id("save").unwrap();
        assert_eq!(snapshot.roots, [root_node.id]);
        assert_eq!(root_node.children, [button_node.id]);
        assert_eq!(root_node.item_count, Some(25));
        assert_eq!(root_node.active_descendant, Some(button_node.id));
        assert!(root_node.index_scrollable);
        assert!(root_node.clips_children);
        assert_eq!(button_node.parent, Some(root_node.id));
        assert_eq!(button_node.role, SemanticRole::Button);
        assert_eq!(button_node.name.as_deref(), Some("Save"));
        assert_eq!(button_node.value, Some(AutomationValue::Number(7.0)));
        assert!(!button_node.value_settable);
        assert!(button_node.focusable && button_node.invokable && button_node.clickable);
    }

    #[test]
    fn snapshot_preserves_explicit_control_orientation() {
        let mut tree = LayoutTree::new();
        let splitter = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, splitter, Interaction::FOCUSABLE);
        let semantics = SemanticsHandle::default();
        semantics.set_role(SemanticRole::Splitter);
        semantics.set_orientation(SemanticOrientation::Horizontal);
        scene.update_semantics(
            splitter,
            Some(semantics),
            AutomationBounds::new(0.0, 0.0, 100.0, 10.0),
        );

        let snapshot = scene.automation_snapshot(&tree, splitter).unwrap();
        assert_eq!(
            snapshot.nodes[0].orientation,
            Some(SemanticOrientation::Horizontal)
        );
    }

    #[test]
    fn hidden_subtrees_are_absent_from_automation() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let hidden = tree.new_leaf(Default::default()).unwrap();
        let child = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[hidden]).unwrap();
        tree.set_children(hidden, &[child]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        scene.update(
            hidden,
            Rc::new(Cell::new(NO_BUBBLE)),
            Rc::new(Cell::new(Interaction::NONE)),
            visible(false),
        );
        register(&mut scene, child, Interaction::ACTIVATABLE);
        let root_semantics = SemanticsHandle::default();
        root_semantics.set_role(SemanticRole::EditableComboBox);
        root_semantics.set_active_descendant(child);
        scene.update_semantics(
            root,
            Some(root_semantics),
            AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
        );
        scene.update_semantics(child, None, AutomationBounds::new(0.0, 0.0, 10.0, 10.0));

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert_eq!(snapshot.nodes.len(), 1);
        assert_eq!(snapshot.nodes[0].active_descendant, None);
    }

    #[test]
    fn controlled_popup_active_descendant_uses_the_published_composite_domain() {
        for controller in [
            SemanticRole::EditableComboBox,
            SemanticRole::ComboBox,
            SemanticRole::TextField,
            SemanticRole::Button,
        ] {
            for popup_role in [
                SemanticRole::ListBox,
                SemanticRole::Tree,
                SemanticRole::Grid,
                SemanticRole::Menu,
                SemanticRole::Generic,
            ] {
                for controls in [false, true] {
                    let mut tree = LayoutTree::new();
                    let root = tree.new_leaf(Default::default()).unwrap();
                    let combo = tree.new_leaf(Default::default()).unwrap();
                    let popup = tree.new_leaf(Default::default()).unwrap();
                    let option = tree.new_leaf(Default::default()).unwrap();
                    tree.set_children(root, &[combo, popup]).unwrap();
                    tree.set_children(popup, &[option]).unwrap();
                    let mut scene = Scene::default();
                    for id in [root, combo, popup, option] {
                        register(&mut scene, id, Interaction::NONE);
                    }
                    let owner = SemanticsHandle::default();
                    owner.set_role(controller);
                    owner.set_active_descendant(option);
                    if controls {
                        owner.set_controls([popup]);
                    }
                    let list = SemanticsHandle::default();
                    list.set_role(popup_role);
                    list.set_name("Popup");
                    let row = SemanticsHandle::default();
                    row.set_role(SemanticRole::ListBoxOption);
                    for (id, metadata) in [(combo, owner), (popup, list), (option, row)] {
                        scene.update_semantics(
                            id,
                            Some(metadata),
                            AutomationBounds::new(0., 0., 10., 10.),
                        );
                    }
                    let snapshot = scene.automation_snapshot(&tree, root).unwrap();
                    let native = snapshot
                        .nodes
                        .iter()
                        .find(|n| n.id == AutomationNodeId(combo.as_u64()))
                        .unwrap();
                    let allowed = controls
                        && controller != SemanticRole::Button
                        && popup_role != SemanticRole::Generic;
                    assert_eq!(
                        native.active_descendant,
                        allowed.then_some(AutomationNodeId(option.as_u64())),
                        "controller={controller:?} popup={popup_role:?} controls={controls}"
                    );
                }
            }
        }
    }

    #[test]
    fn controlled_popup_active_descendant_rejects_unexposed_and_unrelated_targets_but_allows_disabled_options()
     {
        for case in [
            "disabled-option",
            "hidden-popup",
            "excluded-option",
            "unrelated",
        ] {
            let mut tree = LayoutTree::new();
            let root = tree.new_leaf(Default::default()).unwrap();
            let combo = tree.new_leaf(Default::default()).unwrap();
            let popup = tree.new_leaf(Default::default()).unwrap();
            let option = tree.new_leaf(Default::default()).unwrap();
            let unrelated = tree.new_leaf(Default::default()).unwrap();
            tree.set_children(root, &[combo, popup, unrelated]).unwrap();
            tree.set_children(popup, &[option]).unwrap();
            let mut scene = Scene::default();
            for id in [root, combo, popup, option, unrelated] {
                register(&mut scene, id, Interaction::NONE);
            }
            if case == "hidden-popup" {
                scene.update(
                    popup,
                    Rc::new(Cell::new(NO_BUBBLE)),
                    Rc::new(Cell::new(Interaction::NONE)),
                    visible(false),
                );
            }
            let owner = SemanticsHandle::default();
            owner.set_role(SemanticRole::EditableComboBox);
            owner.set_controls([popup]);
            owner.set_active_descendant(if case == "unrelated" {
                unrelated
            } else {
                option
            });
            let list = SemanticsHandle::default();
            list.set_role(SemanticRole::ListBox);
            let row = SemanticsHandle::default();
            row.set_role(SemanticRole::ListBoxOption);
            row.set_disabled(case == "disabled-option");
            row.set_excluded(case == "excluded-option");
            let outside = SemanticsHandle::default();
            outside.set_role(SemanticRole::ListBoxOption);
            for (id, metadata) in [
                (combo, owner),
                (popup, list),
                (option, row),
                (unrelated, outside),
            ] {
                scene.update_semantics(id, Some(metadata), AutomationBounds::new(0., 0., 10., 10.));
            }
            let snapshot = scene.automation_snapshot(&tree, root).unwrap();
            let native = snapshot
                .nodes
                .iter()
                .find(|n| n.id == AutomationNodeId(combo.as_u64()))
                .unwrap();
            assert_eq!(
                native.active_descendant,
                (case == "disabled-option").then_some(AutomationNodeId(option.as_u64())),
                "case={case}"
            );
        }
    }

    #[test]
    fn active_descendant_cannot_escape_its_composite_subtree() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let combo = tree.new_leaf(Default::default()).unwrap();
        let unrelated = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[combo, unrelated]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, combo, Interaction::EDITABLE);
        register(&mut scene, unrelated, Interaction::ACTIVATABLE);
        let combo_semantics = SemanticsHandle::default();
        combo_semantics.set_role(SemanticRole::EditableComboBox);
        combo_semantics.set_active_descendant(unrelated);
        scene.update_semantics(
            combo,
            Some(combo_semantics),
            AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
        );
        scene.update_semantics(
            unrelated,
            None,
            AutomationBounds::new(20.0, 0.0, 10.0, 10.0),
        );

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        let combo_node = snapshot
            .nodes
            .iter()
            .find(|node| node.id == AutomationNodeId(combo.as_u64()))
            .unwrap();
        assert_eq!(combo_node.active_descendant, None);
    }

    #[test]
    fn semantically_excluded_subtrees_stay_absent_even_when_interactive() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let decoration = tree.new_leaf(Default::default()).unwrap();
        let child = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[decoration]).unwrap();
        tree.set_children(decoration, &[child]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, decoration, Interaction::ACTIVATABLE);
        register(&mut scene, child, Interaction::ACTIVATABLE);
        let semantics = SemanticsHandle::default();
        semantics.set_name("decorative separator");
        semantics.set_excluded(true);
        scene.update_semantics(
            decoration,
            Some(semantics),
            AutomationBounds::new(0.0, 0.0, 10.0, 1.0),
        );
        scene.update_semantics(child, None, AutomationBounds::new(0.0, 0.0, 1.0, 1.0));

        assert!(
            scene
                .automation_snapshot(&tree, root)
                .unwrap()
                .nodes
                .is_empty()
        );
    }

    #[test]
    fn hidden_name_sources_are_limited_to_the_active_modal_and_presented_domain() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let confirm = tree.new_leaf(Default::default()).unwrap();
        let label = tree.new_leaf(Default::default()).unwrap();
        let unrelated = tree.new_leaf(Default::default()).unwrap();
        let retained = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();
        tree.set_children(dialog, &[confirm, label, unrelated, retained])
            .unwrap();
        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        register(&mut scene, confirm, Interaction::FOCUSABLE);
        scene.set_focus_root(root);
        for (id, text) in [
            (background, "Other scope"),
            (label, "Modal text"),
            (unrelated, "Unrelated"),
            (retained, "Retained presentation"),
        ] {
            scene.update(
                id,
                Rc::new(Cell::new(NO_BUBBLE)),
                Rc::new(Cell::new(Interaction::NONE)),
                visible(false),
            );
            let metadata = SemanticsHandle::default();
            metadata.set_role(SemanticRole::Label);
            metadata.set_name(text);
            scene.update_semantics(id, Some(metadata), AutomationBounds::default());
        }
        let control = SemanticsHandle::default();
        control.set_automation_id("confirm");
        control.set_labelled_by([background, label, retained]);
        control.set_described_by([background, retained]);
        control.set_controls([label]);
        control.set_error_message(label);
        scene.update_semantics(confirm, Some(control), AutomationBounds::default());
        assert!(scene.activate_focus_scope(&tree, dialog, Some(confirm), true));
        scene.set_presentation_only(
            &tree,
            retained,
            Some(super::super::RetainedPresentation::PaintOnly),
        );

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        let control = snapshot.unique_node_by_automation_id("confirm").unwrap();
        assert!(control.labelled_by.is_empty());
        assert!(control.described_by.is_empty());
        assert!(control.controls.is_empty());
        assert!(control.error_message.is_none());
        let hidden = &snapshot.name_sources.related_text;
        let label_id = AutomationNodeId(label.as_u64());
        assert_eq!(hidden.hidden.len(), 1);
        assert_eq!(hidden.hidden[&label_id], "Modal text");
        assert_eq!(hidden.labels[&control.id], [label_id]);
        assert!(hidden.descriptions.is_empty());
        assert!(snapshot.node(label_id).is_none());
    }

    #[test]
    fn passive_exit_roots_respect_outer_retention_and_never_preserve_control_metadata() {
        use super::super::RetainedPresentation::{PaintOnly, PassiveSemanticRoot};

        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let parent = tree.new_leaf(Default::default()).unwrap();
        let image = tree.new_leaf(Default::default()).unwrap();
        let button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[parent, button]).unwrap();
        tree.set_children(parent, &[image]).unwrap();
        let mut scene = Scene::default();
        for id in [root, parent, image, button] {
            register(
                &mut scene,
                id,
                Interaction::CLICKABLE | Interaction::FOCUSABLE,
            );
        }
        let control = SemanticsHandle::default();
        control.set_role(SemanticRole::Button);
        scene.update_semantics(button, Some(control), AutomationBounds::default());
        let metadata = SemanticsHandle::default();
        metadata.set_role(SemanticRole::Image);
        metadata.set_name("Photo");
        metadata.set_value_settable(true);
        metadata.set_index_scrollable(true);
        scene.update_semantics(image, Some(metadata.clone()), AutomationBounds::default());
        scene.set_presentation_only(&tree, image, Some(PassiveSemanticRoot));
        scene.set_presentation_only(&tree, button, Some(PassiveSemanticRoot));
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        let image_id = AutomationNodeId(image.as_u64());
        let retained = snapshot.node(image_id).unwrap();
        assert!(!retained.value_settable && !retained.index_scrollable);
        assert!(snapshot.node(AutomationNodeId(button.as_u64())).is_none());

        metadata.set_excluded(true);
        assert!(
            scene
                .automation_snapshot(&tree, root)
                .unwrap()
                .node(image_id)
                .is_none()
        );
        metadata.set_excluded(false);
        scene.set_presentation_only(&tree, parent, Some(PaintOnly));
        assert!(
            scene
                .automation_snapshot(&tree, image)
                .unwrap()
                .nodes
                .is_empty()
        );
        assert!(
            scene
                .automation_snapshot(&tree, root)
                .unwrap()
                .node(image_id)
                .is_none()
        );
    }

    #[test]
    fn active_focus_scope_exposes_only_the_modal_semantic_subtree() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        let dialog_button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();
        tree.set_children(dialog, &[dialog_button]).unwrap();

        let mut scene = Scene::default();
        for id in [root, dialog] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [background, dialog_button] {
            register(
                &mut scene,
                id,
                Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
            );
        }
        scene.set_focus_root(root);

        let background_semantics = SemanticsHandle::default();
        background_semantics.set_automation_id("background");
        scene.update_semantics(
            background,
            Some(background_semantics),
            AutomationBounds::new(0.0, 0.0, 20.0, 20.0),
        );
        let dialog_semantics = SemanticsHandle::default();
        dialog_semantics.set_role(SemanticRole::Dialog);
        dialog_semantics.set_modal(true);
        dialog_semantics.set_automation_id("dialog");
        scene.update_semantics(
            dialog,
            Some(dialog_semantics),
            AutomationBounds::new(20.0, 20.0, 200.0, 120.0),
        );
        let button_semantics = SemanticsHandle::default();
        button_semantics.set_automation_id("confirm");
        button_semantics.set_labelled_by([background, dialog]);
        button_semantics.set_described_by([background]);
        button_semantics.set_controls([background, dialog]);
        button_semantics.set_error_message(background);
        scene.update_semantics(
            dialog_button,
            Some(button_semantics),
            AutomationBounds::new(40.0, 80.0, 80.0, 32.0),
        );

        assert!(scene.activate_focus_scope(&tree, dialog, Some(dialog_button), true));
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert!(
            snapshot
                .unique_node_by_automation_id("background")
                .is_none()
        );
        assert_eq!(
            snapshot.roots,
            [snapshot.unique_node_by_automation_id("dialog").unwrap().id]
        );
        assert!(
            snapshot
                .unique_node_by_automation_id("dialog")
                .unwrap()
                .modal
        );
        let confirm = snapshot.unique_node_by_automation_id("confirm").unwrap();
        assert_eq!(
            confirm.labelled_by,
            vec![snapshot.unique_node_by_automation_id("dialog").unwrap().id]
        );
        assert_eq!(
            confirm.controls,
            vec![snapshot.unique_node_by_automation_id("dialog").unwrap().id]
        );
        assert!(confirm.described_by.is_empty());
        assert_eq!(confirm.error_message, None);
    }

    #[test]
    fn snapshot_reads_live_checked_and_disabled_state_without_rebuilding_metadata() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let checkbox = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[checkbox]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        let mut interaction = Interaction::FOCUSABLE | Interaction::ACTIVATABLE;
        interaction.set_enabled(false);
        let interaction = Rc::new(Cell::new(interaction));
        scene.update(
            checkbox,
            Rc::new(Cell::new(NO_BUBBLE)),
            interaction.clone(),
            visible(true),
        );
        let checked = crate::var::StateCell::new(false);
        let indeterminate = crate::var::StateCell::new(true);
        let invalid = crate::var::StateCell::new(true);
        let semantics = SemanticsHandle::default();
        semantics.set_role(SemanticRole::Checkbox);
        semantics.set_automation_id("terms");
        semantics.set_checked(&checked);
        semantics.set_indeterminate(&indeterminate);
        semantics.set_invalid(&invalid);
        semantics.set_value("current");
        semantics.set_value_settable(true);
        scene.update_semantics(
            checkbox,
            Some(semantics),
            AutomationBounds::new(5.0, 6.0, 18.0, 18.0),
        );

        let node = scene
            .automation_snapshot(&tree, root)
            .unwrap()
            .unique_node_by_automation_id("terms")
            .unwrap()
            .clone();
        assert!(node.disabled);
        assert!(!node.invokable && !node.clickable && !node.focusable);
        assert!(!node.value_settable);
        assert_eq!(node.checked, Some(false));
        assert_eq!(node.indeterminate, Some(true));
        assert_eq!(node.invalid, Some(true));

        checked.set(true);
        indeterminate.set(false);
        invalid.set(false);
        let mut enabled = interaction.get();
        enabled.set_enabled(true);
        interaction.set(enabled);
        let node = scene
            .automation_snapshot(&tree, root)
            .unwrap()
            .unique_node_by_automation_id("terms")
            .unwrap()
            .clone();
        assert!(!node.disabled);
        assert!(node.invokable && node.clickable && node.focusable);
        assert!(node.value_settable);
        assert_eq!(node.checked, Some(true));
        assert_eq!(node.indeterminate, Some(false));
        assert_eq!(node.invalid, Some(false));
    }

    #[test]
    fn pressable_only_semantics_are_pointer_capable_but_not_natively_invokable() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let pressable = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[pressable]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, pressable, Interaction::PRESSABLE);
        let semantics = SemanticsHandle::default();
        semantics.set_automation_id("pointer-only");
        scene.update_semantics(
            pressable,
            Some(semantics),
            AutomationBounds::new(0.0, 0.0, 20.0, 20.0),
        );

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        let node = snapshot
            .unique_node_by_automation_id("pointer-only")
            .unwrap();
        assert!(node.clickable);
        assert!(!node.invokable);
    }

    #[test]
    fn expansion_state_is_actionable_only_with_an_explicit_invocation_contract() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let disclosure = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[disclosure]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, disclosure, Interaction::ACTIVATABLE);
        let semantics = SemanticsHandle::default();
        semantics.set_automation_id("disclosure");
        semantics.set_expanded(false);
        scene.update_semantics(
            disclosure,
            Some(semantics.clone()),
            AutomationBounds::new(0.0, 0.0, 20.0, 20.0),
        );

        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert!(!snapshot.nodes[0].expandable);

        semantics.set_expansion_action(true);
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert!(snapshot.nodes[0].expandable);
    }
    #[test]
    fn text_input_focus_follows_semantic_ancestry_without_blocking_other_controls() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let editor = tree.new_leaf(Default::default()).unwrap();
        let text = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[editor]).unwrap();
        tree.set_children(editor, &[text]).unwrap();
        let mut scene = Scene::default();
        let metadata = SemanticsHandle::default();
        metadata.set_role(SemanticRole::TextField);
        scene.update_semantics(editor, Some(metadata.clone()), AutomationBounds::default());
        assert!(scene.focus_is_text_input(&tree, Some(text)));
        assert!(scene.focus_is_text_input(&tree, Some(editor)));
        assert!(!scene.focus_is_text_input(&tree, Some(root)));
        assert!(!scene.focus_is_text_input(&tree, None));
        metadata.set_role(SemanticRole::EditableComboBox);
        assert!(scene.focus_is_text_input(&tree, Some(text)));
        metadata.set_role(SemanticRole::Button);
        assert!(!scene.focus_is_text_input(&tree, Some(text)));
    }
    #[test]
    fn field_relationships_follow_live_sources_and_only_published_targets() {
        use crate::var::{State, StateCell};
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let field = tree.new_leaf(Default::default()).unwrap();
        let label = tree.new_leaf(Default::default()).unwrap();
        let other_label = tree.new_leaf(Default::default()).unwrap();
        let error = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[label, field, other_label, error])
            .unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        let error_meta = SemanticsHandle::default();
        for id in [label, other_label, error] {
            register(&mut scene, id, Interaction::NONE);
            let meta = if id == error {
                error_meta.clone()
            } else {
                SemanticsHandle::default()
            };
            meta.set_role(if id == error {
                SemanticRole::Alert
            } else {
                SemanticRole::Label
            });
            scene.update_semantics(id, Some(meta), AutomationBounds::default());
        }
        register(&mut scene, field, Interaction::EDITABLE);
        let labels = State::new(vec![
            label,
            label,
            field,
            ElementId::new(99999),
            other_label,
        ]);
        let readonly = StateCell::new(false);
        let multiline = StateCell::new(true);
        let meta = SemanticsHandle::default();
        meta.set_labelled_by(&labels);
        meta.set_described_by([error]);
        meta.set_error_message(error);
        meta.set_read_only(&readonly);
        meta.set_multiline(&multiline);
        scene.update_semantics(field, Some(meta.clone()), AutomationBounds::default());
        let s = scene.automation_snapshot(&tree, root).unwrap();
        let field_id = AutomationNodeId(field.as_u64());
        let node = s.node(field_id).unwrap();
        assert_eq!(
            node.labelled_by,
            vec![
                AutomationNodeId(label.as_u64()),
                AutomationNodeId(other_label.as_u64())
            ]
        );
        assert_eq!(node.described_by, vec![AutomationNodeId(error.as_u64())]);
        assert_eq!(node.error_message, Some(AutomationNodeId(error.as_u64())));
        assert_eq!(node.read_only, Some(false));
        assert_eq!(node.multiline, Some(true));
        labels.set(vec![other_label]);
        readonly.set(true);
        multiline.set(false);
        error_meta.set_excluded(true);
        let s = scene.automation_snapshot(&tree, root).unwrap();
        let node = s.node(field_id).unwrap();
        assert_eq!(
            node.labelled_by,
            vec![AutomationNodeId(other_label.as_u64())]
        );
        assert!(node.described_by.is_empty());
        assert_eq!(node.error_message, None);
        assert_eq!(node.read_only, Some(true));
        assert_eq!(node.multiline, Some(false));
        scene.update(
            other_label,
            Rc::new(Cell::new(NO_BUBBLE)),
            Rc::new(Cell::new(Interaction::NONE)),
            visible(false),
        );
        let s = scene.automation_snapshot(&tree, root).unwrap();
        assert!(s.node(field_id).unwrap().labelled_by.is_empty());
        meta.clear_labelled_by();
        meta.clear_described_by();
        meta.clear_error_message();
        meta.clear_read_only();
        meta.clear_multiline();
        let s = scene.automation_snapshot(&tree, root).unwrap();
        let node = s.node(field_id).unwrap();
        assert!(node.labelled_by.is_empty());
        assert!(node.described_by.is_empty());
        assert_eq!(node.error_message, None);
        assert_eq!(node.read_only, None);
        assert_eq!(node.multiline, None);
    }
    #[test]
    fn controls_relations_follow_live_sources_and_filter_hidden_self_stale_and_duplicate_targets() {
        use crate::var::State;
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let button = tree.new_leaf(Default::default()).unwrap();
        let panel = tree.new_leaf(Default::default()).unwrap();
        let other = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[button, panel, other]).unwrap();
        let mut scene = Scene::default();
        for id in [root, button, panel, other] {
            register(&mut scene, id, Interaction::NONE);
        }
        for id in [panel, other] {
            let meta = SemanticsHandle::default();
            meta.set_role(SemanticRole::Group);
            scene.update_semantics(id, Some(meta), AutomationBounds::default());
        }
        let targets = State::new(vec![panel, panel, button, ElementId::new(99999), other]);
        let meta = SemanticsHandle::default();
        meta.set_role(SemanticRole::Button);
        meta.set_controls(&targets);
        scene.update_semantics(button, Some(meta.clone()), AutomationBounds::default());
        let key = AutomationNodeId(button.as_u64());
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert_eq!(
            snapshot.node(key).unwrap().controls,
            vec![
                AutomationNodeId(panel.as_u64()),
                AutomationNodeId(other.as_u64())
            ]
        );
        targets.set(vec![other, panel]);
        scene.update(
            panel,
            Rc::new(Cell::new(NO_BUBBLE)),
            Rc::new(Cell::new(Interaction::NONE)),
            visible(false),
        );
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert_eq!(
            snapshot.node(key).unwrap().controls,
            vec![AutomationNodeId(other.as_u64())]
        );
        meta.clear_controls();
        assert!(
            scene
                .automation_snapshot(&tree, root)
                .unwrap()
                .node(key)
                .unwrap()
                .controls
                .is_empty()
        );
    }

    #[test]
    fn disabled_layout_ancestors_disable_descendant_semantic_actions_and_values() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let layout = tree.new_leaf(Default::default()).unwrap();
        let input = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[layout]).unwrap();
        tree.set_children(layout, &[input]).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        let parent = Rc::new(Cell::new(Interaction::NONE));
        scene.update(
            layout,
            Rc::new(Cell::new(NO_BUBBLE)),
            parent.clone(),
            visible(true),
        );
        register(
            &mut scene,
            input,
            Interaction::EDITABLE | Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
        );
        let meta = SemanticsHandle::default();
        meta.set_role(SemanticRole::TextField);
        meta.set_value_settable(true);
        scene.update_semantics(input, Some(meta), AutomationBounds::default());
        for enabled in [true, false, true] {
            let mut flags = parent.get();
            flags.set_enabled(enabled);
            parent.set(flags);
            let snapshot = scene.automation_snapshot(&tree, root).unwrap();
            let node = snapshot.node(AutomationNodeId(input.as_u64())).unwrap();
            assert_eq!(node.disabled, !enabled);
            assert_eq!(node.focusable, enabled);
            assert_eq!(node.clickable, enabled);
            assert_eq!(node.invokable, enabled);
            assert_eq!(node.value_settable, enabled);
            // A modal/subtree snapshot must retain disabled ancestry outside its traversal root.
            let subtree = scene.automation_snapshot(&tree, input).unwrap();
            assert_eq!(subtree.nodes[0].disabled, !enabled);
        }
    }
    #[test]
    fn semantic_disabling_inherits_across_subtree_roots_but_preserves_native_focus_policy() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let layout = tree.new_leaf(Default::default()).unwrap();
        let radio = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[layout]).unwrap();
        tree.set_children(layout, &[radio]).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, layout, Interaction::NONE);
        register(
            &mut scene,
            radio,
            Interaction::FOCUSABLE | Interaction::ACTIVATABLE,
        );
        let disabled = crate::var::StateCell::new(true);
        let parent = SemanticsHandle::default();
        parent.set_disabled(&disabled);
        scene.update_semantics(root, Some(parent.clone()), AutomationBounds::default());
        let child = SemanticsHandle::default();
        child.set_role(SemanticRole::RadioButton);
        child.set_disabled(false);
        child.set_value_settable(true);
        scene.update_semantics(radio, Some(child), AutomationBounds::default());
        for blocked in [true, false, true] {
            disabled.set(blocked);
            for traversal in [root, radio] {
                let snapshot = scene.automation_snapshot(&tree, traversal).unwrap();
                let node = snapshot.node(AutomationNodeId(radio.as_u64())).unwrap();
                assert_eq!(node.disabled, blocked);
                assert!(node.focusable);
                assert_eq!(node.invokable, !blocked);
                assert_eq!(node.clickable, !blocked);
                assert_eq!(node.value_settable, !blocked);
            }
        }
        parent.clear_disabled();
        disabled.set(true);
        assert!(!scene.automation_snapshot(&tree, radio).unwrap().nodes[0].disabled);
    }
    #[test]
    fn popup_and_multiselectable_snapshot_facts_do_not_infer_roles_or_input_actions() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        let metadata = SemanticsHandle::default();
        let multiple = crate::var::StateCell::new(true);
        metadata.set_has_popup(crate::semantics::SemanticPopup::Dialog);
        metadata.set_multiselectable(&multiple);
        scene.update_semantics(root, Some(metadata.clone()), AutomationBounds::default());
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        let node = &snapshot.nodes[0];
        assert_eq!(node.role, SemanticRole::Generic);
        assert_eq!(
            node.has_popup,
            Some(crate::semantics::SemanticPopup::Dialog)
        );
        assert_eq!(node.multiselectable, Some(true));
        assert!(!node.expandable && !node.focusable && !node.invokable);
        multiple.set(false);
        assert_eq!(
            scene.automation_snapshot(&tree, root).unwrap().nodes[0].multiselectable,
            Some(false)
        );
        metadata.set_role(SemanticRole::ListBox);
        metadata.clear_has_popup();
        metadata.clear_multiselectable();
        let snapshot = scene.automation_snapshot(&tree, root).unwrap();
        assert_eq!(snapshot.nodes[0].has_popup, None);
        assert_eq!(snapshot.nodes[0].multiselectable, None);
        assert_eq!(snapshot.nodes[0].role, SemanticRole::ListBox);
    }
}
