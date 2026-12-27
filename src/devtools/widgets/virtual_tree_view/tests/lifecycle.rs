use super::*;

#[test]
fn removing_a_retained_tree_retires_its_failed_projection_and_controller() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("accepted", ())]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        let controller = tree.controller();
        items.set(vec![
            TreeNode::leaf("duplicate", ()),
            TreeNode::leaf("duplicate", ()),
        ]);
        assert!(tree.projection.errors.check().is_err());
        tree.drop_events(ctx).unwrap();
        assert!(tree.projection.errors.check().is_err());
        tree.drop_widget(ctx).unwrap();
        tree.projection.errors.check().unwrap();
        assert!(
            !controller
                .reveal_node("accepted", VirtualTreeRevealAlignment::Nearest)
                .unwrap()
        );
        items.set(vec![TreeNode::leaf("later", ())]);
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "accepted");
        assert!(
            tree.items(&items).is_err(),
            "a removed view cannot restart its source"
        );
        let mut remaining = Rect::build(ctx).unwrap();
        settled_semantic_snapshot(remaining.as_mut(), ctx, (40.0, 40.0)).unwrap();
    });
}

#[test]
fn retiring_a_projection_cancels_a_source_callback_already_in_the_dispatch() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("accepted", ())]);
        let projection = tree.projection.clone();
        let _retire = items.watch(move || projection.retire());
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        items.set(vec![
            TreeNode::leaf("duplicate", ()),
            TreeNode::leaf("duplicate", ()),
        ]);
        tree.projection.errors.check().unwrap();
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "accepted");
        let mut remaining = Rect::build(ctx).unwrap();
        settled_semantic_snapshot(remaining.as_mut(), ctx, (40.0, 40.0)).unwrap();
    });
}

#[test]
fn retiring_a_projection_cancels_a_node_callback_already_in_the_dispatch() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let branch = TreeNode::branch("branch", (), false, vec![TreeNode::leaf("child", ())]);
        let expanded = branch.expanded.clone();
        let items = State::new(vec![branch]);
        let projection = tree.projection.clone();
        let _retire = expanded.watch(move |_| projection.retire());
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        expanded.set(true);
        tree.projection.errors.check().unwrap();
        assert_eq!(tree.projection.flat_rows.get_ref().len(), 1);
        assert!(!tree.projection.flat_rows.get_ref()[0].meta.expanded);
    });
}
