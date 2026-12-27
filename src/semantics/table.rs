//! Sparse table coordinates for immutable accessibility and automation snapshots.
use std::{rc::Rc, sync::Arc};

use rustc_hash::FxHashMap;

use super::{AutomationNode, AutomationNodeId, SemanticRole};

/// Zero-based anchor and positive spans in a table's logical order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableCellPosition {
    pub row: usize,
    pub column: usize,
    pub row_span: usize,
    pub column_span: usize,
}

impl TableCellPosition {
    fn fits(self, table: &AutomationTable) -> bool {
        self.row < table.rows
            && self.column < table.columns
            && self.row_span > 0
            && self.column_span > 0
            && self.row_span <= table.rows - self.row
            && self.column_span <= table.columns - self.column
    }

    fn covers_row(self, row: usize) -> bool {
        row.checked_sub(self.row)
            .is_some_and(|offset| offset < self.row_span)
    }

    fn covers_column(self, column: usize) -> bool {
        column
            .checked_sub(self.column)
            .is_some_and(|offset| offset < self.column_span)
    }
}

/// A semantic declaration on a document table, row, or cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticTablePart {
    Table {
        rows: usize,
        columns: usize,
    },
    /// The row's zero-based index in the owning table.
    Row(usize),
    Cell(TableCellPosition),
}

/// A declaration read alongside the element's semantic role when a snapshot is published.
#[derive(Clone)]
pub struct SemanticTableSource(Rc<dyn Fn() -> Option<SemanticTablePart>>);

impl SemanticTableSource {
    /// Provide the current committed position. None withdraws the declaration.
    pub fn computed(read: impl Fn() -> Option<SemanticTablePart> + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> Option<SemanticTablePart> {
        (self.0)()
    }
}

impl From<SemanticTablePart> for SemanticTableSource {
    fn from(part: SemanticTablePart) -> Self {
        Self::computed(move || Some(part))
    }
}

/// A positioned cell with its original semantic identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AutomationTableCell {
    pub id: AutomationNodeId,
    pub position: TableCellPosition,
    pub role: SemanticRole,
}

/// Visible positioned cells in logical row order. Empty slots require no allocation.
#[derive(Clone, Debug, PartialEq)]
pub struct AutomationTable {
    rows: usize,
    columns: usize,
    cells: Vec<AutomationTableCell>,
    row_spans: Vec<usize>,
    row_headers: Vec<usize>,
    column_headers: Vec<usize>,
}

impl AutomationTable {
    pub fn row_count(&self) -> usize {
        self.rows
    }

    pub fn column_count(&self) -> usize {
        self.columns
    }

    /// Return the original cell that owns this slot, including a cell anchored on an earlier row.
    pub fn cell_at(&self, row: usize, column: usize) -> Option<&AutomationTableCell> {
        if row >= self.rows || column >= self.columns {
            return None;
        }
        let start = self.cells.partition_point(|cell| cell.position.row < row);
        let end = self.cells.partition_point(|cell| cell.position.row <= row);
        self.cells[start..end]
            .iter()
            .rev()
            .find(|cell| cell.position.covers_column(column))
            .or_else(|| {
                self.row_spans
                    .iter()
                    .rev()
                    .map(|&index| &self.cells[index])
                    .find(|cell| {
                        cell.position.covers_row(row) && cell.position.covers_column(column)
                    })
            })
    }

