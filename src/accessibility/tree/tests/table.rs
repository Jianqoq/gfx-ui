use super::*;
use crate::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    macros::component,
    prelude::*,
    semantics::{SemanticTablePart, SemanticTableSource, TableCellPosition},
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};

#[component(hierarchy:root { table { group { headings { column } first { row_header data { nested { nested_row { nested_data } } } } second { after hidden } } } orphan })]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    table: Rect,
    #[child]
    group: Rect,
    #[child]
    headings: Rect,
    #[child]
    column: Rect,
    #[child]
    first: Rect,
    #[child]
    row_header: Rect,
    #[child]
    data: Rect,
    #[child]
    nested: Rect,
    #[child]
    nested_row: Rect,
    #[child]
    nested_data: Rect,
    #[child]
    second: Rect,
    #[child]
    after: Rect,
    #[child]
    hidden: Rect,
    #[child]
    orphan: Rect,
}

fn id(widget: &impl Widget) -> AutomationNodeId {
    AutomationNodeId(widget.id().as_u64())
}

fn cell(row: usize, column: usize, row_span: usize, column_span: usize) -> SemanticTablePart {
    SemanticTablePart::Cell(TableCellPosition {
        row,
        column,
        row_span,
        column_span,
    })
}

fn declare(element: &mut Rect, role: SemanticRole, part: SemanticTablePart) {
    element.semantic_role(role);
    element.semantics_handle().set_table_part(part);
}

#[test]
fn table_topology_publishes_spans_header_targets_and_native_coordinates() {
    use SemanticRole::{Cell, ColumnHeader, Row, RowGroup, RowHeader, Table};
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(400.0)).height(px(240.0));
        fixture.group.semantic_role(RowGroup);
        declare(
            &mut fixture.table,
            Table,
            SemanticTablePart::Table {
                rows: 3,
                columns: 3,
            },
        );
        declare(&mut fixture.headings, Row, SemanticTablePart::Row(0));
        declare(&mut fixture.first, Row, SemanticTablePart::Row(1));
        declare(&mut fixture.second, Row, SemanticTablePart::Row(2));
        fixture.column.semantic_role(ColumnHeader);
        let span = StateCell::new(2);
        let read_span = span.clone();
        fixture
            .column
            .semantics_handle()
            .set_table_part(SemanticTableSource::computed(move || {
                Some(cell(0, 1, 1, read_span.get_val()))
            }));
        declare(&mut fixture.row_header, RowHeader, cell(1, 0, 2, 1));
        declare(&mut fixture.data, Cell, cell(1, 1, 1, 1));
        declare(&mut fixture.after, Cell, cell(2, 1, 1, 2));
        declare(&mut fixture.hidden, Cell, cell(1, 2, 1, 1));
        fixture.hidden.visible(false);
        declare(&mut fixture.orphan, Cell, cell(0, 0, 1, 1));
        declare(
            &mut fixture.nested,
            Table,
            SemanticTablePart::Table {
                rows: 1,
                columns: 1,
            },
        );
        fixture.nested_row.semantic_role(Row);
        declare(&mut fixture.nested_data, Cell, cell(0, 0, 1, 1));
        fixture.data.semantics_handle().set_name("Balance");

        let outer = id(fixture.table.as_ref());
        let second = id(fixture.second.as_ref());
        let row_header = id(fixture.row_header.as_ref());
        let column = id(fixture.column.as_ref());
        let after = id(fixture.after.as_ref());
        let data = id(fixture.data.as_ref());
        let nested = id(fixture.nested.as_ref());
        let nested_data = id(fixture.nested_data.as_ref());
        let hidden = id(fixture.hidden.as_ref());
        let orphan = id(fixture.orphan.as_ref());
        let snapshot = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 240.)).unwrap();
        let table = snapshot.table(outer).unwrap();
        assert_eq!((table.row_count(), table.column_count()), (3, 3));
        assert_eq!(table.cell_at(2, 0).unwrap().id, row_header);
        assert_eq!(table.cell_at(2, 2).unwrap().id, after);
        assert_eq!(table.cell_at(0, 2).unwrap().id, column);
        assert!(table.cell_at(1, 2).is_none());
        assert!(table.cell_at(usize::MAX, 0).is_none());
        assert_eq!(table.row_headers(2).collect::<Vec<_>>(), [row_header]);
        assert_eq!(table.column_headers(2).collect::<Vec<_>>(), [column]);
        assert_eq!(snapshot.table_cell(data).unwrap().0, outer);
        assert_eq!(snapshot.table_cell(nested_data).unwrap().0, nested);
        assert!(snapshot.table_cell(orphan).is_none());
        assert!(snapshot.table_cell(hidden).is_none());
        assert_eq!(snapshot.table_row_index(second), Some(2));

        let size = SurfaceSizes::from_physical((400, 240), 1.).unwrap();
        let native = build_tree(&snapshot, "Positions", size);
        let grid = &native.nodes[&node_id(outer)];
        assert_eq!(grid.row_count(), Some(3));
        assert_eq!(grid.column_count(), Some(3));
        let cell = &native.nodes[&node_id(after)];
        assert_eq!(cell.row_index(), Some(2));
        assert_eq!(cell.column_index(), Some(1));
        assert_eq!(cell.row_span(), Some(1));
        assert_eq!(cell.column_span(), Some(2));
        assert_eq!(native.nodes[&node_id(second)].row_index(), Some(2));
        assert_eq!(native.nodes[&node_id(data)].label(), Some("Balance"));
        assert!(native.nodes[&node_id(data)].labelled_by().is_empty());

        span.set(1);
        fixture.after.semantics_handle().clear_table_part();
        let changed = settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 240.)).unwrap();
        assert!(
            changed
                .table(outer)
                .unwrap()
                .column_headers(2)
                .next()
                .is_none()
        );
        assert!(changed.table_cell(after).is_none());
        assert!(changed.node(after).is_some());
        for invalid in [0, usize::MAX] {
            span.set(invalid);
            let invalid_snapshot =
                settled_semantic_snapshot(fixture.as_mut(), ctx, (400., 240.)).unwrap();
            assert!(invalid_snapshot.node(column).is_some());
            assert!(invalid_snapshot.table_cell(column).is_none());
        }
        let mut bridge = AccessibilityTree::default();
        bridge.update(&snapshot, "Positions", size);
        let changes = bridge.update(&changed, "Positions", size);
        let after = changes
            .nodes
            .iter()
            .find(|(id, _)| *id == node_id(after))
            .unwrap();
        assert_eq!(after.1.column_span(), None);
    });
}
