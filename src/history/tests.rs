use super::*;
use crate::var::StateCell;
use std::cell::Cell;

fn delta(state: &StateCell<i32>, amount: i32) -> Edit {
    let undo = state.clone();
    let redo = state.clone();
    Edit::new(
        format!("Add {amount}"),
        move || {
            undo.set(undo.get_val() - amount);
            Ok(())
        },
        move || {
            redo.set(redo.get_val() + amount);
            Ok(())
        },
    )
}

#[test]
fn empty_history_capacity_and_new_branch_have_defined_semantics() {
    let history = History::new(2);
    let value = StateCell::new(0);
    assert!(!history.undo().unwrap());
    assert!(!history.redo().unwrap());
    for n in [1, 2, 3] {
        history.execute(delta(&value, n)).unwrap();
    }
    assert_eq!(history.status().get_ref().undo_depth, 2);
    assert!(history.undo().unwrap());
    assert_eq!(value.get_val(), 3);
    assert!(history.undo().unwrap());
    assert_eq!(value.get_val(), 1);
    assert!(!history.undo().unwrap());
    history.execute(Edit::group("Empty", [])).unwrap();
    assert!(history.can_redo());
    history.execute(delta(&value, 10)).unwrap();
    assert!(!history.can_redo());
    assert_eq!(value.get_val(), 11);
    let zero = History::new(0);
    zero.execute(delta(&value, 2)).unwrap();
    assert_eq!(value.get_val(), 13);
    assert!(!zero.can_undo());
}

#[test]
fn record_does_not_reapply_and_merging_preserves_all_incremental_diffs() {
    let history = History::default();
    let value = StateCell::new(0);
    let gesture = MergeKey::new();
    value.set(2);
    history
        .record(delta(&value, 2).merge_key(&gesture))
        .unwrap();
    value.set(5);
    history
        .record(delta(&value, 3).merge_key(&gesture))
        .unwrap();
    assert_eq!(value.get_val(), 5);
    assert_eq!(history.status().get_ref().undo_depth, 1);
    history.undo().unwrap();
    assert_eq!(value.get_val(), 0);
    history.redo().unwrap();
    assert_eq!(value.get_val(), 5);
    history
        .execute(delta(&value, 4).merge_key(&gesture))
        .unwrap();
    assert_eq!(
        history.status().get_ref().undo_depth,
        2,
        "playback closes a gesture's merge window"
    );
    history
        .execute(delta(&value, 1).merge_key(&MergeKey::new()))
        .unwrap();
    assert_eq!(
        history.status().get_ref().undo_depth,
        3,
        "different opaque keys must never compare equal"
    );
}

#[test]
fn nested_groups_flatten_and_play_in_reverse_then_forward_order() {
    let history = History::default();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let edit = |name| {
        let undo = seen.clone();
        let redo = seen.clone();
        Edit::new(
            name,
            move || {
                undo.borrow_mut().push(("undo", name));
                Ok(())
            },
            move || {
                redo.borrow_mut().push(("redo", name));
                Ok(())
            },
        )
    };
    history
        .execute(Edit::group(
            "All",
            [edit("a"), Edit::group("Inner", [edit("b"), edit("c")])],
        ))
        .unwrap();
    history.undo().unwrap();
    history.redo().unwrap();
    assert_eq!(
        &*seen.borrow(),
        &[
            ("redo", "a"),
            ("redo", "b"),
            ("redo", "c"),
            ("undo", "c"),
            ("undo", "b"),
            ("undo", "a"),
            ("redo", "a"),
            ("redo", "b"),
            ("redo", "c")
        ]
    );
}

#[test]
fn failing_group_rolls_back_completed_work_and_preserves_existing_history() {
    let history = History::default();
    let value = StateCell::new(0);
    history.execute(delta(&value, 1)).unwrap();
    history.undo().unwrap();
    let fail = Edit::new("Fail", || Ok(()), || anyhow::bail!("unavailable"));
    let error = history
        .execute(Edit::group(
            "Group",
            [delta(&value, 2), fail, delta(&value, 3)],
        ))
        .unwrap_err();
    assert!(matches!(
        error,
        HistoryError::Action {
            direction: Direction::Redo,
            ..
        }
    ));
    assert_eq!(value.get_val(), 0);
    assert!(history.can_redo());
    assert!(!history.status().get_ref().poisoned);
    history.redo().unwrap();
    assert_eq!(value.get_val(), 1);
}

