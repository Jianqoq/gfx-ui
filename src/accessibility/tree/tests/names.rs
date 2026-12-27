//! Native platform properties must preserve the semantic relationship contract.
use super::*;

#[test]
fn text_field_placeholder_preserves_the_named_control_and_raw_value() {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        prelude::px,
        testing::{settled_semantic_snapshot, with_build_context},
        var::State,
    };

    with_build_context(|ctx| {
        let mut editor = Rect::build(ctx).unwrap();
        let value = State::new(String::new());
        editor
            .width(px(200.))
            .height(px(40.))
            .semantic_role(SemanticRole::TextField)
            .accessible_name("Verification code")
            .semantic_value(&value);
        let semantics = editor.semantics_handle();
        let id = editor.id();
        let surface = SurfaceSizes::from_physical((200, 40), 1.).unwrap();
        for (text, placeholder) in [
            ("", Some("Enter six digits")),
            ("21", Some("Enter six digits")),
            ("", Some("Enter the new code")),
            ("", None),
        ] {
            value.set(text.to_owned());
            if let Some(placeholder) = placeholder {
                semantics.set_placeholder(placeholder);
            } else {
                semantics.clear_placeholder();
            }
            let snapshot = settled_semantic_snapshot(editor.as_mut(), ctx, (200., 40.)).unwrap();
            let control = snapshot.node(AutomationNodeId(id.as_u64())).unwrap();
            assert_eq!(control.placeholder.as_deref(), placeholder);
            assert_eq!(control.name.as_deref(), Some("Verification code"));
            assert_eq!(control.value, Some(AutomationValue::Text(text.to_owned())));

            let published = build_tree(&snapshot, "Placeholder regression", surface);
            let node = &published.nodes[&NodeId(id.as_u64())];
            assert_eq!(node.placeholder(), placeholder.filter(|_| text.is_empty()));
            assert_eq!(node.label(), Some("Verification code"));
            assert_eq!(node.value(), Some(text));
        }
    });
}

fn snapshot(group: AutomationNode, labels: Vec<AutomationNode>) -> AutomationSnapshot {
    let mut roots = vec![group.id];
    roots.extend(labels.iter().map(|n| n.id));
    let mut nodes = vec![group];
    nodes.extend(labels);
    AutomationSnapshot {
        roots,
        nodes,
        ..Default::default()
    }
}

#[test]
fn root_label_references_take_precedence_over_fallback_and_empty_explicit_names() {
    for fallback in [Some("Group fallback"), Some(""), None] {
        let mut group = semantic_node(1, SemanticRole::Group);
        group.name = fallback.map(str::to_owned);
        group.labelled_by = vec![AutomationNodeId(2)];
        let mut label = semantic_node(2, SemanticRole::Generic);
        label.name = Some("Allocation".into());
        let published = build_tree(
            &snapshot(group, vec![label]),
            "Test",
            SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
        );
        let group = &published.nodes[&NodeId(1)];
        assert_eq!(group.labelled_by(), &[NodeId(2)]);
        // AccessKit consumes a direct label before following labelled_by. Publishing both
        // lets even an empty fallback suppress the source's stronger label relationship.
        assert_eq!(
            group.label(),
            Some("Allocation"),
            "Native resolved name must follow the stronger relation"
        );
    }
}

#[test]
fn native_table_cells_publish_names_from_visible_content_with_author_precedence() {
    use crate::{
        build::Widget,
        elements::{Rect, Text},
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
        var::State,
    };

    #[component(hierarchy:root { cell { text action hidden } external })]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        cell: Rect,
        #[child]
        text: Text,
        #[child]
        action: Rect,
        #[child]
        hidden: Text,
        #[child]
        external: Rect,
    }

    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(320.)).height(px(160.));
        let semantics = fixture.cell.semantics_handle();
        semantics.set_name_from_descendant_text(true);
        let text = State::new("Symbol".to_owned());
        fixture.text.text(&text);
        fixture.action.semantic_role(SemanticRole::Button);
        fixture.action.semantics_handle().set_name("Sort");
        fixture
            .hidden
            .visible(false)
            .text("Not displayed".to_owned());
        let reference = fixture.external.semantics_handle();
        fixture.external.semantic_role(SemanticRole::Label);
        reference.set_name("Referenced label");
        let reference_id = fixture.external.id();
        let cell = NodeId(fixture.cell.id().as_u64());
        let size = SurfaceSizes::from_physical((320, 160), 1.).unwrap();
        let native = |widget: &mut Fixture, ctx: &mut crate::build::BuildContext| {
            let snapshot = settled_semantic_snapshot(widget, ctx, (320., 160.)).unwrap();
            build_tree(&snapshot, "Table cell names", size)
        };

        for role in [
            SemanticRole::RowHeader,
            SemanticRole::ColumnHeader,
            SemanticRole::Cell,
        ] {
            semantics.set_role(role);
            let tree = native(fixture.as_mut(), ctx);
            assert_eq!(tree.nodes[&cell].label(), Some("Symbol Sort"));
            assert!(tree.nodes[&cell].labelled_by().is_empty());
        }
        text.set("Asset".to_owned());
        let tree = native(fixture.as_mut(), ctx);
        assert_eq!(tree.nodes[&cell].label(), Some("Asset Sort"));
        semantics.set_name("Explicit name");
        semantics.set_labelled_by([reference_id]);
        let tree = native(fixture.as_mut(), ctx);
        assert_eq!(tree.nodes[&cell].label(), Some("Referenced label"));
        reference.set_name(" ");
        let tree = native(fixture.as_mut(), ctx);
        assert_eq!(tree.nodes[&cell].label(), Some("Explicit name"));
        semantics.clear_name();
        let tree = native(fixture.as_mut(), ctx);
        assert_eq!(tree.nodes[&cell].label(), Some("Asset Sort"));
    });
}

