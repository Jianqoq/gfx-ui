use gfx_ui::{
    build::{BuildContext, ElementSetup},
    macros::component,
    var::DerivedCell,
};

use crate::devtools::widgets::{
    combo_box_row::{ComboBoxRow, ComboBoxRowEvents, ComboBoxRowModel, ComboBoxRowStyle},
    option_palette::OptionPalette,
    select::{SelectPalette, bind_row_palette},
};

pub type SelectRowStyle = ComboBoxRowStyle;
pub type SelectRowModel<'a> = ComboBoxRowModel<'a>;
pub type SelectRowEvents = ComboBoxRowEvents;

/// Product-ready Select option using SelectPalette as its public theme contract.
///
/// The concrete option visuals are shared with ComboBoxRow, while this zero-element wrapper keeps
/// Select users independent from ComboBox palette details.
#[component(hierarchy: row)]
pub struct SelectRow {
    #[child]
    row: ComboBoxRow,

    #[default(DerivedCell::new(SelectPalette::default().row_palette()))]
    row_palette: DerivedCell<OptionPalette>,
}

impl ElementSetup for SelectRow {
    type StyleArgs<'a> = SelectRowStyle;
    type ThemeArgs<'a> = DerivedCell<SelectPalette>;
    type ModelArgs<'a> = SelectRowModel<'a>;
    type EventArgs<'a> = SelectRowEvents;

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.row.setup_styles(style)
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.row.setup_model(model)
    }

    fn setup_theme(
        self: &mut Box<Self>,
        palette: Self::ThemeArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        bind_row_palette(&self.row_palette, &palette);
        self.row.setup_theme(self.row_palette.clone())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.row.setup_events(ctx, events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_row_public_theme_is_select_palette() {
        fn accepts_theme(_: <SelectRow as ElementSetup>::ThemeArgs<'_>) {}
        accepts_theme(DerivedCell::new(SelectPalette::light()));
    }
}
