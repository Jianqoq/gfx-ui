use super::*;

#[test]
fn initial_projection_observers_cannot_drop_a_reentrant_source_replacement() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("first", ())]);
        let replaced = Rc::new(Cell::new(false));
        let source = items.clone();
        let _watch = tree.projection.flat_rows.model().watch(move || {
            if !replaced.replace(true) {
                source.set(vec![TreeNode::leaf("latest", ())]);
            }
        });
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "latest");
        tree.projection.errors.check().unwrap();
    });
}

#[test]
fn invalid_reentrant_initial_source_is_reported_and_can_recover() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("first", ())]);
        let replaced = Rc::new(Cell::new(false));
        let source = items.clone();
        let _watch = tree.projection.flat_rows.model().watch(move || {
            if !replaced.replace(true) {
                source.set(vec![
                    TreeNode::leaf("duplicate", ()),
                    TreeNode::leaf("duplicate", ()),
                ]);
            }
        });
        assert!(tree.items(&items).is_err());
        assert!(tree.projection.errors.check().is_err());
        items.set(vec![TreeNode::leaf("recovered", ())]);
        tree.projection.errors.check().unwrap();
        assert_eq!(tree.projection.flat_rows.get_ref()[0].node_id, "recovered");
    });
}

#[test]
fn controllers_do_not_keep_a_failed_view_alive_and_do_not_require_clone_items() {
    struct NotClone;
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, NotClone>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("valid", NotClone)]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        let controller = tree.controller().clone();
        items.set(vec![
            TreeNode::leaf("duplicate", NotClone),
            TreeNode::leaf("duplicate", NotClone),
        ]);
        assert!(
            controller
                .reveal_node("duplicate", VirtualTreeRevealAlignment::Nearest)
                .is_err()
        );
        drop(tree);
        assert!(
            !controller
                .reveal_node("valid", VirtualTreeRevealAlignment::Nearest)
                .unwrap()
        );
        let mut root = Rect::build(ctx).unwrap();
        settled_semantic_snapshot(root.as_mut(), ctx, (100.0, 100.0)).unwrap();
    });
}

#[test]
fn invalid_row_heights_and_overflowing_content_do_not_change_the_configuration() {
    with_build_context(|ctx| {
        let mut tree = VirtualTreeView::<Rect, ()>::build(ctx).unwrap();
        let items = State::new(vec![TreeNode::leaf("one", ()), TreeNode::leaf("two", ())]);
        tree.items(&items).unwrap().bind_row(|_, _, _, _, _| Ok(()));
        for height in [f32::NAN, f32::INFINITY, -1.0, 0.0, 0.5, f32::MAX] {
            assert!(tree.row_height(height).is_err());
            assert_eq!(tree.projection.row_height.get(), DEFAULT_ROW_HEIGHT);
        }
        tree.row_height(24.0).unwrap();
        assert_eq!(tree.projection.row_height.get(), 24.0);
    });
}