#[test]
fn an_enclosing_cell_reads_a_nested_tables_name_without_its_rows() {
    let mut cell = semantic_node(1, SemanticRole::Cell);
    cell.name = None;
    cell.children = vec![
        AutomationNodeId(2),
        AutomationNodeId(3),
        AutomationNodeId(4),
    ];
    let mut before = semantic_node(2, SemanticRole::Label);
    before.parent = Some(cell.id);
    before.name = Some("Before".into());
    let mut table = semantic_node(3, SemanticRole::Table);
    table.parent = Some(cell.id);
    table.name = None;
    table.children = vec![AutomationNodeId(5), AutomationNodeId(6)];
    let mut after = semantic_node(4, SemanticRole::Label);
    after.parent = Some(cell.id);
    after.name = Some("After".into());
    let mut caption = semantic_node(5, SemanticRole::Caption);
    caption.parent = Some(table.id);
    caption.name = Some("Nested caption".into());
    let mut row = semantic_node(6, SemanticRole::Row);
    row.parent = Some(table.id);
    row.name = Some("Nested data".into());
    let mut reference = semantic_node(7, SemanticRole::Label);
    reference.name = Some(" ".into());
    let mut snapshot = AutomationSnapshot {
        roots: vec![cell.id, reference.id],
        nodes: vec![cell, before, table, after, caption, row, reference],
        ..Default::default()
    };
    let size = SurfaceSizes::from_physical((320, 160), 1.).unwrap();
    let resolved = |snapshot: &AutomationSnapshot| {
        build_tree(snapshot, "Table cell names", size).nodes[&NodeId(1)]
            .label()
            .unwrap()
            .to_owned()
    };
    assert_eq!(resolved(&snapshot), "Before Nested caption After");
    snapshot.nodes[2].name = Some("Nested table name".into());
    snapshot.nodes[2].labelled_by = vec![AutomationNodeId(7)];
    assert_eq!(resolved(&snapshot), "Before Nested table name After");
    snapshot.nodes[6].name = Some("Referenced table name".into());
    assert_eq!(resolved(&snapshot), "Before Referenced table name After");
    snapshot.nodes[2].name = None;
    snapshot.nodes[2].labelled_by.clear();
    snapshot.nodes[4].visible = false;
    assert_eq!(resolved(&snapshot), "Before After");
}

