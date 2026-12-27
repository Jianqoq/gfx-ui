use super::*;
use gfx_ui::{
    elements::Rect,
    testing::{layout_node_count, pointer_handler_counts, with_build_context},
};
use std::cell::RefCell;

#[test]
fn replacing_the_mount_configuration_retires_old_rows_before_building_the_new_pool() {
    with_build_context(|ctx| {
        let mut list = VirtualList::<Rect>::build(ctx).unwrap();
        let baseline = layout_node_count(ctx);
        list.mount_bound_row(|ctx, _, row| {
            row.on_hovered(ctx, |_| Ok(()));
            Ok(())
        });
        list.ensure_row_pool(ctx, 2).unwrap();
        let old = list
            .slots
            .iter()
            .map(|slot| slot.row.id())
            .collect::<Vec<_>>();
        let calls = Rc::new(Cell::new(0));
        let mounted = calls.clone();
        list.mount_bound_row(move |_, _, _| {
            mounted.set(mounted.get() + 1);
            Ok(())
        });
        list.reset_row_pool(ctx).unwrap();
        list.ensure_row_pool(ctx, 2).unwrap();
        assert_eq!(calls.get(), 2);
        for id in old {
            assert!(!ctx.tree.has_node(id));
            assert_eq!(pointer_handler_counts(ctx, id).hovered, 0);
        }
        assert_eq!(layout_node_count(ctx), baseline + 2);
    });
}

#[test]
fn pool_growth_failure_keeps_old_pool_and_retires_every_staged_row() {
    with_build_context(|ctx| {
        let mut list = VirtualList::<Rect>::build(ctx).unwrap();
        let baseline = layout_node_count(ctx);
        let fail = Rc::new(Cell::new(true));
        let attempts = Rc::new(Cell::new(0));
        let ids = Rc::new(RefCell::new(Vec::new()));
        let (should_fail, calls, mounted) = (fail.clone(), attempts.clone(), ids.clone());
        list.mount_bound_row(move |ctx, _, row| {
            calls.set(calls.get() + 1);
            mounted.borrow_mut().push(row.id());
            row.on_hovered(ctx, |_| Ok(()));
            if should_fail.get() && calls.get() == 2 {
                return Err(anyhow::anyhow!("second row mount failed").into());
            }
            Ok(())
        });
        assert!(list.ensure_row_pool(ctx, 2).is_err());
        assert!(list.slots.is_empty());
        assert!(list.binding.rows.borrow().is_empty());
        assert_eq!(layout_node_count(ctx), baseline);
        for &id in ids.borrow().iter() {
            assert!(!ctx.tree.has_node(id));
            assert_eq!(pointer_handler_counts(ctx, id).hovered, 0);
        }
        fail.set(false);
        list.ensure_row_pool(ctx, 2).unwrap();
        assert_eq!(list.slots.len(), 2);
        assert_eq!(list.binding.rows.borrow().len(), 2);
        assert_eq!(layout_node_count(ctx), baseline + 2);
    });
}
