use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::{
    build::{ElementSetup, Widget},
    testing::{semantic_snapshot, settled_semantic_snapshot, with_build_context},
    var::{State, batch},
};

fn area(ctx: &mut BuildContext) -> Box<ScrollArea<VirtualList<Rect>>> {
    let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
    area.width(px(200.0)).height(px(80.0));
    let controller = area.controller();
    area.content.width(pct(100.0));
    area.content.attach_scroll_area(controller).unwrap();
    area.content.item_height(20.0).unwrap();
    area.content
        .items(&State::new(vec![0; 50]))
        .unwrap()
        .bind_row(|_, _, _, _| Ok(()));
    area
}

#[test]
fn node_retirement_detaches_live_and_already_queued_sources_but_event_teardown_does_not() {
    for (removal, queued) in [
        (0, false),
        (0, true),
        (1, false),
        (1, true),
        (2, false),
        (2, true),
    ] {
        with_build_context(|ctx| {
            let items = State::new(vec![0]);
            let width = StateCell::new(20.0);
            let invalidate = DerivedCell::new(0_u32);
            let measure = StateCell::new(0_u32);
            let mut list = VirtualList::<Rect>::build(ctx).unwrap();
            list.items(&items).unwrap().bind_row(|_, _, _, _| Ok(()));
            list.bind_item_width(&width).unwrap();
            list.watch_invalidate(&invalidate).unwrap();
            list.watch_measurement_invalidate(&measure).unwrap();
            let count = list.item_count.clone();
            let flags = [
                list.items_dirty.clone(),
                list.rows_dirty.clone(),
                list.height_dirty.clone(),
                list.force_bind.clone(),
                list.bg.get_base().get_redraw_signal(),
            ];
            let reset = || flags.iter().for_each(|flag| flag.set(false));
            list.drop_events(ctx).unwrap();
            reset();
            items.set(vec![1, 2]);
            width.set(40.0);
            invalidate.set(1);
            measure.set(1);
            assert_eq!(count.get(), 2);
            assert!(flags.iter().all(|flag| flag.get()));
            let mut retained = Some(list);
            let write = || {
                items.set(vec![1, 2, 3]);
                width.set(60.0);
                invalidate.set(2);
                measure.set(2);
            };
            if queued {
                batch(|| {
                    write();
                    if removal == 0 {
                        retained.as_mut().unwrap().drop_widget(ctx).unwrap();
                    } else if removal == 1 {
                        ctx.remove(retained.as_ref().unwrap().id()).unwrap();
                    } else {
                        drop(retained.take());
                    }
                    reset();
                });
            } else {
                if removal == 0 {
                    retained.as_mut().unwrap().drop_widget(ctx).unwrap();
                } else if removal == 1 {
                    ctx.remove(retained.as_ref().unwrap().id()).unwrap();
                } else {
                    drop(retained.take());
                }
                reset();
                write();
            }
            assert_eq!(count.get(), 2);
            assert!(flags.iter().all(|flag| !flag.get()));
            if let Some(list) = &mut retained {
                assert!(list.items(&items).is_err());
                assert!(list.bind_item_width(&width).is_err());
                assert!(list.watch_invalidate(&invalidate).is_err());
            }
        });
    }
}

#[test]
fn source_replacement_during_notification_retires_the_captured_old_count_update() {
    with_build_context(|ctx| {
        let list = Rc::new(RefCell::new(VirtualList::<Rect>::build(ctx).unwrap()));
        let source = State::new(vec![0]);
        let replacement = State::new(vec![0; 4]);
        let owner = list.clone();
        let _replace = source.watch(move || {
            owner.borrow_mut().items(&replacement).unwrap();
        });
        list.borrow_mut().items(&source).unwrap();
        source.set(vec![0; 2]);
        assert_eq!(list.borrow().item_count(), 4);
    });
}