#[test]
fn table_reads_its_first_visible_caption_as_name_or_description() {
    let mut table = semantic_node(1, SemanticRole::Table);
    table.name = None;
    table.children = vec![
        AutomationNodeId(2),
        AutomationNodeId(3),
        AutomationNodeId(4),
    ];
    let mut first = semantic_node(2, SemanticRole::Caption);
    first.name = None;
    first.parent = Some(table.id);
    first.children = vec![AutomationNodeId(5)];
    let mut second = semantic_node(3, SemanticRole::Caption);
    second.parent = Some(table.id);
    second.name = Some("Secondary report".into());
    let mut row = semantic_node(4, SemanticRole::Row);
    row.parent = Some(table.id);
    row.name = Some("Unrelated row".into());
    let mut text = semantic_node(5, SemanticRole::Label);
    text.parent = Some(first.id);
    text.name = Some("Account balances".into());
    let mut authored = semantic_node(6, SemanticRole::Label);
    authored.name = Some("Reviewed by finance".into());
    let mut snapshot = AutomationSnapshot {
        roots: vec![table.id, authored.id],
        nodes: vec![table, first, second, row, text, authored],
        ..Default::default()
    };
    let size = SurfaceSizes::from_physical((600, 400), 1.).unwrap();
    let native = |snapshot: &AutomationSnapshot| build_tree(snapshot, "Test", size);
    let table = &native(&snapshot).nodes[&NodeId(1)];
    assert_eq!(table.label(), Some("Account balances"));
    assert_eq!(table.description(), None);
    assert!(table.labelled_by().is_empty());

    snapshot.nodes[0].name = Some("Balance sheet".into());
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].label(), Some("Balance sheet"));
    assert_eq!(
        tree.nodes[&NodeId(1)].description(),
        Some("Account balances")
    );

    snapshot.nodes[0].described_by = vec![AutomationNodeId(6)];
    let tree = native(&snapshot);
    assert_eq!(
        tree.nodes[&NodeId(1)].description(),
        Some("Reviewed by finance")
    );
    snapshot.nodes[0].described_by.clear();
    snapshot.nodes[0].labelled_by = vec![AutomationNodeId(6)];
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].label(), Some("Reviewed by finance"));
    assert_eq!(
        tree.nodes[&NodeId(1)].description(),
        Some("Account balances")
    );

    snapshot.nodes[5].name = Some(" ".into());
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].label(), Some("Balance sheet"));
    assert_eq!(
        tree.nodes[&NodeId(1)].description(),
        Some("Account balances")
    );
    snapshot.nodes[0].described_by = vec![AutomationNodeId(6)];
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].description(), None);

    snapshot.nodes[0].name = None;
    snapshot.nodes[0].labelled_by.clear();
    snapshot.nodes[0].described_by.clear();
    snapshot.nodes[4].name = Some(" ".into());
    let tree = native(&snapshot);
    assert!(tree.nodes[&NodeId(1)].label().is_none_or(str::is_empty));
    assert_eq!(tree.nodes[&NodeId(1)].description(), None);
    snapshot.nodes[1].visible = false;
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].label(), Some("Secondary report"));
    let mut published = AccessibilityTree::default();
    published.update(&snapshot, "Test", size);
    snapshot.nodes[2].name = Some("Updated report".into());
    let update = published.update(&snapshot, "Test", size);
    let updated_table = update
        .nodes
        .iter()
        .find(|(id, _)| *id == NodeId(1))
        .expect("A caption change must republish the existing table");
    assert_eq!(updated_table.1.label(), Some("Updated report"));

    snapshot.nodes[0].children = vec![AutomationNodeId(4)];
    let tree = native(&snapshot);
    assert_eq!(tree.nodes[&NodeId(1)].label(), None);
    assert_eq!(tree.nodes[&NodeId(1)].description(), None);
}

#[test]
fn description_relationships_publish_real_native_help_and_follow_target_text_updates() {
    let mut group = semantic_node(1, SemanticRole::Group);
    group.name = Some("Risk".into());
    group.described_by = vec![AutomationNodeId(2), AutomationNodeId(3)];
    let mut first = semantic_node(2, SemanticRole::Generic);
    first.name = Some("Choose allocation.".into());
    let mut second = semantic_node(3, SemanticRole::Label);
    second.name = Some("Percent of account.".into());
    let mut source = snapshot(group, vec![first, second]);
    let size = SurfaceSizes::from_physical((600, 400), 1.).unwrap();
    let mut tree = AccessibilityTree::default();
    let initial = tree.update(&source, "Test", size);
    let root = &initial
        .nodes
        .iter()
        .find(|(id, _)| *id == NodeId(1))
        .unwrap()
        .1;
    assert_eq!(root.described_by(), &[NodeId(2), NodeId(3)]);
    assert_eq!(
        root.description(),
        Some("Choose allocation. Percent of account.")
    );
    assert!(tree.update(&source, "Test", size).nodes.is_empty());

    source.nodes[1].name = Some("Updated allocation.".into());
    let changed = tree.update(&source, "Test", size);
    let root = &changed
        .nodes
        .iter()
        .find(|(id, _)| *id == NodeId(1))
        .expect("Referenced text must republish the unchanged owner")
        .1;
    assert_eq!(
        root.description(),
        Some("Updated allocation. Percent of account.")
    );

    source.nodes[0].described_by.clear();
    let cleared = tree.update(&source, "Test", size);
    let root = &cleared
        .nodes
        .iter()
        .find(|(id, _)| *id == NodeId(1))
        .unwrap()
        .1;
    assert!(root.described_by().is_empty());
    assert_eq!(root.description(), None);
}

#[test]
fn removing_label_relationship_restores_the_explicit_fallback() {
    let mut group = semantic_node(1, SemanticRole::Group);
    group.name = Some("Fallback".into());
    let converted = convert_node(&group, 1.);
    assert_eq!(converted.label(), Some("Fallback"));
    assert!(converted.labelled_by().is_empty());
}

