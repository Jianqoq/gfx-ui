use super::*;
use std::cell::Cell;

#[test]
fn sparse_updates_do_not_clone_rows_and_publish_one_precise_journal() {
    struct Row(i32);
    let rows = KeyedList::new((0..1000).map(|key| (key, Row(key)))).unwrap();
    let model = rows.model();
    let first = model.row_token(0);
    let changed = model.row_token(42);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let _watch = model.watch_changes(move |change| {
        count.set(count.get() + 1);
        assert!(!change.is_structural());
        assert_eq!(
            change
                .updates()
                .map(|(index, row)| (index, row.0))
                .collect::<Vec<_>>(),
            [(42, 42), (900, 900)]
        );
    });
    rows.apply([
        ListPatch::Update {
            key: 42,
            value: Row(7),
        },
        ListPatch::Update {
            key: 900,
            value: Row(8),
        },
    ])
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(model.row_token(0), first);
    assert_ne!(model.row_token(42), changed);
    assert_eq!(rows.get_ref()[42].0, 7);
}

#[test]
fn invalid_batches_leave_values_keys_revisions_and_notifications_unchanged() {
    let rows = KeyedList::new([(1, "a"), (2, "b")]).unwrap();
    let before = rows.model().row_token(0);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let _watch = rows.model().watch(move || count.set(count.get() + 1));
    for patches in [
        vec![
            ListPatch::Update {
                key: 1,
                value: "changed",
            },
            ListPatch::Remove { key: 99 },
        ],
        vec![
            ListPatch::Remove { key: 1 },
            ListPatch::Insert {
                index: 1,
                key: 2,
                value: "duplicate",
            },
        ],
        vec![ListPatch::Insert {
            index: 3,
            key: 3,
            value: "outside",
        }],
        vec![ListPatch::Move { key: 1, to: 2 }],
    ] {
        assert!(rows.apply(patches).is_err());
    }
    assert_eq!(&*rows.get_ref(), &["a", "b"]);
    assert_eq!(rows.index_of(&1), Some(0));
    assert_eq!(rows.model().row_token(0), before);
    assert_eq!(calls.get(), 0);
    assert_eq!(
        KeyedList::new([(1, "a"), (1, "b")]).err(),
        Some(ListError::DuplicateKey)
    );
}

#[test]
fn sequential_structural_edits_follow_the_same_surviving_keys() {
    let rows = KeyedList::new([(1, "a"), (2, "b"), (3, "c")]).unwrap();
    let original = rows.model().row_token(1);
    let mapping = Rc::new(RefCell::new(Vec::new()));
    let output = mapping.clone();
    let _watch = rows.model().watch_changes(move |change| {
        *output.borrow_mut() = (0..3).map(|index| change.follow_index(index)).collect();
    });
    rows.apply([
        ListPatch::Insert {
            index: 0,
            key: 4,
            value: "d",
        },
        ListPatch::Move { key: 2, to: 0 },
        ListPatch::Remove { key: 1 },
        ListPatch::Update { key: 3, value: "C" },
    ])
    .unwrap();
    assert_eq!(&*rows.get_ref(), &["b", "d", "C"]);
    assert_eq!(
        &*mapping.borrow(),
        &[(None, true), (Some(0), false), (Some(2), true)]
    );
    assert_eq!(rows.model().row_token(0), original);
    assert_eq!(rows.key_at(0), Some(2));
    assert_eq!(rows.index_of(&3), Some(2));
}

#[test]
fn noops_and_removed_then_reinserted_keys_have_explicit_identity_semantics() {
    let rows = KeyedList::new([(1, 10)]).unwrap();
    let original = rows.model().row_token(0);
    assert!(!rows.apply([]).unwrap());
    assert!(!rows.apply([ListPatch::Move { key: 1, to: 0 }]).unwrap());
    rows.apply([
        ListPatch::Remove { key: 1 },
        ListPatch::Insert {
            index: 0,
            key: 1,
            value: 20,
        },
    ])
    .unwrap();
    assert_ne!(original, rows.model().row_token(0));
}

#[test]
fn projected_tokens_follow_order_and_plain_vectors_always_reset() {
    let rows = KeyedList::new([(1, 10), (2, 20)]).unwrap();
    let order = State::new(vec![1, 0]);
    let view = rows.model().project(&order);
    assert_eq!(
        view.row_token(0).unwrap().identity(),
        rows.model().row_token(1).unwrap().identity()
    );
    order.set(vec![0, 1]);
    assert_eq!(
        view.row_token(0).unwrap().identity(),
        rows.model().row_token(0).unwrap().identity()
    );
    let ordinary = State::new(vec![10]);
    let source = ListModel::from(&ordinary);
    let _watch = source.watch_changes(|change| assert!(change.is_reset()));
    ordinary.update(|values| values[0] = 20);
    assert!(!source.has_stable_keys());
}

