use super::*;
fn paint_order(host: &mut DynChildren) -> Vec<ElementId> {
    let mut ids = Vec::new();
    assert!(matches!(
        host.host.for_each_paint_child_mut(|child| {
            ids.push(child.id());
            Recording::Continue(())
        }),
        Recording::Continue(())
    ));
    ids
}

#[test]
fn a_presented_foreground_descendant_hits_above_a_later_branch() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(60.)).height(px(40.));
        let raised = Rc::new(Cell::new(None));
        let id = raised.clone();
        host.handle()
            .push_with::<DynChildren, _>(move |branch, _| {
                branch.position(absolute()).width(px(40.)).height(px(40.));
                branch
                    .handle()
                    .push_with::<Rect, _>(move |leaf, ctx| {
                        id.set(Some(leaf.id()));
                        leaf.width(px(30.)).height(px(30.)).scoped_foreground(true);
                        leaf.on_activated(ctx, |_| Ok(()));
                        Ok(())
                    })
                    .map_err(anyhow::Error::from)?;
                Ok(())
            })
            .unwrap();
        host.handle()
            .push_with::<Rect, _>(|peer, ctx| {
                peer.position(absolute()).width(px(40.)).height(px(40.));
                peer.on_activated(ctx, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        crate::testing::settled_semantic_snapshot(host.as_mut(), ctx, (60., 40.)).unwrap();
        // The nested candidate's own child reservation debuts in the next frame.
        crate::testing::settled_semantic_snapshot(host.as_mut(), ctx, (60., 40.)).unwrap();
        let raised = raised.get().unwrap();
        let peer = host.host.children[1].widget.id();
        let mut hit = BoxHitTestResult::new();
        assert!(Widget::hit_test(host.as_ref(), &mut hit, (10., 10.), None).unwrap());
        assert_eq!(hit.entries()[0].target, peer);

        // The compositor publishes the presented targets without reparenting
        // them. The front hit still includes the branch's native event path.
        host.host.foreground_scope = Some(Rc::from([raised]));
        let mut hit = BoxHitTestResult::new();
        assert!(Widget::hit_test(host.as_ref(), &mut hit, (10., 10.), None).unwrap());
        assert_eq!(
            hit.entries()
                .iter()
                .map(|entry| entry.target)
                .collect::<Vec<_>>(),
            [raised, host.host.children[0].widget.id(), host.id()]
        );
        let mut hit = BoxHitTestResult::new();
        assert!(Widget::hit_test(host.as_ref(), &mut hit, (35., 35.), None).unwrap());
        assert_eq!(hit.entries()[0].target, peer);
    });
}
#[test]
fn foreground_changes_paint_and_hit_order_without_mutating_layout_semantics_or_identity() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(80.0)).height(px(40.0));
        let mut keys = Vec::new();
        for name in ["A", "B", "C"] {
            let (key, _) = host
                .handle()
                .push_with::<Rect, _>(move |rect, ctx| {
                    rect.position(absolute())
                        .inset_left(px(0.0))
                        .inset_top(px(0.0))
                        .width(px(40.0))
                        .height(px(40.0))
                        .semantic_role(crate::semantics::SemanticRole::Button)
                        .accessible_name(name);
                    rect.on_activated(ctx, |_| Ok(()));
                    Ok(())
                })
                .unwrap();
            keys.push(key);
        }
        let initial = crate::testing::semantic_snapshot(host.as_mut(), ctx, (80.0, 40.0)).unwrap();
        let ids = paint_order(&mut host);
        let structural = host.child_ids().collect::<Vec<_>>();
        let foreground = StateCell::new(None);
        host.foreground_child(&foreground);
        for (front, expected) in [
            (None, vec![ids[0], ids[1], ids[2]]),
            (Some(keys[0]), vec![ids[1], ids[2], ids[0]]),
            (Some(keys[1]), vec![ids[0], ids[2], ids[1]]),
        ] {
            foreground.set(front);
            assert_eq!(paint_order(&mut host), expected);
            let mut hit = BoxHitTestResult::default();
            assert!(Widget::hit_test(host.as_ref(), &mut hit, (10.0, 10.0), None).unwrap());
            assert_eq!(hit.entries()[0].target, *expected.last().unwrap());
            let snapshot =
                crate::testing::semantic_snapshot(host.as_mut(), ctx, (80.0, 40.0)).unwrap();
            assert_eq!(snapshot.nodes, initial.nodes);
            assert_eq!(host.child_ids().collect::<Vec<_>>(), structural);
        }
        host.clip_children(true);
        assert!(
            !Widget::hit_test(
                host.as_ref(),
                &mut BoxHitTestResult::default(),
                (90.0, 10.0),
                None
            )
            .unwrap()
        );
        host.handle().remove(keys[1]).unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (80.0, 40.0)).unwrap();
        assert_eq!(paint_order(&mut host), [ids[0], ids[2]]);
        let other = DynChildren::build(ctx).unwrap();
        let (foreign, _) = other.handle().push::<Rect>().unwrap();
        foreground.set(Some(foreign));
        assert_eq!(paint_order(&mut host), [ids[0], ids[2]]);
        host.clear_foreground_child();
        assert_eq!(paint_order(&mut host), [ids[0], ids[2]]);
    });
}
#[test]
fn foreground_wakes_paint_only_and_retires_replaced_and_removed_sources() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(50.0)).height(px(50.0));
        let (key, _) = host.handle().push::<Rect>().unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (50.0, 50.0)).unwrap();
        let old = StateCell::new(None);
        let current = StateCell::new(None);
        host.foreground_child(&old);
        host.foreground_child(&current);
        ctx.redraw_signal.set(false);
        old.set(Some(key));
        assert!(!ctx.redraw_signal.get());
        current.set(Some(key));
        assert!(ctx.redraw_signal.get());
        assert!(!host.get_base().is_common_dirty(DynChildren::LAYOUT_DIRTY));
        host.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        current.set(None);
        assert!(!ctx.redraw_signal.get());
    });
}
#[test]
fn a_foreground_callback_copied_before_rebinding_cannot_wake_the_retired_binding() {
    crate::testing::with_build_context(|ctx| {
        let host = Rc::new(RefCell::new(DynChildren::build(ctx).unwrap()));
        let old = StateCell::new(None);
        let current = StateCell::new(None);
        let owner = host.clone();
        let redraw = ctx.redraw_signal.clone();
        let _first = old.watch(move |_| {
            owner.borrow_mut().foreground_child(&current);
            redraw.set(false);
        });
        host.borrow_mut().foreground_child(&old);
        ctx.redraw_signal.set(false);
        old.set(None);
        assert!(
            !ctx.redraw_signal.get(),
            "retired copied callback requested a redundant frame"
        );
    });
}