#[test]
fn related_text_chains_and_unnamed_containers_preserve_order() {
    let mut group = semantic_node(1, SemanticRole::Group);
    group.described_by = vec![AutomationNodeId(2), AutomationNodeId(5)];
    let mut alias = semantic_node(2, SemanticRole::Generic);
    alias.name = Some("Wrong fallback".into());
    alias.labelled_by = vec![AutomationNodeId(3)];
    let mut text = semantic_node(3, SemanticRole::Label);
    text.name = Some("Allocation".into());
    let mut container = semantic_node(5, SemanticRole::Generic);
    container.name = None;
    container.children = vec![AutomationNodeId(6)];
    let mut child = semantic_node(6, SemanticRole::Label);
    child.name = Some("Details".into());
    let published = build_tree(
        &snapshot(group, vec![alias, text, container, child]),
        "Test",
        SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
    );
    assert_eq!(
        published.nodes[&NodeId(1)].description(),
        Some("Allocation Details")
    );
    assert_eq!(published.nodes[&NodeId(2)].label(), Some("Allocation"));
}

#[test]
fn related_text_skips_cycles_hidden_targets_and_protects_password_values() {
    let mut group = semantic_node(1, SemanticRole::Group);
    group.described_by = vec![
        AutomationNodeId(2),
        AutomationNodeId(4),
        AutomationNodeId(5),
        AutomationNodeId(6),
    ];
    let mut first = semantic_node(2, SemanticRole::Generic);
    first.labelled_by = vec![AutomationNodeId(3)];
    let mut second = semantic_node(3, SemanticRole::Generic);
    second.labelled_by = vec![AutomationNodeId(2)];
    let mut hidden = semantic_node(4, SemanticRole::Label);
    hidden.name = Some("Hidden text".into());
    hidden.visible = false;
    let mut secret = semantic_node(5, SemanticRole::TextField);
    secret.name = None;
    secret.value = Some(AutomationValue::Text("secret".into()));
    secret.protected = Some(true);
    let mut tail = semantic_node(6, SemanticRole::Label);
    tail.name = Some("Visible".into());
    let expected_mask = convert_node(&secret, 1.).value().unwrap().to_owned();
    let published = build_tree(
        &snapshot(group, vec![first, second, hidden, secret, tail]),
        "Test",
        SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
    );
    let description = published.nodes[&NodeId(1)].description().unwrap();
    assert_eq!(description, format!("{expected_mask} Visible"));
    assert!(!description.contains("secret"));
    assert!(!description.contains("Hidden text"));
}

#[test]
fn deep_related_content_is_iterative_and_unchanged_frames_stay_incremental() {
    let mut group = semantic_node(1, SemanticRole::Group);
    group.described_by = vec![AutomationNodeId(2)];
    let mut nodes = Vec::new();
    for id in 2..10002 {
        let mut node = semantic_node(id, SemanticRole::Generic);
        node.name = None;
        if id < 10001 {
            node.children = vec![AutomationNodeId(id + 1)];
        } else {
            node.name = Some("Tail".into());
        }
        nodes.push(node);
    }
    let source = snapshot(group, nodes);
    let mut tree = AccessibilityTree::default();
    let size = SurfaceSizes::from_physical((600, 400), 1.).unwrap();
    let first = tree.update(&source, "Test", size);
    assert_eq!(
        first
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(1))
            .unwrap()
            .1
            .description(),
        Some("Tail")
    );
    assert!(tree.update(&source, "Test", size).nodes.is_empty());
}

#[test]
fn shared_related_labels_keep_unicode_whitespace_and_do_not_leak_cached_prefixes() {
    let mut owner = semantic_node(1, SemanticRole::Group);
    owner.labelled_by = vec![AutomationNodeId(2), AutomationNodeId(3)];
    owner.described_by = vec![AutomationNodeId(3), AutomationNodeId(2)];
    let mut prefix = semantic_node(2, SemanticRole::Label);
    prefix.name = Some("前缀".into());
    let mut detail = semantic_node(3, SemanticRole::Label);
    detail.name = Some("  café\u{a0}尾部  ".into());
    let mut other = semantic_node(4, SemanticRole::Group);
    other.labelled_by = vec![AutomationNodeId(3)];
    let published = build_tree(
        &snapshot(owner, vec![prefix, detail, other]),
        "Test",
        SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
    );
    assert_eq!(
        published.nodes[&NodeId(1)].label(),
        Some("前缀   café\u{a0}尾部  ")
    );
    assert_eq!(
        published.nodes[&NodeId(1)].description(),
        Some("  café\u{a0}尾部   前缀")
    );
    assert_eq!(
        published.nodes[&NodeId(4)].label(),
        Some("  café\u{a0}尾部  ")
    );
}

