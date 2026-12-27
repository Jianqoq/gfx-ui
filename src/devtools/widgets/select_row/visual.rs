use gfx_ui::{
    Brush, Color, ColorInterpolationError,
    elements::IconDrawList,
    var::{CheckedDerivedCell, Derived, DerivedCell, StateCell},
};

use crate::devtools::widgets::{icons::check::check_draws, select::SelectPalette};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SelectRowVisual {
    pub(super) background: Color,
    pub(super) foreground: Color,
    pub(super) selected: Color,
}

impl Default for SelectRowVisual {
    fn default() -> Self {
        let palette = SelectPalette::default();
        Self {
            background: palette.option,
            foreground: palette.option_foreground,
            selected: palette.option_selected,
        }
    }
}

pub(super) fn resolve_option_visual(
    palette: SelectPalette,
    highlighted: bool,
    hover_owns_visual: bool,
    hover: f32,
    press: f32,
) -> Result<SelectRowVisual, ColorInterpolationError> {
    // A new pointer target owns its gradual hover transition. An already-highlighted target keeps
    // its endpoint on pointer re-entry while the reset hover animation catches up invisibly.
    let highlight = if highlighted && !hover_owns_visual {
        1.0
    } else {
        hover
    };
    Ok(SelectRowVisual {
        background: palette
            .option
            .interpolate(palette.option_highlighted, highlight)?
            .interpolate(palette.option_pressed, press)?,
        foreground: palette.option_foreground,
        selected: palette.option_selected,
    })
}

pub(super) fn bind_option_visual(
    output: &CheckedDerivedCell<SelectRowVisual>,
    palette: &DerivedCell<SelectPalette>,
    highlighted: &DerivedCell<bool>,
    hover_owns_visual: &StateCell<bool>,
    hover: &StateCell<f32>,
    press: &StateCell<f32>,
) {
    let (palette, highlighted, hover_owns_visual, hover, press) = (
        palette.clone(),
        highlighted.clone(),
        hover_owns_visual.clone(),
        hover.clone(),
        press.clone(),
    );
    output.bind_eq(
        [
            palette.dependency(),
            highlighted.dependency(),
            hover_owns_visual.dependency(),
            hover.dependency(),
            press.dependency(),
        ],
        move || {
            resolve_option_visual(
                palette.get_val(),
                highlighted.get_val(),
                hover_owns_visual.get_val(),
                hover.get_val(),
                press.get_val(),
            )
        },
    );
}

pub(super) fn bind_visual_brushes(
    visual: &CheckedDerivedCell<SelectRowVisual>,
    background: &Derived<Brush>,
    foreground: &Derived<Brush>,
) {
    let bind = |output: &Derived<Brush>, pick: fn(SelectRowVisual) -> Color| {
        output.clear_bindings();
        output.bind_cell(visual.as_state(), move |visual| Brush::Solid(pick(visual)));
    };
    bind(background, |visual| visual.background);
    bind(foreground, |visual| visual.foreground);
}

pub(super) fn bind_selected_draws(
    output: &Derived<IconDrawList>,
    visual: &CheckedDerivedCell<SelectRowVisual>,
    selected: &DerivedCell<bool>,
) {
    let resolve = |selected, color| {
        if selected {
            check_draws(color)
        } else {
            IconDrawList::default()
        }
    };
    output.clear_bindings();
    let selected_for_visual = selected.clone();
    output.bind_cell(visual.as_state(), move |visual| {
        resolve(selected_for_visual.get_val(), visual.selected)
    });
    let visual_for_selected = visual.clone();
    output.bind_cell(selected.as_state(), move |selected| {
        resolve(selected, visual_for_selected.get_val().selected)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_takes_priority_over_the_highlight() {
        let palette = SelectPalette::light();
        assert_eq!(
            resolve_option_visual(palette, true, false, 0.0, 0.0)
                .unwrap()
                .background,
            palette.option_highlighted
        );
        assert_eq!(
            resolve_option_visual(palette, true, false, 0.0, 1.0)
                .unwrap()
                .background,
            palette.option_pressed
        );
    }

    #[test]
    fn hover_midpoint_keeps_the_highlight_hue() {
        let palette = SelectPalette::light();
        let midpoint = resolve_option_visual(palette, false, true, 0.5, 0.0)
            .unwrap()
            .background;
        assert_eq!(
            (midpoint.r, midpoint.g, midpoint.b),
            (
                palette.option_highlighted.r,
                palette.option_highlighted.g,
                palette.option_highlighted.b,
            )
        );
    }

    #[test]
    fn already_highlighted_row_keeps_its_endpoint_when_hover_does_not_own_the_visual() {
        let palette = SelectPalette::light();
        let first_pointer_entry = resolve_option_visual(palette, true, true, 0.0, 0.0).unwrap();
        let preserved_reentry = resolve_option_visual(palette, true, false, 0.0, 0.0).unwrap();

        assert_eq!(first_pointer_entry.background, palette.option);
        assert_eq!(preserved_reentry.background, palette.option_highlighted);
    }

    #[test]
    fn option_visual_tracks_palette_changes_and_recovers_from_invalid_progress() {
        gfx_ui::testing::with_build_context(|ctx| {
            let palette = DerivedCell::new(SelectPalette::dark());
            let highlighted = DerivedCell::new(false);
            let hover_owns_visual = StateCell::new(false);
            let hover = StateCell::new(0.0);
            let press = StateCell::new(0.0);
            let visual = CheckedDerivedCell::new(SelectRowVisual::default(), ctx.error_reporter());
            bind_option_visual(
                &visual,
                &palette,
                &highlighted,
                &hover_owns_visual,
                &hover,
                &press,
            );

            highlighted.set(true);
            palette.set(SelectPalette::light());
            assert_eq!(
                visual.get_val().background,
                SelectPalette::light().option_highlighted
            );

            press.set(f32::NAN);
            assert!(visual.check().is_err());
            press.set(0.0);
            assert!(visual.check().is_ok());
        });
    }

    #[test]
    fn selected_draws_adds_and_removes_the_check_reactively() {
        gfx_ui::testing::with_build_context(|ctx| {
            let visual = CheckedDerivedCell::new(
                resolve_option_visual(SelectPalette::light(), false, false, 0.0, 0.0).unwrap(),
                ctx.error_reporter(),
            );
            let selected = DerivedCell::new(false);
            let draws = Derived::new(IconDrawList::default());
            bind_selected_draws(&draws, &visual, &selected);

            assert!(draws.get().commands().is_empty());
            selected.set(true);
            assert!(!draws.get().commands().is_empty());
            selected.set(false);
            assert!(draws.get().commands().is_empty());
        });
    }
}
