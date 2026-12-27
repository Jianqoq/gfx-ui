use gfx_ui::{
    Brush, Color, ColorInterpolationError,
    var::{CheckedDerivedCell, Derived, DerivedCell, StateCell},
};

use crate::devtools::widgets::option_palette::OptionPalette;

const DARK_SHADOW_ALPHA: f32 = 92.0 / 255.0;
const LIGHT_SHADOW_ALPHA: f32 = 56.0 / 255.0;

/// Complete color palette for the standard Select trigger, popup, and option rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectPalette {
    pub trigger_background: Color,
    pub trigger_background_hovered: Color,
    pub trigger_background_pressed: Color,
    pub trigger_background_disabled: Color,
    pub trigger_border: Color,
    pub trigger_border_focused: Color,
    pub trigger_border_disabled: Color,
    pub trigger_foreground: Color,
    pub trigger_placeholder: Color,
    pub trigger_foreground_disabled: Color,
    pub trigger_icon: Color,
    pub surface: Color,
    pub surface_border: Color,
    pub shadow: Color,
    pub scrollbar_thumb: Color,
    pub option: Color,
    pub option_highlighted: Color,
    pub option_pressed: Color,
    pub option_foreground: Color,
    pub option_secondary: Color,
    pub option_selected: Color,
    pub option_foreground_disabled: Color,
}

impl SelectPalette {
    pub const fn dark() -> Self {
        Self {
            trigger_background: Color::rgb(31, 36, 47),
            trigger_background_hovered: Color::rgb(38, 44, 57),
            trigger_background_pressed: Color::rgb(25, 30, 39),
            trigger_background_disabled: Color::rgb(27, 31, 40),
            trigger_border: Color::rgb(62, 70, 88),
            trigger_border_focused: Color::rgb(74, 149, 255),
            trigger_border_disabled: Color::rgb(47, 53, 66),
            trigger_foreground: Color::rgb(238, 241, 247),
            trigger_placeholder: Color::rgb(138, 147, 164),
            trigger_foreground_disabled: Color::rgb(107, 115, 131),
            trigger_icon: Color::rgb(158, 167, 185),
            surface: Color::rgb(31, 36, 47),
            surface_border: Color::rgb(55, 63, 79),
            shadow: Color::rgba(0, 0, 0, DARK_SHADOW_ALPHA),
            scrollbar_thumb: Color::rgba(158, 167, 185, 0.65),
            option: Color::TRANSPARENT,
            option_highlighted: Color::rgb(48, 56, 72),
            option_pressed: Color::rgb(39, 46, 60),
            option_foreground: Color::rgb(238, 241, 247),
            option_secondary: Color::rgb(158, 167, 185),
            option_selected: Color::rgb(91, 160, 255),
            option_foreground_disabled: Color::rgb(112, 120, 137),
        }
    }

    pub const fn light() -> Self {
        Self {
            trigger_background: Color::WHITE,
            trigger_background_hovered: Color::rgb(247, 249, 252),
            trigger_background_pressed: Color::rgb(238, 242, 247),
            trigger_background_disabled: Color::rgb(241, 243, 247),
            trigger_border: Color::rgb(190, 199, 211),
            trigger_border_focused: Color::rgb(0, 120, 255),
            trigger_border_disabled: Color::rgb(215, 220, 228),
            trigger_foreground: Color::rgb(26, 32, 42),
            trigger_placeholder: Color::rgb(126, 135, 151),
            trigger_foreground_disabled: Color::rgb(145, 151, 163),
            trigger_icon: Color::rgb(112, 121, 137),
            surface: Color::WHITE,
            surface_border: Color::rgb(218, 223, 232),
            shadow: Color::rgba(30, 40, 60, LIGHT_SHADOW_ALPHA),
            scrollbar_thumb: Color::rgba(112, 121, 137, 0.65),
            option: Color::TRANSPARENT,
            option_highlighted: Color::rgb(240, 244, 250),
            option_pressed: Color::rgb(228, 235, 245),
            option_foreground: Color::rgb(30, 35, 45),
            option_secondary: Color::rgb(112, 121, 137),
            option_selected: Color::rgb(0, 120, 255),
            option_foreground_disabled: Color::rgb(151, 158, 170),
        }
    }

    pub(crate) const fn row_palette(self) -> OptionPalette {
        OptionPalette {
            input_background: self.trigger_background,
            input_background_disabled: self.trigger_background_disabled,
            input_border: self.trigger_border,
            input_border_focused: self.trigger_border_focused,
            input_border_disabled: self.trigger_border_disabled,
            input_foreground: self.trigger_foreground,
            input_placeholder: self.trigger_placeholder,
            input_foreground_disabled: self.trigger_foreground_disabled,
            caret: self.trigger_border_focused,
            selection: Color::TRANSPARENT,
            surface: self.surface,
            surface_border: self.surface_border,
            shadow: self.shadow,
            scrollbar_thumb: self.scrollbar_thumb,
            option: self.option,
            option_highlighted: self.option_highlighted,
            option_pressed: self.option_pressed,
            option_foreground: self.option_foreground,
            option_secondary: self.option_secondary,
            option_selected: self.option_selected,
            option_foreground_disabled: self.option_foreground_disabled,
        }
    }
}