#[test]
fn reentrant_updates_deliver_one_contiguous_combined_journal() {
    let rows = KeyedList::new([(1, 0)]).unwrap();
    let nested = rows.clone();
    let _first = rows.model().watch(move || {
        if nested.get_ref()[0] == 1 {
            nested.replace(1, 2).unwrap();
        }
    });
    let edits = Rc::new(RefCell::new(Vec::new()));
    let seen = edits.clone();
    let _second = rows.model().watch_changes(move |change| {
        assert!(!change.is_reset());
        seen.borrow_mut().push(
            change
                .updates()
                .map(|(_, value)| *value)
                .collect::<Vec<_>>(),
        );
    });
    rows.replace(1, 1).unwrap();
    assert_eq!(&*edits.borrow(), &[vec![0, 1]]);
    assert_eq!(rows.get_ref()[0], 2);
    let previous = Rc::downgrade(rows.journal.borrow().history.front().unwrap());
    rows.replace(1, 3).unwrap();
    assert_eq!(&*edits.borrow(), &[vec![0, 1], vec![2]]);
    assert!(
        previous.upgrade().is_none(),
        "caught-up history must retire"
    );
}

#[test]
fn projected_binding_revision_changes_when_source_index_changes_for_the_same_key() {
    let rows = KeyedList::new([(10, 10), (20, 20)]).unwrap();
    let inner_order = State::new(vec![0, 1]);
    let inner = rows.model().project(&inner_order);
    let outer_order = State::new(vec![0, 1]);
    let outer = inner.project(&outer_order);
    let original = outer.row_token(0);
    inner_order.set(vec![1, 0]);
    outer_order.set(vec![1, 0]);
    assert_ne!(
        outer.row_token(0),
        original,
        "a reused grid row must rebind its changed source index even when the stable key is unchanged"
    );
}

#[test]
fn range_splice_is_atomic_and_preserves_only_surviving_row_lifetimes() {
    let rows = KeyedList::new([(0, "a"), (1, "b"), (2, "c"), (3, "d")]).unwrap();
    let model = rows.model();
    let first = model.row_token(0);
    let replaced = model.row_token(1);
    let last = model.row_token(3);
    let mappings = Rc::new(RefCell::new(Vec::new()));
    let output = mappings.clone();
    let _watch = model.watch_changes(move |change| {
        output.borrow_mut().push(
            (0..4)
                .map(|index| change.follow_index(index))
                .collect::<Vec<_>>(),
        );
    });
    assert!(!rows.splice(1..1, []).unwrap());
    for (range, values) in [
        (1..2, vec![(3, "duplicate")]),
        (1..2, vec![(8, "x"), (8, "y")]),
        (4..5, vec![]),
        (std::ops::Range { start: 3, end: 2 }, vec![]),
    ] {
        assert!(rows.splice(range, values).is_err());
        assert_eq!(rows.get_ref().as_slice(), ["a", "b", "c", "d"]);
        assert!(mappings.borrow().is_empty());
    }
    rows.splice(1..3, [(1, "new-b"), (8, "new-x"), (9, "new-y")])
        .unwrap();
    assert_eq!(
        rows.get_ref().as_slice(),
        ["a", "new-b", "new-x", "new-y", "d"]
    );
    assert_eq!(model.row_token(0), first);
    assert_eq!(model.row_token(4), last);
    assert_ne!(model.row_token(1), replaced);
    assert_eq!(
        mappings.borrow()[0],
        [
            (Some(0), false),
            (None, true),
            (None, true),
            (Some(4), false)
        ]
    );
    assert_eq!(rows.index_of(&8), Some(2));
    assert_eq!(rows.index_of(&2), None);
    rows.splice(0..5, []).unwrap();
    assert!(rows.get_ref().is_empty());
    rows.splice(0..0, [(3, "again")]).unwrap();
    assert_eq!(rows.index_of(&3), Some(0));
}

#[test]
fn range_splice_journals_remain_contiguous_under_batching_and_reentry() {
    let rows = KeyedList::new([(0, 0), (1, 1), (2, 2)]).unwrap();
    let model = rows.model();
    let reentrant = rows.clone();
    let once = Rc::new(Cell::new(false));
    let ran = once.clone();
    let _first = model.watch(move || {
        if !ran.replace(true) {
            reentrant.splice(0..0, [(5, 5)]).unwrap();
        }
    });
    let followed = Rc::new(RefCell::new(Vec::new()));
    let output = followed.clone();
    let _second = model.watch_changes(move |change| {
        assert!(!change.is_reset());
        output.borrow_mut().push(change.remap_index(2));
    });
    super::super::batch(|| {
        rows.splice(1..2, [(3, 3), (4, 4)]).unwrap();
        rows.replace(0, 7).unwrap();
    });
    assert_eq!(rows.get_ref().as_slice(), [5, 7, 3, 4, 2]);
    assert_eq!(*followed.borrow(), [Some(4)]);
}
