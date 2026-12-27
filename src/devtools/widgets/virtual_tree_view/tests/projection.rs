use super::*;

#[test]
fn incremental_projection_matches_full_flattening_across_nested_edits_and_batches() {
    use crate::devtools::widgets::tree_view::flatten::rebuild_flat_rows;
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(
            (0..12)
                .map(|root| {
                    TreeNode::branch(
                        format!("root-{root}"),
                        (),
                        true,
                        (0..4)
                            .map(|child| {
                                TreeNode::branch(
                                    format!("{root}-{child}"),
                                    (),
                                    true,
                                    (0..3)
                                        .map(|leaf| {
                                            TreeNode::leaf(format!("{root}-{child}-{leaf}"), ())
                                        })
                                        .collect(),
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
        );
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        let mut random = 42u64;
        for step in 0..200 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let source = items.get_ref();
            let root = &source[random as usize % source.len()];
            let child = &root.children[(random >> 8) as usize % root.children.len()];
            gfx_ui::var::batch(|| {
                if step % 3 == 0 {
                    root.set_expanded(!root.is_expanded());
                }
                child.set_expanded(!child.is_expanded());
                root.guide(step % 2 == 0);
                child.guide(step % 5 == 0);
            });
            let mut expected = Vec::new();
            rebuild_flat_rows(&source, 26.0, &mut expected);
            let actual = tree.projection.flat_rows.get_ref();
            assert_eq!(actual.len(), expected.len(), "step {step}");
            for (a, b) in actual.iter().zip(expected.iter()) {
                assert_eq!(
                    (
                        &a.node_id,
                        &a.path,
                        a.meta.depth,
                        a.meta.has_children,
                        a.meta.expanded,
                        &a.meta.guide_columns
                    ),
                    (
                        &b.node_id,
                        &b.path,
                        b.meta.depth,
                        b.meta.has_children,
                        b.meta.expanded,
                        &b.meta.guide_columns
                    ),
                    "step {step}"
                );
            }
        }
    });
}

#[test]
fn guide_changes_touch_only_descendants_and_hidden_nodes_publish_nothing() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![
            TreeNode::branch("root", (), true, vec![TreeNode::leaf("child", ())]),
            TreeNode::leaf("other", ()),
        ]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        let model = tree.projection.flat_rows.model();
        let tokens: Vec<_> = (0..3).map(|i| model.row_token(i)).collect();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let _watch = model.watch(move || count.set(count.get() + 1));
        items.get_ref()[0].guide(false);
        assert_eq!(model.row_token(0), tokens[0]);
        assert_ne!(model.row_token(1), tokens[1]);
        assert_eq!(model.row_token(2), tokens[2]);
        assert_eq!(
            tree.projection.flat_rows.get_ref()[1].meta.guide_columns,
            [false]
        );
        items.get_ref()[0].set_expanded(false);
        calls.set(0);
        items.get_ref()[0].children[0].set_expanded(true);
        items.get_ref()[0].guide(true);
        assert_eq!(calls.get(), 0);
        items.get_ref()[0].set_expanded(true);
        let rows = tree.projection.flat_rows.get_ref();
        assert!(rows[1].meta.expanded);
        assert_eq!(rows[1].meta.guide_columns, [true]);
    });
}

#[test]
fn duplicate_ids_in_collapsed_nodes_are_rejected_and_later_invalid_sources_recover() {
    with_build_context(|ctx| {
        let mut scroll = ScrollArea::<VirtualTreeView<Rect, ()>>::build(ctx).unwrap();
        scroll.width(px(100.0)).height(px(100.0));
        scroll
            .content
            .attach_scroll_area(scroll.controller())
            .unwrap()
            .width(pct(100.0));
        let invalid = || {
            vec![TreeNode::branch(
                "duplicate",
                (),
                false,
                vec![TreeNode::leaf("duplicate", ())],
            )]
        };
        let items = State::new(invalid());
        assert!(scroll.content.items(&items).is_err());
        assert!(scroll.content.projection.flat_rows.get_ref().is_empty());
        items.set(vec![TreeNode::leaf("valid", ())]);
        scroll
            .content
            .items(&items)
            .unwrap()
            .bind_row(|_, _, _, _, _| Ok(()));
        scroll.content.projection.highlighted.set(Some(0));
        items.set(invalid());
        assert_eq!(
            scroll.content.projection.flat_rows.get_ref()[0].node_id,
            "valid"
        );
        assert_eq!(scroll.content.projection.highlighted.get_val(), Some(0));
        assert!(scroll.content.projection.errors.check().is_err());
        assert!(
            scroll
                .content
                .controller()
                .reveal_node("valid", VirtualTreeRevealAlignment::Nearest)
                .is_err()
        );
        for _ in 0..2 {
            assert!(settled_semantic_snapshot(scroll.as_mut(), ctx, (100.0, 100.0)).is_err());
        }
        items.set(vec![TreeNode::leaf("restored", ())]);
        assert_eq!(
            scroll.content.projection.flat_rows.get_ref()[0].node_id,
            "restored"
        );
        scroll.content.projection.errors.check().unwrap();
        settled_semantic_snapshot(scroll.as_mut(), ctx, (100.0, 100.0)).unwrap();
    });
}

