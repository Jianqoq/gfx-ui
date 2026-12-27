use super::*;
use crate::devtools::widgets::scroll_area::{ScrollArea, ScrollAreaStyle};
use gfx_ui::{
    Color,
    build::{ElementSetup, Widget},
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    prelude::{pct, px},
    semantics::SemanticRole,
    testing::{settled_semantic_snapshot, with_build_context},
};

#[test]
fn expansion_reprojects_the_bound_tree_without_replacing_the_source() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        tree.setup_styles(()).unwrap();
        let items = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("child", ())],
        )]);

        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        assert_eq!(tree.projection.flat_rows.get_ref().len(), 2);
        tree.projection.highlighted.set(Some(1));

        items.get_ref()[0].set_expanded(false);
        assert_eq!(tree.projection.flat_rows.get_ref().len(), 1);
        assert_eq!(tree.projection.highlighted.get_val(), Some(0));
        assert!(items.get_ref()[0].is_branch());
    });
}

#[test]
fn source_replacement_rebuilds_the_flat_projection() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("first", ())]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));

        items.set(vec![
            TreeNode::leaf("first", ()),
            TreeNode::leaf("second", ()),
        ]);

        assert_eq!(tree.projection.flat_rows.get_ref().len(), 2);
    });
}

#[test]
fn source_insertion_and_reorder_preserve_highlighted_node_identity() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![
            TreeNode::leaf("first", ()),
            TreeNode::leaf("stable", ()),
            TreeNode::leaf("last", ()),
        ]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        tree.projection.highlighted.set(Some(1));

        items.set(vec![
            TreeNode::leaf("inserted", ()),
            TreeNode::leaf("first", ()),
            TreeNode::leaf("stable", ()),
            TreeNode::leaf("last", ()),
        ]);
        assert_eq!(tree.projection.highlighted.get_val(), Some(2));
        assert_eq!(tree.projection.flat_rows.get_ref()[2].node_id, "stable");

        items.set(vec![
            TreeNode::leaf("stable", ()),
            TreeNode::leaf("inserted", ()),
            TreeNode::leaf("first", ()),
            TreeNode::leaf("last", ()),
        ]);
        assert_eq!(tree.projection.highlighted.get_val(), Some(0));
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "stable");
    });
}

#[test]
fn removing_highlighted_node_moves_to_its_nearest_visible_ancestor() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("first", ()), TreeNode::leaf("removed", ())],
        )]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        tree.projection.highlighted.set(Some(2));

        items.set(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("first", ())],
        )]);

        assert_eq!(tree.projection.highlighted.get_val(), Some(0));
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "root");
    });
}

#[test]
fn removing_highlighted_sibling_does_not_transfer_focus_to_its_replacement_path() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("removed", ()), TreeNode::leaf("shifted", ())],
        )]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        tree.projection.highlighted.set(Some(1));

        items.set(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("shifted", ())],
        )]);

        assert_eq!(tree.projection.highlighted.get_val(), Some(0));
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "root");
    });
}

#[test]
fn semantic_tree_root_is_focusable_not_invokable_and_rows_stay_virtualized() {
    with_build_context(|ctx| {
        let mut scroll = ScrollArea::<VirtualTreeView<Rect, ()>>::build(ctx).unwrap();
        scroll.width(px(160.0)).height(px(52.0));
        scroll.setup_styles(ScrollAreaStyle::default()).unwrap();
        scroll.setup_events(ctx, ()).unwrap();
        let controller = scroll.controller();
        let tree = &mut scroll.content;
        tree.setup_styles(()).unwrap();
        tree.attach_scroll_area(controller.clone())
            .unwrap()
            .width(pct(100.0))
            .row_height(20.0)
            .unwrap()
            .surface_color(Color::BLACK)
            .mount_row(|_, row| {
                row.width(pct(100.0)).color(Color::WHITE);
                Ok(())
            });
        let items = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            (0..99)
                .map(|index| TreeNode::leaf(format!("child-{index}"), ()))
                .collect(),
        )]);
        let bound_rows = Rc::new(RefCell::new(std::collections::HashMap::new()));
        let bound_rows_for_bind = Rc::clone(&bound_rows);
        tree.items(&items)
            .unwrap()
            .bind_row(move |_, _, node, _, row| {
                row.accessible_name(node.id.clone());
                bound_rows_for_bind
                    .borrow_mut()
                    .insert(node.id.clone(), row.id());
                Ok(())
            });
        tree.setup_events(ctx, ()).unwrap();
        tree.focused.set(true);
        tree.projection.highlighted.set(Some(1));

        // The first frame materializes the pool and content extent; the next commits the
        // owning ScrollArea metrics before the far-scroll assertion.
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        let snapshot = settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        let root = snapshot
            .nodes
            .iter()
            .find(|node| node.role == SemanticRole::Tree)
            .expect("virtual tree root semantics");
        assert!(root.focusable);
        assert!(!root.invokable);
        assert_eq!(root.item_count, Some(100));

        let rows: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|node| node.role == SemanticRole::TreeItem)
            .collect();
        assert!(!rows.is_empty());
        assert!(
            rows.len() <= 5,
            "52px viewport plus one-row overscan materialized {} rows",
            rows.len()
        );
        assert_eq!(rows[0].expanded, Some(true));
        assert!(rows[0].expandable);
        assert!(root.active_descendant.is_some_and(|active| {
            snapshot
                .node(active)
                .is_some_and(|node| node.role == SemanticRole::TreeItem)
        }));

        controller
            .vertical_controller()
            .set_offset(1_200.0)
            .unwrap();
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        let scrolled = settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        assert!(controller.offset() > 1_000.0);
        let scrolled_rows: Vec<_> = scrolled
            .nodes
            .iter()
            .filter(|node| node.role == SemanticRole::TreeItem)
            .collect();
        assert!(
            scrolled_rows.len() <= 5,
            "far scroll grew the virtual pool to {} semantic rows",
            scrolled_rows.len()
        );
        assert!(scrolled_rows.iter().any(|row| {
            row.name
                .as_deref()
                .is_some_and(|name| name.starts_with("child-5") || name.starts_with("child-6"))
        }));

        let viewport = controller.viewport().unwrap();
        let point = (viewport.x + 20.0, viewport.y + 30.0);
        let logical_index = ((controller.offset() + 30.0) / 20.0).floor() as usize;
        let expected_node = if logical_index == 0 {
            "root".to_owned()
        } else {
            format!("child-{}", logical_index - 1)
        };
        let expected = *bound_rows
            .borrow()
            .get(&expected_node)
            .expect("logical row at the lower-viewport hit position");
        let mut hit = BoxHitTestResult::new();
        assert!(scroll.hit_test_tree(&mut hit, point, None).unwrap());
        assert_eq!(
            hit.entries().first().map(|entry| entry.target),
            Some(expected)
        );
    });
}