#[test]
fn related_text_updates_label_roles_and_clears_an_empty_stronger_reference() {
    let mut owner = semantic_node(1, SemanticRole::Label);
    owner.name = Some("Fallback".into());
    owner.labelled_by = vec![AutomationNodeId(2)];
    let mut empty = semantic_node(2, SemanticRole::Label);
    empty.name = Some(String::new());
    let published = build_tree(
        &snapshot(owner, vec![empty]),
        "Test",
        SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
    );
    assert_eq!(published.nodes[&NodeId(1)].value(), Some(""));
    assert_eq!(published.nodes[&NodeId(1)].label(), None);
    assert_eq!(published.nodes[&NodeId(1)].labelled_by(), &[NodeId(2)]);
}

#[test]
fn a_shared_cycle_does_not_poison_later_owners_or_hide_independent_tail_text() {
    let mut first = semantic_node(1, SemanticRole::Group);
    first.described_by = vec![AutomationNodeId(2), AutomationNodeId(4)];
    let mut left = semantic_node(2, SemanticRole::Group);
    left.labelled_by = vec![AutomationNodeId(3)];
    let mut right = semantic_node(3, SemanticRole::Group);
    right.labelled_by = vec![AutomationNodeId(2), AutomationNodeId(4)];
    let mut tail = semantic_node(4, SemanticRole::Label);
    tail.name = Some("Tail".into());
    let mut second = semantic_node(5, SemanticRole::Group);
    second.described_by = vec![AutomationNodeId(3)];
    let published = build_tree(
        &snapshot(first, vec![left, right, tail, second]),
        "Test",
        SurfaceSizes::from_physical((600, 400), 1.).unwrap(),
    );
    assert_eq!(published.nodes[&NodeId(1)].description(), Some("Tail Tail"));
    assert_eq!(published.nodes[&NodeId(5)].description(), Some("Tail"));
}

#[test]
fn generated_wrapping_label_uses_the_controls_authored_name_in_source_order() {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::*,
        semantics::AssociatedLabelPolicy,
        testing::{settled_semantic_snapshot, with_build_context},
        var::State,
    };

    #[component(hierarchy:label {switch suffix})]
    struct Fixture {
        #[child]
        label: Rect,
        #[child]
        switch: Rect,
        #[child]
        suffix: Rect,
    }

    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.label.width(px(300.)).height(px(80.));
        fixture.label.semantic_role(SemanticRole::Label);
        fixture
            .label
            .semantics_handle()
            .set_name_from_content("Storage");
        fixture
            .label
            .semantics_handle()
            .set_name_from_descendant_text(true);
        fixture
            .suffix
            .semantic_role(SemanticRole::Label)
            .accessible_name("enabled");
        let name = State::new("Device".to_owned());
        let label = fixture.label.id();
        let owner = fixture.switch.id();
        fixture
            .switch
            .semantic_role(SemanticRole::Switch)
            .accessible_name(&name);
        let semantics = fixture.switch.semantics_handle();
        semantics.set_associated_labels([label]);

        let surface = SurfaceSizes::from_physical((300, 80), 1.).unwrap();
        for (policy, authored, child_name, expected) in [
            (
                AssociatedLabelPolicy::GeneratedReference,
                false,
                "Device",
                "Storage Device enabled",
            ),
            (
                AssociatedLabelPolicy::GeneratedReference,
                false,
                "Backup",
                "Storage Backup enabled",
            ),
            (
                AssociatedLabelPolicy::GeneratedReference,
                true,
                "Drive",
                "Storage Drive enabled",
            ),
            (
                AssociatedLabelPolicy::AfterResolvedReferences,
                false,
                "Device",
                "Storage enabled",
            ),
            (
                AssociatedLabelPolicy::NativeFallback,
                false,
                "Device",
                "Device",
            ),
        ] {
            name.set(child_name.to_owned());
            semantics.set_associated_label_policy(policy);
            if authored {
                semantics.set_labelled_by([label]);
            } else {
                semantics.clear_labelled_by();
            }
            let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (300., 80.)).unwrap();
            let node = snapshot.node(AutomationNodeId(owner.as_u64())).unwrap();
            assert_eq!(node.name.as_deref(), Some(child_name));
            let publication = build_tree(&snapshot, "Label origin", surface);
            assert_eq!(
                publication.nodes[&NodeId(owner.as_u64())].label(),
                Some(expected),
                "{policy:?}"
            );
        }
    });
}