#[test]
fn committed_child_order_observation_is_atomic_readonly_and_independent_of_presentation() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let order = host.child_order_snapshot();
        assert!(order.get().is_empty());
        let observations = Rc::new(RefCell::new(Vec::new()));
        let out = observations.clone();
        let _watch = order.watch(move |ids| out.borrow_mut().push(ids.to_vec()));
        let (first, _) = host.handle().push::<Rect>().unwrap();
        let (second, _) = host.handle().push::<Rect>().unwrap();
        assert!(order.get().is_empty());
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(order.get(), [first, second]);
        let before = observations.borrow().len();
        let foreground = StateCell::new(Some(first));
        host.foreground_child(&foreground);
        foreground.set(Some(second));
        assert_eq!(observations.borrow().len(), before);
        assert_eq!(order.get(), [first, second]);
        let (_, failed) = host
            .handle()
            .push_with::<Rect, _>(|_, _| Err(anyhow::anyhow!("rejected candidate").into()))
            .unwrap();
        assert!(run_before_layout(host.as_mut(), ctx).is_err());
        assert!(matches!(
            failed.outcome(),
            DynMutationOutcome::Rejected { .. }
        ));
        assert_eq!(order.get(), [first, second]);
        assert_eq!(observations.borrow().len(), before);
        host.handle().move_child(second, 0).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(order.get(), [second, first]);
        host.drop_widget(ctx).unwrap();
        assert!(order.get().is_empty());
        assert!(observations.borrow().last().unwrap().is_empty());
    });
}

