use super::*;
use taffy::prelude::TaffyMaxContent;

#[test]
fn content_size_uses_reachable_scroll_overflow_extent() {
    // Taffy clips unreachable leading overflow on a scroll container but preserves
    // it for a visible parent. Both must expose the same positive trailing extents.
    for mode in [taffy::Overflow::Scroll, taffy::Overflow::Visible] {
        let mut tree = LayoutTree::new();
        let mut viewport_style = Style::default();
        viewport_style
            .width
            .set_value(taffy::Dimension::length(100.0));
        viewport_style
            .height
            .set_value(taffy::Dimension::length(100.0));
        viewport_style.overflow_x.set_value(mode);
        viewport_style.overflow_y.set_value(mode);
        let viewport = tree.new_leaf(viewport_style).unwrap();

        let mut child_style = Style::default();
        child_style.position.set_value(taffy::Position::Absolute);
        child_style
            .inset_left
            .set_value(taffy::LengthPercentageAuto::length(-20.0));
        child_style
            .inset_top
            .set_value(taffy::LengthPercentageAuto::length(-30.0));
        child_style.width.set_value(taffy::Dimension::length(250.0));
        child_style
            .height
            .set_value(taffy::Dimension::length(300.0));
        let child = tree.new_leaf(child_style).unwrap();
        tree.set_children(viewport, &[child]).unwrap();

        tree.tree
            .compute_layout(
                viewport.0,
                taffy::Size {
                    width: taffy::AvailableSpace::Definite(100.0),
                    height: taffy::AvailableSpace::Definite(100.0),
                },
            )
            .unwrap();

        let overflow = tree.layout(viewport).unwrap().scrollable_overflow_rect;
        let content = tree.content_size(viewport).unwrap();
        let origin = if mode == taffy::Overflow::Scroll {
            (0.0, 0.0)
        } else {
            (-20.0, -30.0)
        };
        assert_eq!((overflow.left(), overflow.top()), origin);
        assert_eq!((overflow.right(), overflow.bottom()), (230.0, 270.0));
        assert_eq!(content, (230.0, 270.0));
    }
}

#[test]
fn retired_node_read_apis_report_missing_nodes_without_panicking() {
    let mut tree = LayoutTree::new();
    let retired = tree.new_leaf(Style::default()).unwrap();
    tree.remove(retired).unwrap();
    for (name, query) in [
        (
            "layout",
            (|tree: &LayoutTree, id| tree.layout(id).map(|_| ()))
                as fn(&LayoutTree, ElementId) -> anyhow::Result<()>,
        ),
        ("style", |tree: &LayoutTree, id| {
            tree.taffy_style(id).map(|_| ())
        }),
        ("content_size", |tree: &LayoutTree, id| {
            tree.content_size(id).map(|_| ())
        }),
        ("size", |tree: &LayoutTree, id| tree.size(id).map(|_| ())),
        ("visibility", |tree: &LayoutTree, id| {
            tree.get_visible(id).map(|_| ())
        }),
        ("children", |tree: &LayoutTree, id| {
            tree.children(id).map(|_| ())
        }),
        ("dirty", |tree: &LayoutTree, id| {
            tree.is_dirty(id).map(|_| ())
        }),
    ] {
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| query(&tree, retired)));
        assert!(result.is_ok(), "{name} indexed a retired Taffy node");
        assert!(
            result.unwrap().is_err(),
            "{name} fabricated a value for a retired node"
        );
    }
}

#[test]
fn retired_node_parent_query_does_not_index_a_dead_slot() {
    let mut tree = LayoutTree::new();
    let node = tree.new_leaf(Style::default()).unwrap();
    tree.remove(node).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tree.parent(node)));
    assert!(result.is_ok(), "parent lookup indexed a retired Taffy node");
    assert!(result.unwrap().is_err());
}

#[test]
fn borrowed_nodes_share_geometry_and_coherent_ancestry() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[child]).unwrap();
    tree.set_taffy_style(
        child,
        taffy::Style {
            size: taffy::Size {
                width: taffy::Dimension::length(42.0),
                height: taffy::Dimension::length(24.0),
            },
            ..Default::default()
        },
    )
    .unwrap();
    tree.compute_layout(root, taffy::Size::MAX_CONTENT).unwrap();
    let node = tree.node(child).unwrap();
    assert_eq!(node.id(), child);
    assert_eq!(node.size(), (42.0, 24.0));
    assert!(!node.is_dirty());
    assert!(node.is_visible());
    assert!(std::ptr::eq(node.layout(), tree.layout(child).unwrap()));
    assert!(std::ptr::eq(node.style(), tree.taffy_style(child).unwrap()));
    assert_eq!(
        node.ancestors().map(LayoutNode::id).collect::<Vec<_>>(),
        [child, root]
    );
    assert_eq!(
        node.parent().unwrap().child_ids().collect::<Vec<_>>(),
        [child]
    );
    assert!(node.parent().unwrap().parent().is_none());
    assert!(tree.node(ElementId::new(u64::MAX)).is_err());
}

#[test]
fn ancestry_includes_the_root_beyond_the_old_diagnostic_limit() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let mut leaf = root;
    for _ in 0..5000 {
        let child = tree.new_leaf(Style::default()).unwrap();
        tree.add_child(leaf, child).unwrap();
        leaf = child;
    }
    let ancestors = tree
        .node(leaf)
        .unwrap()
        .ancestors()
        .map(LayoutNode::id)
        .collect::<Vec<_>>();
    assert_eq!(ancestors.len(), 5001);
    assert_eq!(ancestors[0], leaf);
    assert_eq!(ancestors[5000], root);
}