#[test]
fn content_label_reads_contained_control_name_in_order_without_following_its_reference() {
    let mut control = semantic_node(1, SemanticRole::Switch);
    control.name = Some("Device".into());
    control.labelled_by = vec![AutomationNodeId(2)];
    control.parent = Some(AutomationNodeId(2));

    let mut label = semantic_node(2, SemanticRole::Label);
    label.name = Some("Storage".into());
    label.children = vec![AutomationNodeId(3), control.id, AutomationNodeId(4)];
    let mut before = semantic_node(3, SemanticRole::Label);
    before.name = Some("for".into());
    before.parent = Some(label.id);
    let mut after = semantic_node(4, SemanticRole::Label);
    after.name = Some("enabled".into());
    after.parent = Some(label.id);

    let mut source = AutomationSnapshot {
        roots: vec![label.id],
        nodes: vec![label, before, control, after],
        ..Default::default()
    };
    source
        .name_sources
        .from_contents
        .insert(AutomationNodeId(2));
    let size = SurfaceSizes::from_physical((600, 400), 1.).unwrap();
    let mut tree = AccessibilityTree::default();
    let first = tree.update(&source, "Test", size);
    let published = |update: &TreeUpdate| {
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(1))
            .unwrap()
            .1
            .label()
            .unwrap()
            .to_owned()
    };
    assert_eq!(published(&first), "Storage for Device enabled");
    assert!(tree.update(&source, "Test", size).nodes.is_empty());

    source.nodes[2].name = Some("Backup".into());
    assert_eq!(
        published(&tree.update(&source, "Test", size)),
        "Storage for Backup enabled"
    );
    source.nodes[3].visible = false;
    assert_eq!(
        published(&tree.update(&source, "Test", size)),
        "Storage for Backup"
    );
    source.name_sources.from_contents.clear();
    source.nodes[0].name = Some("Named archive".into());
    assert_eq!(
        published(&tree.update(&source, "Test", size)),
        "Named archive"
    );
}

#[test]
fn native_button_label_omits_the_button_subtree_before_shared_reference_text_is_cached() {
    let mut owner = semantic_node(1, SemanticRole::Switch);
    owner.name = None;
    owner.labelled_by = vec![AutomationNodeId(2)];
    owner.parent = Some(AutomationNodeId(2));
    owner.children = vec![AutomationNodeId(3)];
    let mut label = semantic_node(2, SemanticRole::Label);
    label.name = Some("Archive".into());
    label.children = vec![owner.id];
    let mut icon = semantic_node(3, SemanticRole::Image);
    icon.name = Some("Cloud".into());
    icon.parent = Some(owner.id);
    let mut reference = semantic_node(4, SemanticRole::Switch);
    reference.labelled_by = vec![label.id];
    let mut source = AutomationSnapshot {
        roots: vec![label.id, reference.id],
        nodes: vec![label, owner, icon, reference],
        ..Default::default()
    };
    source
        .name_sources
        .from_contents
        .insert(AutomationNodeId(2));
    source
        .name_sources
        .label_content_exclusions
        .insert(AutomationNodeId(1));
    let size = SurfaceSizes::from_physical((600, 400), 1.).unwrap();
    let published = build_tree(&source, "Test", size);
    assert_eq!(published.nodes[&NodeId(1)].label(), Some("Archive"));
    assert_eq!(published.nodes[&NodeId(4)].label(), Some("Archive Cloud"));
    source.nodes.rotate_right(1);
    let published = build_tree(&source, "Test", size);
    assert_eq!(published.nodes[&NodeId(1)].label(), Some("Archive"));
    assert_eq!(published.nodes[&NodeId(4)].label(), Some("Archive Cloud"));
}

#[test]
fn associated_label_skips_the_enclosed_control_only_when_naming_that_control() {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
        var::State,
    };

    #[component(hierarchy:root { label { painted_caption suffix editor } reference })]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        label: Rect,
        #[child]
        painted_caption: crate::elements::Text,
        #[child]
        suffix: crate::elements::Text,
        #[child]
        editor: Rect,
        #[child]
        reference: Rect,
    }

    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(320.)).height(px(96.));
        let label = fixture.label.id();
        fixture.label.semantic_role(SemanticRole::Label);
        fixture
            .label
            .semantics_handle()
            .set_name_from_content("Billing");
        fixture
            .label
            .semantics_handle()
            .set_name_from_descendant_text(true);
        fixture
            .painted_caption
            .text("Billing".to_owned())
            .automation_id("painted");
        fixture.suffix.text("name".to_owned());
        fixture
            .painted_caption
            .semantics_handle()
            .set_excluded_from_descendant_text(true);
        let value = State::new("Member".to_owned());
        fixture
            .editor
            .semantic_role(SemanticRole::TextField)
            .semantic_value(&value);
        fixture
            .editor
            .semantics_handle()
            .set_associated_labels([label]);
        fixture
            .reference
            .semantic_role(SemanticRole::Button)
            .semantic_labelled_by([label]);
        let editor = NodeId(fixture.editor.id().as_u64());
        let reference = NodeId(fixture.reference.id().as_u64());
        let size = SurfaceSizes::from_physical((320, 96), 1.).unwrap();
        for current in ["Member", "Owner"] {
            value.set(current.to_owned());
            let source = settled_semantic_snapshot(fixture.as_mut(), ctx, (320., 96.)).unwrap();
            assert_eq!(
                source
                    .node(AutomationNodeId(label.as_u64()))
                    .unwrap()
                    .name
                    .as_deref(),
                Some("Billing")
            );
            assert!(
                source
                    .unique_node_by_automation_id("painted")
                    .unwrap()
                    .visible
            );
            let tree = build_tree(&source, "Associated label", size);
            assert_eq!(tree.nodes[&editor].labelled_by(), &[NodeId(label.as_u64())]);
            assert_eq!(tree.nodes[&editor].label(), Some("Billing name"));
            assert_eq!(tree.nodes[&editor].value(), Some(current));
            let expected = format!("Billing name {current}");
            assert_eq!(tree.nodes[&reference].label(), Some(expected.as_str()));
        }
        fixture.painted_caption.accessible_name("Authored prefix");
        let source = settled_semantic_snapshot(fixture.as_mut(), ctx, (320., 96.)).unwrap();
        let tree = build_tree(&source, "Associated label", size);
        assert_eq!(
            tree.nodes[&editor].label(),
            Some("Billing Authored prefix name")
        );

        fixture.label.accessible_name("Explicit label");
        let source = settled_semantic_snapshot(fixture.as_mut(), ctx, (320., 96.)).unwrap();
        assert!(
            source
                .node(AutomationNodeId(fixture.suffix.id().as_u64()))
                .is_none()
        );
        let tree = build_tree(&source, "Associated label", size);
        assert_eq!(tree.nodes[&editor].label(), Some("Explicit label"));
        assert_eq!(tree.nodes[&reference].label(), Some("Explicit label"));
    });
}

