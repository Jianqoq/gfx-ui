use super::*;
use crate::devtools::widgets::scroll_area::ScrollArea;
use gfx_ui::prelude::{pct, px};
use gfx_ui::{
    build::{ElementSetup, Widget},
    testing::{settled_semantic_snapshot, with_build_context},
    var::{State, batch},
};
use std::cell::RefCell;

fn area(ctx: &mut BuildContext) -> Box<ScrollArea<VirtualList<Rect>>> {
    let mut area = ScrollArea::<VirtualList<Rect>>::build(ctx).unwrap();
    area.width(px(200.0)).height(px(80.0));
    let controller = area.controller();
    area.content.width(pct(100.0));
    area.content.attach_scroll_area(controller).unwrap();
    area.content.item_height(20.0).unwrap();
    area.content.bind_items(&State::new(vec![0; 50])).unwrap();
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
            let invalidate = DerivedCell::new(0_u32);
            let mut list = VirtualList::<Rect>::build(ctx).unwrap();
            list.bind_items(&items).unwrap();
            list.watch_invalidate(&invalidate).unwrap();
            let count = list.item_count.clone();
            let flags = [
                list.items_dirty.clone(),
                list.force_bind.clone(),
                list.bg.get_base().get_redraw_signal(),
            ];
            let reset = || flags.iter().for_each(|flag| flag.set(false));
            list.drop_events(ctx).unwrap();
            reset();
            items.set(vec![1, 2]);
            invalidate.set(1);
            assert_eq!(count.get(), 2);
            assert!(flags.iter().all(|flag| flag.get()));
            let mut retained = Some(list);
            let write = || {
                items.set(vec![1, 2, 3]);
                invalidate.set(2);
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
                assert!(list.bind_items(&items).is_err());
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
            owner.borrow_mut().bind_items(&replacement).unwrap();
        });
        list.borrow_mut().bind_items(&source).unwrap();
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
                outputs.borrow_mut().push(binding.clone());
                ctx.on_unmount(row.id(), move |_| {
                    anyhow::ensure!(!fail_cleanup, "row cleanup probe failed");
                    Ok(())
                })?;
                Ok(())
            });
            settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
            let before: Vec<_> = retained
                .borrow()
                .iter()
                .map(VirtualListRowBinding::index)
                .collect();
            assert!(before.iter().any(Option::is_some));
            area.drop_events(ctx).unwrap();
            assert_eq!(
                retained
                    .borrow()
                    .iter()
                    .map(VirtualListRowBinding::index)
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
                    .all(|index| index.index().is_none())
            );
        });
    }
}

#[test]
fn invalid_heights_preserve_the_accepted_height() {
    with_build_context(|ctx| {
        let mut area = area(ctx);
        for invalid in [f32::NAN, f32::INFINITY, -1.0, 0.0, 0.5] {
            assert!(area.content.item_height(invalid).is_err());
        }
        settled_semantic_snapshot(area.as_mut(), ctx, (200.0, 80.0)).unwrap();
        assert_eq!(area.content.bg.get_size().1, 1000.0);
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
        assert!(!list.index_scroll_installed);
        let area = area(ctx);
        assert!(list.attach_scroll_area(area.controller()).is_err());
    });
}
