//! Dynamic ownership is a contiguous native child range, not necessarily the final suffix.
use super::*;
use std::cell::Cell;

#[test]
fn static_trailing_children_survive_dynamic_move_replace_remove_and_clear() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let head = Rect::build(ctx).unwrap();
        let tail = Rect::build(ctx).unwrap();
        ctx.tree
            .set_children(host.id(), &[head.id(), tail.id()])
            .unwrap();
        let handle = host.handle();
        let (first, _) = handle.push::<Rect>().unwrap();
        let (second, _) = handle.push::<Rect>().unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        let first_root = host.host.children[0].root_id();
        let second_root = host.host.children[1].root_id();
        // Static composition can append its own trailing child after the managed range.
        ctx.tree
            .set_children(host.id(), &[head.id(), first_root, second_root, tail.id()])
            .unwrap();
        let moved = handle.move_child(second, 0).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert!(matches!(
            moved.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert_eq!(
            ctx.tree.children(host.id()).unwrap(),
            [head.id(), second_root, first_root, tail.id()]
        );
        let (replacement, _) = handle.replace::<Rect>(first).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        let replacement_root = host.host.children[1].root_id();
        assert_eq!(
            ctx.tree.children(host.id()).unwrap(),
            [head.id(), second_root, replacement_root, tail.id()]
        );
        assert!(!ctx.tree.has_node(first_root));
        handle.remove(second).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(host.child_ids().collect::<Vec<_>>(), [replacement]);
        assert_eq!(
            ctx.tree.children(host.id()).unwrap(),
            [head.id(), replacement_root, tail.id()]
        );
        handle.clear().unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(
            ctx.tree.children(host.id()).unwrap(),
            [head.id(), tail.id()]
        );
        assert!(ctx.tree.has_node(head.id()) && ctx.tree.has_node(tail.id()));
        // With no committed dynamic range, the ordinary default remains append-at-end.
        handle.push::<Rect>().unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(
            &ctx.tree.children(host.id()).unwrap()[..2],
            &[head.id(), tail.id()]
        );
    });
}

#[test]
fn separated_or_reordered_managed_roots_reject_before_any_candidate_factory_runs() {
    for reversed in [false, true] {
        crate::testing::with_build_context(|ctx| {
            let mut host = DynChildren::build(ctx).unwrap();
            let separator = Rect::build(ctx).unwrap();
            let handle = host.handle();
            handle.push::<Rect>().unwrap();
            handle.push::<Rect>().unwrap();
            run_before_layout(host.as_mut(), ctx).unwrap();
            let first = host.host.children[0].root_id();
            let second = host.host.children[1].root_id();
            let layout = if reversed {
                vec![second, first, separator.id()]
            } else {
                vec![first, separator.id(), second]
            };
            ctx.tree.set_children(host.id(), &layout).unwrap();
            let factories = Rc::new(Cell::new(0));
            let count = factories.clone();
            let (_, ticket) = handle
                .push_with::<Rect, _>(move |_, _| {
                    count.set(count.get() + 1);
                    Ok(())
                })
                .unwrap();
            let error = run_before_layout(host.as_mut(), ctx).unwrap_err();
            assert!(error.to_string().contains("committed children"));
            assert!(
                matches!(ticket.outcome(), DynMutationOutcome::Rejected { ref error } if error.phase() == DynMutationPhase::Prepare)
            );
            assert_eq!(factories.get(), 0);
            assert_eq!(ctx.tree.children(host.id()).unwrap(), layout);
            assert_eq!(host.len(), 2);
        });
    }
}