    /// Return distinct row headers occupying this logical row, including spanning headers.
    pub fn row_headers(&self, row: usize) -> impl Iterator<Item = AutomationNodeId> + '_ {
        self.row_headers.iter().filter_map(move |&index| {
            let cell = &self.cells[index];
            cell.position.covers_row(row).then_some(cell.id)
        })
    }

    /// Return distinct column headers occupying this logical column, including spanning headers.
    pub fn column_headers(&self, column: usize) -> impl Iterator<Item = AutomationNodeId> + '_ {
        self.column_headers.iter().filter_map(move |&index| {
            let cell = &self.cells[index];
            cell.position.covers_column(column).then_some(cell.id)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AutomationTables {
    pub(crate) tables: FxHashMap<AutomationNodeId, AutomationTable>,
    pub(crate) rows: FxHashMap<AutomationNodeId, usize>,
    cells: FxHashMap<AutomationNodeId, (AutomationNodeId, usize)>,
}

#[derive(Clone, Copy)]
enum Owner {
    Table(AutomationNodeId),
    Group(AutomationNodeId),
    Row(AutomationNodeId, Option<usize>),
}

impl AutomationTables {
    pub(crate) fn resolve(
        nodes: &[AutomationNode],
        parts: &FxHashMap<AutomationNodeId, SemanticTablePart>,
    ) -> Option<Arc<Self>> {
        use SemanticRole::{Cell, ColumnHeader, Grid, GridCell, Row, RowGroup, RowHeader, Table};
        let mut result = Self::default();
        if parts.is_empty() {
            return None;
        }
        let mut owners = FxHashMap::default();
        // Snapshot order is parent before child. A table's valid structural parts follow
        // only its own row groups and rows, so nested and detached tables stay independent.
        for node in nodes.iter().filter(|node| node.visible) {
            let parent = node.parent.and_then(|id| owners.get(&id).copied());
            let part = parts.get(&node.id).copied();
            match (node.role, part, parent) {
                (Table | Grid, Some(SemanticTablePart::Table { rows, columns }), _) => {
                    result.tables.insert(
                        node.id,
                        AutomationTable {
                            rows,
                            columns,
                            cells: Vec::new(),
                            row_spans: Vec::new(),
                            row_headers: Vec::new(),
                            column_headers: Vec::new(),
                        },
                    );
                    owners.insert(node.id, Owner::Table(node.id));
                }
                (RowGroup, _, Some(Owner::Table(table))) => {
                    owners.insert(node.id, Owner::Group(table));
                }
                (Row, part, Some(Owner::Table(table) | Owner::Group(table))) => {
                    let index = if let Some(SemanticTablePart::Row(index)) = part {
                        if index >= result.tables[&table].rows {
                            continue;
                        }
                        result.rows.insert(node.id, index);
                        Some(index)
                    } else {
                        None
                    };
                    owners.insert(node.id, Owner::Row(table, index));
                }
                (
                    Cell | GridCell | ColumnHeader | RowHeader,
                    Some(SemanticTablePart::Cell(position)),
                    Some(Owner::Row(table, row)),
                ) => {
                    let table = result.tables.get_mut(&table).unwrap();
                    if row.is_none_or(|index| index == position.row) && position.fits(table) {
                        table.cells.push(AutomationTableCell {
                            id: node.id,
                            position,
                            role: node.role,
                        });
                    }
                }
                _ => {}
            }
        }
        for (&owner, table) in &mut result.tables {
            // Section placement can differ from semantic sibling order. Sort by the
            // committed anchors, preserving authored order for coincident anchors.
            table
                .cells
                .sort_by_key(|cell| (cell.position.row, cell.position.column));
            for (index, cell) in table.cells.iter().enumerate() {
                result.cells.insert(cell.id, (owner, index));
                if cell.position.row_span > 1 {
                    table.row_spans.push(index);
                }
                match cell.role {
                    RowHeader => table.row_headers.push(index),
                    ColumnHeader => table.column_headers.push(index),
                    _ => {}
                }
            }
        }
        (!result.tables.is_empty()).then(|| Arc::new(result))
    }

    pub(crate) fn cell(
        &self,
        id: AutomationNodeId,
    ) -> Option<(AutomationNodeId, &AutomationTableCell)> {
        let &(owner, index) = self.cells.get(&id)?;
        Some((owner, &self.tables[&owner].cells[index]))
    }
}
