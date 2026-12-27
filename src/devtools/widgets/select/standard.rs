use gfx_ui::{
    build::{ElementSetup, Widget},
    var::{DerivedCell, StateCell},
};

use super::SelectPalette;
use super::{
    Select, SelectItem, SelectItemPresentation, SelectRow, SelectRowEvents, SelectRowStyle,
};

/// Factory for standard options bound to one Select's reactive palette and row geometry.
pub struct SelectOptions {
    palette: DerivedCell<SelectPalette>,
    style: SelectRowStyle,
}

impl SelectOptions {
    pub(super) fn new(palette: DerivedCell<SelectPalette>, style: SelectRowStyle) -> Self {
        Self { palette, style }
    }

    /// Create an option whose committed value and visible label are equal.
    pub fn item<'a>(&self, value: &'a str) -> SelectItem<'a, SelectRow> {
        let presentation = SelectItemPresentation {
            highlighted: DerivedCell::new(false),
            selected: DerivedCell::new(false),
        };
        SelectItem {
            label: value,
            setup: (
                self.style,
                self.palette.clone(),
                value,
                SelectRowEvents::new(
                    presentation.highlighted.clone(),
                    presentation.selected.clone(),
                ),
            ),
            presentation,
        }
    }
}

impl Select<SelectRow> {
    /// Create standard option descriptors aligned to this Select's current theme and geometry.
    pub fn options(&self) -> SelectOptions {
        SelectOptions::new(self.palette.clone(), self.standard_row_style)
    }
}

pub(super) fn bind_item_presentations<Row>(
    items: &[SelectItem<'_, Row>],
    highlighted: &StateCell<Option<usize>>,
    selected: &StateCell<Option<usize>>,
) where
    Row: Widget + ElementSetup,
{
    for (index, item) in items.iter().enumerate() {
        item.presentation.bind(index, highlighted, selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::select::SelectPalette;

    #[test]
    fn final_vector_order_drives_highlight_and_selection_presentation() {
        let options = SelectOptions::new(
            DerivedCell::new(SelectPalette::light()),
            SelectRowStyle::default(),
        );
        let items = vec![options.item("second"), options.item("first")];
        let highlighted = StateCell::new(Some(0));
        let selected = StateCell::new(Some(1));

        bind_item_presentations(&items, &highlighted, &selected);

        let first = &items[0].presentation;
        let second = &items[1].presentation;
        assert!(first.highlighted.get_val());
        assert!(!first.selected.get_val());
        assert!(!second.highlighted.get_val());
        assert!(second.selected.get_val());
    }
}
