use super::*;
use gfx_ui::var::{KeyedList, ListPatch, batch};
use std::cell::Cell;

#[test]
fn missing_projected_source_reports_its_identity_without_replacing_the_height_index() {
    let rows = KeyedList::new([(0, 20.0_f32), (1, 30.0)]).unwrap();
    let order = State::new(vec![0, 1]);
    let positions = State::new(vec![0, 1]);
    let mut source = HeightSource::projected_factory(&rows.model(), &order, &positions)();
    let extents = VirtualExtentIndex::new(20.0);
    let resolve = |view| Ok(rows.get_ref()[order.get_ref()[view]]);
    source
        .sync_precomputed(&extents, 2, &resolve, true)
        .unwrap();

    order.set(vec![1, 2]);
    positions.set(vec![1, 0]);
    let error = source
        .sync_precomputed(&extents, 2, &resolve, false)
        .unwrap_err();
    assert!(format!("{error:#}").contains("source row 2"));
    assert_eq!(extents.item(0), Some((0.0, 20.0)));
    assert_eq!(extents.total(), 50.0);
    assert_eq!(source.precomputed[0].height, 20.0);
    assert!(source.pending.borrow().reset);

    order.set(vec![1, 0]);
    source
        .sync_precomputed(&extents, 2, &resolve, false)
        .unwrap();
    assert_eq!(extents.item(0), Some((0.0, 30.0)));
    assert_eq!(extents.total(), 50.0);
}

#[test]
fn measured_source_identity_survives_sort_move_insert_and_removal() {
    let rows = KeyedList::new([(0, ()), (1, ()), (2, ())]).unwrap();
    let order = State::new(vec![0, 1, 2]);
    let positions = State::new(vec![0, 1, 2]);
    let mut source = HeightSource::projected_factory(&rows.model(), &order, &positions)();
    let extents = VirtualExtentIndex::new(20.0);
    source.sync_measured(&extents, 3, 20.0, true).unwrap();
    let measurements = [(0, 30.0), (1, 50.0), (2, 70.0)];
    extents.apply_measurements(&measurements).unwrap();
    source
        .record_measurements(&extents, &measurements, 20.0)
        .unwrap();
    order.set(vec![2, 1, 0]);
    positions.set(vec![2, 1, 0]);
    source.sync_measured(&extents, 3, 20.0, false).unwrap();
    assert_eq!(extents.item(0), Some((0.0, 70.0)));
    assert_eq!(extents.item(2), Some((120.0, 30.0)));
    batch(|| {
        rows.apply([ListPatch::Move { key: 0, to: 2 }]).unwrap();
        rows.apply([
            ListPatch::Insert {
                index: 0,
                key: 9,
                value: (),
            },
            ListPatch::Remove { key: 1 },
        ])
        .unwrap();
        order.set(vec![0, 1, 2]);
        positions.set(vec![0, 1, 2]);
    });
    source.sync_measured(&extents, 3, 20.0, false).unwrap();
    assert_eq!(extents.item(0), Some((0.0, 20.0)));
    assert_eq!(extents.item(1), Some((20.0, 70.0)));
    assert_eq!(extents.item(2), Some((90.0, 30.0)));
    rows.apply([
        ListPatch::Remove { key: 2 },
        ListPatch::Insert {
            index: 1,
            key: 2,
            value: (),
        },
    ])
    .unwrap();
    source.sync_measured(&extents, 3, 20.0, false).unwrap();
    assert_eq!(
        extents.item(1),
        Some((20.0, 20.0)),
        "reinserted keys have a new lifetime"
    );
}

#[test]
fn indexed_measured_content_is_invalidated_when_its_binding_index_changes() {
    let rows = KeyedList::new([(0, ()), (1, ())]).unwrap();
    let mut source = HeightSource::factory(&rows.model())();
    let extents = VirtualExtentIndex::new(20.0);
    source.sync_measured(&extents, 2, 20.0, true).unwrap();
    extents.apply_measurements(&[(0, 60.0)]).unwrap();
    source
        .record_measurements(&extents, &[(0, 60.0)], 20.0)
        .unwrap();
    rows.apply([ListPatch::Move { key: 0, to: 1 }]).unwrap();
    source.sync_measured(&extents, 2, 20.0, false).unwrap();
    assert_eq!(extents.total(), 40.0);
}