#[test]
fn queued_watchers_from_a_replaced_source_cannot_change_the_new_projection() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let old = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("old-child", ())],
        )]);
        tree.items(&old).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        let new = State::new(vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("new-child", ())],
        )]);
        gfx_ui::var::batch(|| {
            old.get_ref()[0].set_expanded(false);
            tree.items(&new).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        });
        assert_eq!(
            tree.projection
                .flat_rows
                .get_ref()
                .iter()
                .map(|row| row.node_id.as_str())
                .collect::<Vec<_>>(),
            ["root", "new-child"]
        );
        old.get_ref()[0].set_expanded(true);
        assert_eq!(tree.projection.flat_rows.get_ref()[1].node_id, "new-child");
    });
}

#[test]
fn row_height_and_shifted_rows_supply_current_absolute_geometry_to_binders() {
    with_build_context(|ctx| {
        let mut scroll = ScrollArea::<VirtualTreeView<Rect, ()>>::build(ctx).unwrap();
        scroll.width(px(160.0)).height(px(200.0));
        scroll.setup_styles(ScrollAreaStyle::default()).unwrap();
        let area = scroll.controller();
        let tree = &mut scroll.content;
        tree.setup_styles(()).unwrap();
        tree.attach_scroll_area(area)
            .unwrap()
            .width(pct(100.0))
            .row_height(20.0)
            .unwrap();
        let items = State::new(vec![
            TreeNode::branch("root", (), false, vec![TreeNode::leaf("child", ())]),
            TreeNode::leaf("tail", ()),
        ]);
        let metadata = Rc::new(RefCell::new(std::collections::HashMap::new()));
        let bound = metadata.clone();
        tree.items(&items)
            .unwrap()
            .bind_row(move |_, index, node, meta, _| {
                bound
                    .borrow_mut()
                    .insert(node.id.clone(), (index, meta.top, meta.row_height));
                Ok(())
            });
        for _ in 0..3 {
            settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 200.0)).unwrap();
        }
        assert_eq!(metadata.borrow()["tail"], (1, 20.0, 20.0));
        items.get_ref()[0].set_expanded(true);
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 200.0)).unwrap();
        assert_eq!(metadata.borrow()["tail"], (2, 40.0, 20.0));
        scroll.content.row_height(30.0).unwrap();
        settled_semantic_snapshot(scroll.as_mut(), ctx, (160.0, 200.0)).unwrap();
        assert_eq!(metadata.borrow()["tail"], (2, 60.0, 30.0));
    });
}

#[test]
fn a_retired_source_callback_in_a_dispatch_snapshot_cannot_restore_the_old_tree() {
    with_build_context(|ctx| {
        let tree = Rc::new(RefCell::new(
            VirtualTreeView::<Rect, ()>::build(ctx).unwrap(),
        ));
        let old = State::new(vec![TreeNode::leaf("old", ())]);
        let new = State::new(vec![TreeNode::leaf("new", ())]);
        // This watcher runs first; NotificationNode's immutable dispatch snapshot still contains
        // the retired tree-source callback afterward, even though its handle was just removed.
        let rebind = tree.clone();
        let next = new.clone();
        let _switch = old.watch(move || {
            rebind
                .borrow_mut()
                .items(&next)
                .unwrap()
                .bind_row(|_, _, _, _, _| Ok(()));
        });
        tree.borrow_mut()
            .items(&old)
            .unwrap()
            .bind_row(|_, _, _, _, _| Ok(()));
        old.set(vec![TreeNode::leaf("retired", ())]);
        assert_eq!(
            tree.borrow().projection.flat_rows.get_ref()[0].node_id,
            "new"
        );
    });
}