#[test]
fn failed_undo_and_redo_restore_their_stack_and_can_be_retried() {
    let history = History::default();
    let value = StateCell::new(0);
    let allow_undo = Rc::new(Cell::new(false));
    let allow_redo = Rc::new(Cell::new(true));
    let (u, r, a, b) = (
        value.clone(),
        value.clone(),
        allow_undo.clone(),
        allow_redo.clone(),
    );
    history
        .execute(Edit::new(
            "Change",
            move || {
                anyhow::ensure!(a.get(), "undo denied");
                u.set(0);
                Ok(())
            },
            move || {
                anyhow::ensure!(b.get(), "redo denied");
                r.set(1);
                Ok(())
            },
        ))
        .unwrap();
    assert!(history.undo().is_err());
    assert_eq!(value.get_val(), 1);
    assert!(history.can_undo());
    allow_undo.set(true);
    history.undo().unwrap();
    assert_eq!(value.get_val(), 0);
    allow_redo.set(false);
    assert!(history.redo().is_err());
    assert_eq!(value.get_val(), 0);
    assert!(history.can_redo());
    allow_redo.set(true);
    history.redo().unwrap();
    assert_eq!(value.get_val(), 1);
}

#[test]
fn failed_rollback_poisoning_requires_application_reconciliation() {
    let history = History::default();
    let value = StateCell::new(0);
    let a = Edit::new("a", || anyhow::bail!("undo a"), || Ok(()));
    let fail_redo = Rc::new(Cell::new(false));
    let flag = fail_redo.clone();
    let (u, r) = (value.clone(), value.clone());
    let b = Edit::new(
        "b",
        move || {
            u.set(0);
            Ok(())
        },
        move || {
            anyhow::ensure!(!flag.get(), "redo b");
            r.set(1);
            Ok(())
        },
    );
    history.execute(Edit::group("group", [a, b])).unwrap();
    fail_redo.set(true);
    assert!(matches!(history.undo(), Err(HistoryError::Rollback { .. })));
    assert_eq!(value.get_val(), 0);
    assert!(history.status().get_ref().poisoned);
    assert!(!history.can_undo());
    assert!(matches!(history.redo(), Err(HistoryError::Poisoned)));
    assert!(matches!(
        history.record(delta(&value, 1)),
        Err(HistoryError::Poisoned)
    ));
    value.set(1);
    history.clear().unwrap();
    assert!(!history.status().get_ref().poisoned);
    assert_eq!(value.get_val(), 1);
    history.execute(delta(&value, 2)).unwrap();
    assert_eq!(value.get_val(), 3);
}

#[test]
fn playback_panic_retains_the_entry_and_releases_busy_ownership() {
    let history = History::default();
    history
        .execute(Edit::new("panic", || panic!("undo"), || Ok(())))
        .unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| history.undo())).is_err());
    assert!(!history.is_busy());
    assert!(history.status().get_ref().poisoned);
    assert_eq!(history.status().get_ref().undo_depth, 1);
    history.clear().unwrap();
    assert!(
        catch_unwind(AssertUnwindSafe(|| history.execute(Edit::new(
            "panic",
            || Ok(()),
            || panic!("redo")
        ))))
        .is_err()
    );
    assert!(!history.is_busy());
    assert!(history.status().get_ref().poisoned);
    history.clear().unwrap();
    assert!(!history.can_undo());
}

#[test]
fn nested_batch_observers_cannot_record_playback_as_new_edits() {
    let history = History::default();
    let value = StateCell::new(0);
    let weak = history.downgrade();
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let _watch = value.watch(move |_| {
        let history = weak.upgrade().unwrap();
        assert!(history.is_busy());
        assert!(matches!(
            history.record(Edit::group("feedback", [])),
            Err(HistoryError::Busy)
        ));
        seen.set(seen.get() + 1);
    });
    batch(|| {
        history.execute(delta(&value, 1)).unwrap();
        assert!(
            !history.is_busy(),
            "a subsequent authored edit may join an outer batch"
        );
        history.execute(delta(&value, 2)).unwrap();
    });
    assert_eq!(count.get(), 1);
    assert_eq!(history.status().get_ref().undo_depth, 2);
    batch(|| {
        history.undo().unwrap();
    });
    assert_eq!(value.get_val(), 1);
    assert_eq!(history.status().get_ref().redo_depth, 1);
    assert!(!history.is_busy());
    assert!(
        catch_unwind(AssertUnwindSafe(|| batch(|| {
            history.redo().unwrap();
            panic!("body");
        })))
        .is_err()
    );
    assert!(!history.is_busy());
    assert_eq!(value.get_val(), 3);
}