#[test]
fn initially_hidden_content_names_and_descriptions_materialize_without_public_targets() {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
        var::{State, StateCell},
    };

    #[component(hierarchy:root { owner before label { detail } after tooltip fallback })]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        owner: Rect,
        #[child]
        before: Rect,
        #[child]
        label: Rect,
        #[child]
        detail: Rect,
        #[child]
        after: Rect,
        #[child]
        tooltip: Rect,
        #[child]
        fallback: Rect,
    }

    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(440.)).height(px(180.));
        let owner = NodeId(fixture.owner.id().as_u64());
        let label = fixture.label.id();
        let tooltip = fixture.tooltip.id();
        let visible = StateCell::new(false);
        let detail = State::new("Private detail".to_owned());
        fixture
            .label
            .semantic_role(SemanticRole::Label)
            .visible(&visible);
        fixture
            .label
            .semantics_handle()
            .set_name_from_content("Primary label");
        fixture
            .detail
            .semantic_role(SemanticRole::Label)
            .accessible_name(&detail)
            .visible(false);
        fixture.tooltip.visible(false).semantic_value("secret");
        fixture.tooltip.semantics_handle().set_protected(true);
        fixture
            .before
            .semantic_role(SemanticRole::Label)
            .accessible_name("Before");
        fixture
            .after
            .semantic_role(SemanticRole::Label)
            .accessible_name("After");
        fixture
            .fallback
            .semantic_role(SemanticRole::Label)
            .accessible_name("Associated fallback");
        let before = fixture.before.id();
        let after = fixture.after.id();
        let associated = fixture.fallback.id();
        fixture
            .owner
            .semantic_role(SemanticRole::Button)
            .accessible_name("Explicit fallback")
            .semantic_labelled_by([before, label, after, label])
            .semantic_described_by([tooltip]);
        fixture
            .owner
            .semantics_handle()
            .set_associated_labels([associated]);

        let mut tree = AccessibilityTree::default();
        let size = SurfaceSizes::from_physical((440, 180), 1.).unwrap();
        let first = settled_semantic_snapshot(fixture.as_mut(), ctx, (440., 180.)).unwrap();
        assert!(first.node(AutomationNodeId(label.as_u64())).is_none());
        assert!(first.node(AutomationNodeId(tooltip.as_u64())).is_none());
        let publication = tree.update(&first, "Hidden source", size);
        let node = &publication
            .nodes
            .iter()
            .find(|(id, _)| *id == owner)
            .unwrap()
            .1;
        assert_eq!(
            node.labelled_by(),
            &[NodeId(before.as_u64()), NodeId(after.as_u64())]
        );
        assert!(node.described_by().is_empty());
        assert_eq!(
            node.label(),
            Some("Before Primary label Private detail After")
        );
        assert_eq!(node.description(), Some("••••••"));
        assert!(
            publication
                .nodes
                .iter()
                .all(|(id, _)| *id != NodeId(label.as_u64()) && *id != NodeId(tooltip.as_u64()))
        );

        detail.set("Updated detail".to_owned());
        let fresh = settled_semantic_snapshot(fixture.as_mut(), ctx, (440., 180.)).unwrap();
        let changed = tree.update(&fresh, "Hidden source", size);
        let node = &changed.nodes.iter().find(|(id, _)| *id == owner).unwrap().1;
        assert_eq!(
            node.label(),
            Some("Before Primary label Updated detail After")
        );

        visible.set(true);
        let visible_snapshot =
            settled_semantic_snapshot(fixture.as_mut(), ctx, (440., 180.)).unwrap();
        let changed = tree.update(&visible_snapshot, "Hidden source", size);
        let node = &changed.nodes.iter().find(|(id, _)| *id == owner).unwrap().1;
        assert_eq!(node.label(), Some("Before Primary label After"));
        assert_eq!(
            node.labelled_by(),
            &[
                NodeId(before.as_u64()),
                NodeId(label.as_u64()),
                NodeId(after.as_u64())
            ]
        );

        visible.set(false);
        let semantics = fixture.owner.semantics_handle();
        semantics.clear_labelled_by();
        semantics.clear_name();
        semantics.set_associated_labels([before, label, after]);
        semantics.set_associated_labels_fallback(true);
        let source = settled_semantic_snapshot(fixture.as_mut(), ctx, (440., 180.)).unwrap();
        let changed = tree.update(&source, "Hidden source", size);
        let node = &changed.nodes.iter().find(|(id, _)| *id == owner).unwrap().1;
        assert_eq!(node.label(), Some("Before After"));

        semantics.set_labelled_by([label]);
        let source = settled_semantic_snapshot(fixture.as_mut(), ctx, (440., 180.)).unwrap();
        let changed = tree.update(&source, "Hidden source", size);
        let node = &changed.nodes.iter().find(|(id, _)| *id == owner).unwrap().1;
        assert_eq!(node.label(), Some("Primary label Updated detail"));
    });
}