#[test]
fn multiple_foreground_layers_keep_identity_logical_order_and_reuse_their_projection() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(80.0)).height(px(40.0));
        let mut keys = Vec::new();
        for name in ["image", "badge A", "content", "badge B"] {
            let (key, _) = host
                .handle()
                .push_with::<Rect, _>(move |rect, ctx| {
                    rect.position(absolute())
                        .width(px(40.0))
                        .height(px(40.0))
                        .accessible_name(name);
                    rect.on_activated(ctx, |_| Ok(()));
                    Ok(())
                })
                .unwrap();
            keys.push(key);
        }
        let initial = crate::testing::semantic_snapshot(host.as_mut(), ctx, (80.0, 40.0)).unwrap();
        let ids = paint_order(&mut host);
        let layers = crate::var::State::new(vec![keys[0], keys[1], keys[3], keys[1]]);
        host.foreground_children(&layers);
        assert_eq!(paint_order(&mut host), [ids[2], ids[0], ids[1], ids[3]]);
        assert_eq!(host.child_ids().collect::<Vec<_>>(), keys);
        let first = host
            .host
            .foreground
            .as_ref()
            .unwrap()
            .indices(&host.host.children, host.host.order_revision)
            .unwrap();
        let same = host
            .host
            .foreground
            .as_ref()
            .unwrap()
            .indices(&host.host.children, host.host.order_revision)
            .unwrap();
        assert!(
            Rc::ptr_eq(&first, &same),
            "stable frames must not allocate another projection"
        );
        let current = crate::testing::semantic_snapshot(host.as_mut(), ctx, (80.0, 40.0)).unwrap();
        assert_eq!(
            initial.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
            current.nodes.iter().map(|n| n.id).collect::<Vec<_>>()
        );
        let mut hit = BoxHitTestResult::default();
        assert!(Widget::hit_test(host.as_ref(), &mut hit, (10.0, 10.0), None).unwrap());
        assert_eq!(hit.entries()[0].target, ids[3]);
        host.handle().remove(keys[3]).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert_eq!(paint_order(&mut host), [ids[2], ids[0], ids[1]]);
        host.handle().move_child(keys[2], 0).unwrap();
        run_before_layout(host.as_mut(), ctx).unwrap();
        layers.set(vec![]);
        assert_eq!(paint_order(&mut host), [ids[2], ids[0], ids[1]]);
    });
}
#[test]
fn multiple_foreground_replacement_retires_old_publications_and_ignores_foreign_ids() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let mut keys = Vec::new();
        for _ in 0..3 {
            keys.push(host.handle().push::<Rect>().unwrap().0);
        }
        run_before_layout(host.as_mut(), ctx).unwrap();
        let ids = paint_order(&mut host);
        let other = DynChildren::build(ctx).unwrap();
        let foreign = other.handle().push::<Rect>().unwrap().0;
        let old = crate::var::State::new(vec![keys[0]]);
        let current = crate::var::State::new(vec![foreign, keys[1]]);
        host.foreground_children(&old);
        host.foreground_children(&current);
        ctx.redraw_signal.set(false);
        old.set(vec![keys[2]]);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(paint_order(&mut host), [ids[0], ids[2], ids[1]]);
        current.set(vec![keys[2]]);
        assert!(ctx.redraw_signal.get());
        assert!(!host.get_base().is_common_dirty(DynChildren::LAYOUT_DIRTY));
        host.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        current.set(vec![]);
        assert!(!ctx.redraw_signal.get());
    });
}

#[test]
fn multiple_foreground_reads_batched_publications_before_deferred_watchers_run() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let a = host.handle().push::<Rect>().unwrap().0;
        let b = host.handle().push::<Rect>().unwrap().0;
        run_before_layout(host.as_mut(), ctx).unwrap();
        let ids = paint_order(&mut host);
        let layers = crate::var::State::new(vec![a]);
        host.foreground_children(&layers);
        assert_eq!(paint_order(&mut host), [ids[1], ids[0]]);
        crate::var::batch(|| {
            layers.set(vec![b]);
            assert_eq!(paint_order(&mut host), [ids[0], ids[1]]);
        });
    });
}
#[test]
fn multiple_foreground_copied_callbacks_cannot_wake_a_replaced_projection() {
    crate::testing::with_build_context(|ctx| {
        let host = Rc::new(RefCell::new(DynChildren::build(ctx).unwrap()));
        let old = crate::var::State::new(vec![]);
        let current = crate::var::State::new(vec![]);
        let owner = host.clone();
        let redraw = ctx.redraw_signal.clone();
        let _first = old.watch(move || {
            owner.borrow_mut().foreground_children(&current);
            redraw.set(false);
        });
        host.borrow_mut().foreground_children(&old);
        ctx.redraw_signal.set(false);
        old.set(vec![]);
        assert!(
            !ctx.redraw_signal.get(),
            "an old copied callback must stay retired"
        );
    });
}

#[test]
fn peer_layers_share_cached_paint_and_hit_order_and_preserve_dynamic_structure() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(80.)).height(px(80.));
        for layer in [20, 10, 20] {
            host.handle()
                .push_with::<Rect, _>(move |r, ctx| {
                    r.position(absolute())
                        .inset(px(0.))
                        .width(px(60.))
                        .height(px(60.));
                    r.paint_layer(layer);
                    r.on_activated(ctx, |_| Ok(()));
                    Ok(())
                })
                .unwrap();
        }
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (80., 80.)).unwrap();
        let structure = host.child_ids().collect::<Vec<_>>();
        let ids: Vec<_> = host.host.children.iter().map(|c| c.widget.id()).collect();
        assert_eq!(paint_order(&mut host), [ids[1], ids[0], ids[2]]);
        let mut hit = BoxHitTestResult::default();
        host.hit_test(&mut hit, (10., 10.), None).unwrap();
        assert_eq!(hit.entries()[0].target, ids[2]);
        let first = host
            .host
            .paint_layers
            .indices(&host.host.children, host.host.order_revision)
            .unwrap();
        let second = host
            .host
            .paint_layers
            .indices(&host.host.children, host.host.order_revision)
            .unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        let promoted = StateCell::new(Some(structure[1]));
        host.foreground_child(&promoted);
        assert_eq!(*paint_order(&mut host).last().unwrap(), ids[1]);
        host.clear_foreground_child();
        assert_eq!(paint_order(&mut host), [ids[1], ids[0], ids[2]]);
        host.handle().remove(structure[0]).unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (80., 80.)).unwrap();
        assert_eq!(paint_order(&mut host), [ids[1], ids[2]]);
    });
}
