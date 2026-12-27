use gfx_ui::Color;
const DARK_SHADOW_ALPHA: f32 = 92.0 / 255.0;
#[cfg(test)]
const LIGHT_SHADOW_ALPHA: f32 = 56.0 / 255.0;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptionPalette {
    pub input_background: Color,
    pub input_background_disabled: Color,
    pub input_border: Color,
    pub input_border_focused: Color,
    pub input_border_disabled: Color,
    pub input_foreground: Color,
    pub input_placeholder: Color,
    pub input_foreground_disabled: Color,
    pub caret: Color,
    pub selection: Color,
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
impl OptionPalette {
    pub const fn dark() -> Self {
        Self {
            input_background: Color::rgb(31, 36, 47),
            input_background_disabled: Color::rgb(27, 31, 40),
            input_border: Color::rgb(62, 70, 88),
            input_border_focused: Color::rgb(74, 149, 255),
            input_border_disabled: Color::rgb(47, 53, 66),
            input_foreground: Color::rgb(238, 241, 247),
            input_placeholder: Color::rgb(138, 147, 164),
            input_foreground_disabled: Color::rgb(107, 115, 131),
            caret: Color::rgb(91, 160, 255),
            selection: Color::rgba(45, 120, 230, 0.38),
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

    #[cfg(test)]
    pub const fn light() -> Self {
        Self {
            input_background: Color::WHITE,
            input_background_disabled: Color::rgb(241, 243, 247),
            input_border: Color::rgb(190, 199, 211),
            input_border_focused: Color::rgb(0, 120, 255),
            input_border_disabled: Color::rgb(215, 220, 228),
            input_foreground: Color::rgb(26, 32, 42),
            input_placeholder: Color::rgb(126, 135, 151),
            input_foreground_disabled: Color::rgb(145, 151, 163),
            caret: Color::rgb(0, 120, 255),
            selection: Color::rgba(0, 120, 255, 0.24),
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
}
impl Default for OptionPalette {
    fn default() -> Self {
        Self::dark()
    }
}