#[test]
fn content_named_buttons_publish_visible_plain_text_as_native_labels() {
    use crate::{
        build::Widget,
        elements::{Rect, Text},
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
        var::State,
    };

    #[component(hierarchy:root { owner { group { first hidden excluded protected } second } outside })]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        owner: Rect,
        #[child]
        group: Rect,
        #[child]
        first: Text,
        #[child]
        hidden: Text,
        #[child]
        excluded: Text,
        #[child]
        protected: Text,
        #[child]
        second: Text,
        #[child]
        outside: Text,
    }

    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(400.)).height(px(180.));
        fixture.owner.semantic_role(SemanticRole::Button);
        let owner = fixture.owner.semantics_handle();
        owner.set_name_from_descendant_text(true);
        let source = State::new("Format".to_owned());
        fixture.first.text(&source);
        fixture.hidden.text("Hidden".to_owned()).visible(false);
        fixture
            .excluded
            .text("Decorative".to_owned())
            .exclude_from_semantics();
        fixture.protected.text("Secret".to_owned()).obscured(true);
        fixture
            .second
            .text(" selection".to_owned())
            .automation_id("caption");
        fixture.outside.text("Outside".to_owned());

        let ids = [
            fixture.owner.id(),
            fixture.first.id(),
            fixture.second.id(),
            fixture.hidden.id(),
            fixture.excluded.id(),
            fixture.protected.id(),
            fixture.outside.id(),
        ]
        .map(|id| NodeId(id.as_u64()));
        let [button, first, second, hidden, excluded, protected, outside] = ids;
        let size = SurfaceSizes::from_physical((400, 180), 1.).unwrap();

        let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 180.)).unwrap();
        let native = build_tree(&snapshot, "Content names", size);
        assert_eq!(native.nodes[&button].children(), &[first, second]);
        assert_eq!(native.nodes[&first].role(), Role::Label);
        assert_eq!(native.nodes[&first].value(), Some("Format"));
        assert_eq!(native.nodes[&second].role(), Role::Label);
        assert_eq!(native.nodes[&second].value(), Some(" selection"));
        for id in [hidden, excluded, protected, outside] {
            assert!(
                !native.nodes.contains_key(&id),
                "unexpected text node {id:?}"
            );
        }

        source.set("Clear".to_owned());
        let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 180.)).unwrap();
        let native = build_tree(&snapshot, "Content names", size);
        assert_eq!(native.nodes[&button].children(), &[first, second]);
        assert_eq!(native.nodes[&first].value(), Some("Clear"));

        owner.set_name("Clear formatting");
        let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 180.)).unwrap();
        let native = build_tree(&snapshot, "Content names", size);
        assert_eq!(native.nodes[&button].label(), Some("Clear formatting"));
        assert!(!native.nodes.contains_key(&first));

        owner.clear_name();
        owner.set_name_from_descendant_text(false);
        let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 180.)).unwrap();
        let native = build_tree(&snapshot, "Content names", size);
        assert_eq!(native.nodes[&button].label(), None);
        assert!(!native.nodes.contains_key(&first));
    });
}
