use gfx_ui::{
    build::{ElementSetup, Widget},
    var::{DerivedCell, StateCell},
};

use super::SelectPalette;
use super::{
    Select, SelectItem, SelectItemPresentation, SelectRow, SelectRowEvents, SelectRowModel,
    SelectRowStyle,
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
        self.item_with_model(value, SelectRowModel::new(value))
    }

    /// Create an option with a committed value and independently configured visible content.
    pub fn item_with_model<'a>(
        &self,
        value: impl Into<String>,
        model: SelectRowModel<'a>,
    ) -> SelectItem<'a, SelectRow> {
        let presentation = SelectItemPresentation {
            highlighted: DerivedCell::new(false),
            selected: DerivedCell::new(false),
        };
        let label = model.label;
        SelectItem::new(
            value,
            label,
            (
                self.style,
                self.palette.clone(),
                model,
                SelectRowEvents::new(
                    presentation.highlighted.clone(),
                    presentation.selected.clone(),
                ),
            ),
        )
        .with_presentation(presentation)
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
        if let Some(presentation) = &item.presentation {
            presentation.bind(index, highlighted, selected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::select::SelectPalette;

    #[test]
    fn factory_keeps_value_label_availability_and_palette_together() {
        let palette = DerivedCell::new(SelectPalette::light());
        let options = SelectOptions::new(palette.clone(), SelectRowStyle::default());
        let enabled = StateCell::new(false);

        let item = options.item_with_model(
            "aapl.parquet",
            SelectRowModel::new("AAPL")
                .secondary("Apple")
                .enabled(&enabled),
        );

        assert_eq!(item.value, "aapl.parquet");
        assert_eq!(item.label, "AAPL");
        assert_eq!(item.typeahead_text, "AAPL");
        assert_eq!(item.setup.2.secondary, Some("Apple"));
        assert!(std::ptr::eq(item.setup.2.enabled.unwrap(), &enabled));
        assert_eq!(item.setup.1.get_val(), palette.get_val());
        assert!(item.presentation.is_some());
    }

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

        let first = items[0].presentation.as_ref().unwrap();
        let second = items[1].presentation.as_ref().unwrap();
        assert!(first.highlighted.get_val());
        assert!(!first.selected.get_val());
        assert!(!second.highlighted.get_val());
        assert!(second.selected.get_val());
    }
}
