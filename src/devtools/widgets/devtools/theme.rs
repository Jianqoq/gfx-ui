use gfx_ui::{
    Color,
    elements::Text,
    text::{Family, TextAlign, TextWeight},
};

// The inspector shares normal window font discovery, including on hosts without custom fonts.
pub(super) const UI_FONT: Family = Family::SansSerif;
pub(super) const CODE_FONT: Family = Family::Monospace;

// Keep Devtools visually native to the Gallery instead of maintaining a second product palette.
pub(super) const SHELL: Color = Color::rgb(250, 251, 253);
pub(super) const SECTION_SURFACE: Color = Color::rgb(247, 249, 252);
pub(super) const TREE_SURFACE: Color = Color::WHITE;
pub(super) const PROPERTY_SURFACE: Color = Color::WHITE;
pub(super) const BORDER: Color = Color::rgb(224, 229, 238);
pub(super) const CONTROL_BORDER: Color = Color::rgb(190, 199, 211);
pub(super) const CONTROL_HOVER: Color = Color::rgb(232, 236, 243);
pub(super) const TEXT: Color = Color::rgb(26, 32, 42);
pub(super) const TEXT_MUTED: Color = Color::rgb(96, 104, 121);
pub(super) const TEXT_DIM: Color = Color::rgb(112, 121, 137);
pub(super) const ACCENT: Color = Color::rgb(37, 104, 245);
pub(super) const SELECTED_SURFACE: Color = Color::rgb(232, 240, 255);
pub(super) const HOVER_SURFACE: Color = Color::rgb(240, 244, 250);
pub(super) const TYPE_SURFACE: Color = Color::rgb(229, 236, 248);
pub(super) const TYPE_TEXT: Color = Color::rgb(49, 78, 126);
pub(super) const WINDOW_CONTROL_ICON: Color = Color::rgb(35, 42, 54);
pub(super) const CLOSE_HOVER: Color = Color::rgb(196, 43, 65);

pub(super) fn style_section_label(text: &mut Text) {
    text.font_size(12.0)
        .line_height(18.0)
        .family(UI_FONT)
        .weight(TextWeight::SEMIBOLD)
        .align(TextAlign::Left);
}