#[test]
fn nonkeyed_sources_recompute_all_heights_after_arbitrary_vector_mutations() {
    let rows = State::new(vec![20.0, 30.0]);
    let mut source = HeightSource::factory(&ListModel::from(&rows))();
    let extents = VirtualExtentIndex::new(20.0);
    let calls = Cell::new(0);
    let resolve = |index| {
        calls.set(calls.get() + 1);
        Ok(rows.get_ref()[index])
    };
    source
        .sync_precomputed(&extents, 2, &resolve, true)
        .unwrap();
    calls.set(0);
    rows.update(|rows| rows[1] = 40.0);
    source
        .sync_precomputed(&extents, 2, &resolve, false)
        .unwrap();
    assert_eq!(calls.get(), 2);
    assert_eq!(extents.total(), 60.0);
    rows.set(vec![]);
    source
        .sync_precomputed(&extents, 0, &resolve, false)
        .unwrap();
    assert_eq!(extents.total(), 0.0);
}

#[test]
fn failed_sparse_resolution_leaves_cache_and_geometry_unchanged_and_can_retry() {
    let rows = KeyedList::new([(0, 20.0_f32), (1, 30.0)]).unwrap();
    let mut source = HeightSource::factory(&rows.model())();
    let extents = VirtualExtentIndex::new(20.0);
    let resolve = |index| Ok(rows.get_ref()[index]);
    source
        .sync_precomputed(&extents, 2, &resolve, true)
        .unwrap();
    rows.replace(1, f32::NAN).unwrap();
    assert!(
        source
            .sync_precomputed(&extents, 2, &resolve, false)
            .is_err()
    );
    assert_eq!(extents.total(), 50.0);
    assert_eq!(source.precomputed[1].height, 30.0);
    rows.replace(1, 50.0).unwrap();
    source
        .sync_precomputed(&extents, 2, &resolve, false)
        .unwrap();
    assert_eq!(extents.total(), 70.0);
}

#[test]
fn projected_input_indices_remain_part_of_data_grid_height_dependencies() {
    // A grid can consume another projected model. Its values are indices, so preserving the
    // ultimate underlying key is insufficient when a height resolver receives a different index.
    let rows = KeyedList::new([(0, ()), (1, ())]).unwrap();
    let inner_order = State::new(vec![0, 1]);
    let items = rows.model().project(&inner_order);
    let order = State::new(vec![0, 1]);
    let positions = State::new(vec![0, 1]);
    let mut source = HeightSource::projected_factory(&items, &order, &positions)();
    let extents = VirtualExtentIndex::new(20.0);
    let resolve = |view| Ok(20.0 + items.get_ref()[order.get_ref()[view]] as f32);
    source
        .sync_precomputed(&extents, 2, &resolve, true)
        .unwrap();
    rows.apply([ListPatch::Move { key: 0, to: 1 }]).unwrap();
    inner_order.set(vec![1, 0]);
    source
        .sync_precomputed(&extents, 2, &resolve, false)
        .unwrap();
    assert_eq!(extents.item(0), Some((0.0, 21.0)));
    assert_eq!(extents.item(1), Some((21.0, 20.0)));
}

#[test]
fn measured_sum_overflow_rolls_back_every_subtree() {
    let extents = VirtualExtentIndex::new(20.0);
    extents.reset_measured(4, 20.0).unwrap();
    assert!(
        extents
            .apply_measurements(&[(0, f32::MAX), (1, f32::MAX)])
            .is_err()
    );
    assert_eq!(extents.total(), 80.0);
    assert_eq!(extents.item(2), Some((40.0, 20.0)));
    assert!(extents.apply_measurements(&[(1, 60.0)]).unwrap());
    assert_eq!(extents.total(), 120.0);
}