#[test]
fn public_surface_styling_targets_the_private_virtual_list_root() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        tree.surface_color(Color::BLACK);

        assert_eq!(tree.id(), tree.list.bg.id());
    });
}

#[test]
fn external_node_reveal_expands_ancestors_and_bottom_aligns_the_complete_row() {
    with_build_context(|ctx| {
        let mut scroll = ScrollArea::<VirtualTreeView<Rect, ()>>::build(ctx).unwrap();
        scroll.width(px(160.0)).height(px(60.0));
        scroll.setup_styles(ScrollAreaStyle::default()).unwrap();
        scroll.setup_events(ctx, ()).unwrap();
        let area = scroll.controller();
        let tree = &mut scroll.content;
        tree.setup_styles(()).unwrap();
        tree.attach_scroll_area(area.clone())
            .unwrap()
            .width(pct(100.0))
            .row_height(20.0)
            .unwrap()
            .mount_row(|_, row| {
                row.width(pct(100.0));
                Ok(())
            });
        let items = State::new(vec![TreeNode::branch(
            "root",
            (),
            false,
            (0..10)
                .map(|index| TreeNode::leaf(format!("child-{index}"), ()))
                .collect(),
        )]);
        tree.items(&items).unwrap().bind_row(|_, _, node, _, row| {
            row.accessible_name(node.id.clone());
            Ok(())
        });
        let controller = tree.controller();
        tree.setup_events(ctx, ()).unwrap();

        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 60.0)).unwrap();
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 60.0)).unwrap();

        assert!(controller.reveal_node("child-7").unwrap());
        assert!(items.get_ref()[0].is_expanded());
        let revealed = settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 60.0)).unwrap();
        assert_eq!(area.offset(), 120.0);
        assert_eq!(8.0 * 20.0 + 20.0 - area.offset(), 60.0);
        assert!(
            revealed.nodes.iter().any(|node| {
                node.role == SemanticRole::TreeItem && node.name.as_deref() == Some("child-7")
            }),
            "the selected logical row must be materialized in the revealed viewport"
        );

        for (id, expected) in [("child-9", 160.0), ("root", 0.0)] {
            assert!(controller.reveal_node(id).unwrap());
            settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 60.0)).unwrap();
            assert_eq!(area.offset(), expected);
        }
    });
}

#[test]
fn offscreen_expansion_and_hidden_node_changes_do_not_rebind_visible_rows() {
    with_build_context(|ctx| {
        let mut scroll = ScrollArea::<VirtualTreeView<Rect, ()>>::build(ctx).unwrap();
        scroll.width(px(160.0)).height(px(52.0));
        scroll.setup_styles(ScrollAreaStyle::default()).unwrap();
        scroll.setup_events(ctx, ()).unwrap();
        let controller = scroll.controller();
        let tree = &mut scroll.content;
        tree.setup_styles(()).unwrap();
        tree.attach_scroll_area(controller)
            .unwrap()
            .width(pct(100.0))
            .row_height(20.0)
            .unwrap()
            .mount_row(|_, row| {
                row.width(pct(100.0));
                Ok(())
            });
        let items = State::new(
            (0..100)
                .map(|index| {
                    TreeNode::branch(
                        format!("group-{index}"),
                        (),
                        true,
                        vec![TreeNode::leaf(format!("child-{index}"), ())],
                    )
                })
                .collect(),
        );
        let calls = Rc::new(Cell::new(0));
        let bound = calls.clone();
        tree.items(&items)
            .unwrap()
            .bind_row(move |_, _, node, _, row| {
                bound.set(bound.get() + 1);
                row.accessible_name(node.id.clone());
                Ok(())
            });
        for _ in 0..3 {
            settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        }
        calls.set(0);
        items.get_ref()[90].set_expanded(false);
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        assert_eq!(
            calls.get(),
            0,
            "unaffected resident rows must retain their tokens"
        );
        items.get_ref()[90].children[0].set_expanded(true);
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 52.0)).unwrap();
        assert_eq!(
            calls.get(),
            0,
            "hidden nodes must not publish a projection change"
        );
    });
}

#[path = "tests/projection.rs"]
mod projection;

#[path = "tests/failure.rs"]
mod failure;

#[path = "tests/lifecycle.rs"]
mod lifecycle;