#[test]
fn commands_publish_coherent_availability_and_labels_with_application_data() {
    let history = History::default();
    let value = StateCell::new(0);
    let undo = history.undo_command();
    let redo = history.redo_command();
    assert!(!undo.is_enabled());
    assert!(!redo.is_enabled());
    let weak = history.downgrade();
    let (u, r) = (undo.clone(), redo.clone());
    let _watch = value.watch(move |value| {
        let history = weak.upgrade().unwrap();
        let status = history.status().get_ref();
        assert_eq!(u.is_enabled(), status.can_undo());
        assert_eq!(r.is_enabled(), status.can_redo());
        assert_eq!(value, if status.undo_depth == 1 { 2 } else { 0 });
        assert_eq!(
            &*u.label().get_ref(),
            if status.undo_depth == 1 {
                "Undo Add 2"
            } else {
                "Undo"
            }
        );
    });
    history.execute(delta(&value, 2)).unwrap();
    history.undo().unwrap();
    history.redo().unwrap();
    let weak = history.downgrade();
    drop(history);
    assert!(
        weak.upgrade().is_some(),
        "commands keep their document history alive"
    );
    drop(undo);
    drop(redo);
    drop(_watch);
    assert!(weak.upgrade().is_none());
}

#[test]
fn callback_reentry_is_rejected_without_holding_core_borrows() {
    let history = History::default();
    let weak = history.downgrade();
    history
        .execute(Edit::new(
            "reentry",
            || Ok(()),
            move || {
                let history = weak.upgrade().unwrap();
                assert_eq!(history.capacity(), 100);
                assert!(matches!(history.undo(), Err(HistoryError::Busy)));
                assert!(matches!(history.clear(), Err(HistoryError::Busy)));
                Ok(())
            },
        ))
        .unwrap();
    assert!(!history.is_busy());
    assert!(history.can_undo());
}

#[test]
fn retired_captures_drop_after_metadata_and_outside_core_borrows() {
    struct Capture {
        history: WeakHistory,
        dropped: Rc<Cell<bool>>,
    }
    impl Drop for Capture {
        fn drop(&mut self) {
            let history = self.history.upgrade().unwrap();
            assert_eq!(history.capacity(), 0);
            assert_eq!(history.status().get_ref().undo_depth, 0);
            assert!(history.is_busy());
            self.dropped.set(true);
        }
    }
    let history = History::new(0);
    let dropped = Rc::new(Cell::new(false));
    let capture = Capture {
        history: history.downgrade(),
        dropped: dropped.clone(),
    };
    history
        .record(Edit::new(
            "discard",
            move || {
                let _ = &capture;
                Ok(())
            },
            || Ok(()),
        ))
        .unwrap();
    assert!(dropped.get());
}

#[test]
fn observer_panic_releases_deferred_publication_in_an_outer_batch() {
    let history = History::default();
    let value = StateCell::new(0);
    let watch = value.watch(|_| panic!("observer"));
    assert!(
        catch_unwind(AssertUnwindSafe(|| batch(
            || history.execute(delta(&value, 1))
        )))
        .is_err()
    );
    drop(watch);
    assert!(!history.is_busy());
    assert!(history.can_undo());
    let unrelated = StateCell::new(0);
    let weak = history.downgrade();
    let _watch = unrelated.watch(move |_| {
        weak.upgrade()
            .unwrap()
            .record(Edit::group("empty", []))
            .unwrap();
    });
    batch(|| unrelated.set(1));
    history.undo().unwrap();
    assert_eq!(value.get_val(), 0);
}

#[test]
fn rollback_attempts_every_completed_diff_after_an_error() {
    let history = History::default();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let edit = |name, fail: bool| {
        let seen = seen.clone();
        Edit::new(
            name,
            move || {
                seen.borrow_mut().push(name);
                anyhow::ensure!(!fail, "rollback");
                Ok(())
            },
            || Ok(()),
        )
    };
    let error = history
        .execute(Edit::group(
            "group",
            [
                edit("a", false),
                edit("b", true),
                edit("c", false),
                Edit::new("fail", || Ok(()), || anyhow::bail!("action")),
            ],
        ))
        .unwrap_err();
    assert!(matches!(error, HistoryError::Rollback { .. }));
    assert_eq!(&*seen.borrow(), &["c", "b", "a"]);
}

#[test]
fn noops_do_not_block_unrelated_observers_in_an_enclosing_batch() {
    for operation in 0..5 {
        let history = History::default();
        let source = StateCell::new(0);
        let weak = history.downgrade();
        let value = source.clone();
        let _watch = source.watch(move |_| {
            weak.upgrade().unwrap().record(delta(&value, 1)).unwrap();
        });
        batch(|| {
            match operation {
                0 => history.execute(Edit::group("empty", [])),
                1 => history.record(Edit::group("empty", [])),
                2 => history.undo().map(|_| ()),
                3 => history.redo().map(|_| ()),
                _ => history.clear(),
            }
            .unwrap();
            source.set(1);
        });
        assert_eq!(history.status().get_ref().undo_depth, 1);
    }
}