#[test]
fn pooled_identity_retires_on_removal_destruction_and_failed_cleanup() {
    for (destroy, fail_cleanup) in [(false, false), (true, false), (false, true)] {
        with_build_context(|ctx| {
            let mut area = area(ctx);
            let retained = Rc::new(RefCell::new(Vec::new()));
            let outputs = retained.clone();
            area.content.mount_bound_row(move |ctx, binding, row| {
                outputs.borrow_mut().push(binding.map(|index| index));
                ctx.on_unmount(row.id(), move |_| {
                    anyhow::ensure!(!fail_cleanup, "row cleanup probe failed");
                    Ok(())
                })?;
                Ok(())
            });
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
            let before: Vec<_> = retained.borrow().iter().map(DerivedCell::get_val).collect();
            assert!(before.iter().any(Option::is_some));
            area.drop_events(ctx).unwrap();
            assert_eq!(
                retained
                    .borrow()
                    .iter()
                    .map(DerivedCell::get_val)
                    .collect::<Vec<_>>(),
                before
            );
            if destroy {
                drop(area);
            } else {
                assert_eq!(area.drop_widget(ctx).is_err(), fail_cleanup);
            }
            assert!(
                retained
                    .borrow()
                    .iter()
                    .all(|index| index.get_val().is_none())
            );
        });
    }
}

#[test]
fn invalid_widths_fail_at_their_boundary_without_replacing_the_accepted_policy() {
    with_build_context(|ctx| {
        let mut area = area(ctx);
        for invalid in [f32::NAN, f32::INFINITY, -1.0, 0.0, 0.5] {
            assert!(area.content.item_height(invalid).is_err());
            assert!(area.content.measured_item_height(invalid).is_err());
        }
        assert_eq!(area.content.content_height(), 1000.0);
        area.content.item_width(50.0).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            assert!(area.content.item_width(invalid).is_err());
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
            assert_eq!(area.content.slots[0].row.get_size().0, 50.0);
        }
        for content_only in [false, true] {
            let width = StateCell::new(70.0);
            if content_only {
                area.content.bind_content_width(&width).unwrap();
            } else {
                area.content.bind_item_width(&width).unwrap();
            }
            for invalid in [f32::NAN, f32::INFINITY, -1.0] {
                width.set(invalid);
                assert!(settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).is_err());
                width.set(25.0);
                settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
                assert_eq!(
                    area.content.slots[0].row.get_size().0,
                    if content_only { 200.0 } else { 25.0 }
                );
            }
        }
        area.content.item_width(0.0).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
        assert_eq!(area.content.slots[0].row.get_size().0, 0.0);
    });
}

#[test]
fn only_published_nonempty_viewports_materialize_rows_and_zero_sizes_can_reopen() {
    with_build_context(|ctx| {
        let mut area = area(ctx);
        assert!(area.controller().viewport().is_none());
        area.before_compute_layout(ctx, true).unwrap();
        assert!(
            area.content.slots.is_empty(),
            "an unpublished viewport has no estimated pool"
        );
        for (width, height) in [(200.0, 0.0), (200.0, 80.0), (0.0, 80.0), (200.0, 80.0)] {
            area.width(px(width)).height(px(height));
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
            let viewport = area.controller().viewport().unwrap();
            assert_eq!((viewport.width, viewport.height), (width, height));
            if width == 0.0 || height == 0.0 {
                assert_eq!(area.content.active_row_count, 0);
                assert!(
                    area.content
                        .slots
                        .iter()
                        .all(|slot| slot.binding.index().is_none())
                );
            } else {
                assert!(area.content.active_row_count >= 4 && area.content.active_row_count < 12);
            }
        }
    });
}

#[test]
fn missing_or_mismatched_scroll_owners_are_errors_without_partial_semantic_registration() {
    with_build_context(|ctx| {
        let mut list = VirtualList::<Rect>::build(ctx).unwrap();
        assert!(list.setup_events(ctx, ()).is_err());
        assert!(list.before_compute_layout(ctx, true).is_err());
        let mut target = Rect::build(ctx).unwrap();
        target
            .automation_id("index-owner")
            .width(px(100.0))
            .height(px(100.0));
        assert!(
            list.forward_index_scroll_semantics(ctx, target.as_mut())
                .is_err()
        );
        let snapshot = semantic_snapshot(target.as_mut(), ctx, (100.0, 100.0)).unwrap();
        let target = snapshot
            .unique_node_by_automation_id("index-owner")
            .unwrap();
        assert!(!target.index_scrollable);
        assert_eq!(target.item_count, None);
        let area = area(ctx);
        assert!(list.attach_scroll_area(area.controller()).is_err());
    });
}