impl Default for SelectPalette {
    fn default() -> Self {
        Self::dark()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SelectTriggerVisual {
    pub(super) background: Color,
    pub(super) border: Color,
    pub(super) foreground: Color,
}

impl Default for SelectTriggerVisual {
    fn default() -> Self {
        let palette = SelectPalette::default();
        Self {
            background: palette.trigger_background,
            border: palette.trigger_border,
            foreground: palette.trigger_placeholder,
        }
    }
}

fn resolve_trigger_visual(
    palette: SelectPalette,
    enabled: bool,
    focused: bool,
    has_selection: bool,
    hover: f32,
    press: f32,
) -> Result<SelectTriggerVisual, ColorInterpolationError> {
    if !enabled {
        return Ok(SelectTriggerVisual {
            background: palette.trigger_background_disabled,
            border: palette.trigger_border_disabled,
            foreground: palette.trigger_foreground_disabled,
        });
    }
    Ok(SelectTriggerVisual {
        background: palette
            .trigger_background
            .interpolate(palette.trigger_background_hovered, hover)?
            .interpolate(palette.trigger_background_pressed, press)?,
        border: if focused {
            palette.trigger_border_focused
        } else {
            palette.trigger_border
        },
        foreground: if has_selection {
            palette.trigger_foreground
        } else {
            palette.trigger_placeholder
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn bind_trigger_visual(
    output: &CheckedDerivedCell<SelectTriggerVisual>,
    palette: &DerivedCell<SelectPalette>,
    enabled: &StateCell<bool>,
    focused: &StateCell<bool>,
    has_selection: &DerivedCell<bool>,
    hover: &StateCell<f32>,
    press: &StateCell<f32>,
) {
    let (palette, enabled, focused, has_selection, hover, press) = (
        palette.clone(),
        enabled.clone(),
        focused.clone(),
        has_selection.clone(),
        hover.clone(),
        press.clone(),
    );
    output.bind_eq(
        [
            palette.dependency(),
            enabled.dependency(),
            focused.dependency(),
            has_selection.dependency(),
            hover.dependency(),
            press.dependency(),
        ],
        move || {
            resolve_trigger_visual(
                palette.get_val(),
                enabled.get_val(),
                focused.get_val(),
                has_selection.get_val(),
                hover.get_val(),
                press.get_val(),
            )
        },
    );
}

pub(super) fn bind_trigger_brushes(
    visual: &CheckedDerivedCell<SelectTriggerVisual>,
    background: &Derived<Brush>,
    border: &Derived<Brush>,
    foreground: &Derived<Brush>,
) {
    let bind = |output: &Derived<Brush>, pick: fn(SelectTriggerVisual) -> Color| {
        output.clear_bindings();
        output.bind_cell(visual.as_state(), move |visual| Brush::Solid(pick(visual)));
    };
    bind(background, |visual| visual.background);
    bind(border, |visual| visual.border);
    bind(foreground, |visual| visual.foreground);
}

pub(crate) fn bind_row_palette(
    output: &DerivedCell<OptionPalette>,
    palette: &DerivedCell<SelectPalette>,
) {
    output.clear_bindings();
    output.bind_cell(palette.as_state(), SelectPalette::row_palette);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::visual_color::bind_palette_color;

    #[test]
    fn trigger_visual_prioritizes_disabled_and_tracks_placeholder_state() {
        let palette = SelectPalette::light();
        let disabled = resolve_trigger_visual(palette, false, true, true, 1.0, 1.0).unwrap();
        assert_eq!(disabled.background, palette.trigger_background_disabled);
        assert_eq!(disabled.border, palette.trigger_border_disabled);

        let placeholder = resolve_trigger_visual(palette, true, false, false, 0.0, 0.0).unwrap();
        let selected = resolve_trigger_visual(palette, true, false, true, 0.0, 0.0).unwrap();
        assert_eq!(placeholder.foreground, palette.trigger_placeholder);
        assert_eq!(selected.foreground, palette.trigger_foreground);
    }

    #[test]
    fn row_palette_preserves_every_option_token() {
        let palette = SelectPalette::light();
        assert_ne!(palette.scrollbar_thumb, Color::TRANSPARENT);
        let row = palette.row_palette();
        assert_eq!(row.option, palette.option);
        assert_eq!(row.option_highlighted, palette.option_highlighted);
        assert_eq!(row.option_pressed, palette.option_pressed);
        assert_eq!(row.option_selected, palette.option_selected);
        assert_eq!(
            row.option_foreground_disabled,
            palette.option_foreground_disabled
        );
    }

    #[test]
    fn palette_binding_updates_trigger_and_row_outputs() {
        gfx_ui::testing::with_build_context(|ctx| {
            let palette = DerivedCell::new(SelectPalette::dark());
            let enabled = StateCell::new(true);
            let focused = StateCell::new(false);
            let selected = DerivedCell::new(false);
            let hover = StateCell::new(0.0);
            let press = StateCell::new(0.0);
            let visual =
                CheckedDerivedCell::new(SelectTriggerVisual::default(), ctx.error_reporter());
            let row = DerivedCell::new(SelectPalette::dark().row_palette());
            let scrollbar = DerivedCell::new(SelectPalette::dark().scrollbar_thumb);
            bind_trigger_visual(
                &visual, &palette, &enabled, &focused, &selected, &hover, &press,
            );
            bind_row_palette(&row, &palette);
            bind_palette_color(&scrollbar, &palette, |palette| palette.scrollbar_thumb);

            palette.set(SelectPalette::light());
            focused.set(true);
            assert_eq!(
                visual.get_val().border,
                SelectPalette::light().trigger_border_focused
            );
            assert_eq!(
                row.get_val().option_selected,
                SelectPalette::light().option_selected
            );
            assert_eq!(scrollbar.get_val(), SelectPalette::light().scrollbar_thumb);
            hover.set(f32::INFINITY);
            assert!(visual.check().is_err());
            hover.set(0.0);
            assert!(visual.check().is_ok());
        });
    }
}
