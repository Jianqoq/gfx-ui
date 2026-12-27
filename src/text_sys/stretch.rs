#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextStretch {
    UltraCondensed,
    ExtraCondensed,
    Condensed,
    SemiCondensed,
    #[default]
    Normal,
    SemiExpanded,
    Expanded,
    ExtraExpanded,
    UltraExpanded,
}

impl TextStretch {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Stretch {
        match self {
            TextStretch::UltraCondensed => cosmic_text::Stretch::UltraCondensed,
            TextStretch::ExtraCondensed => cosmic_text::Stretch::ExtraCondensed,
            TextStretch::Condensed => cosmic_text::Stretch::Condensed,
            TextStretch::SemiCondensed => cosmic_text::Stretch::SemiCondensed,
            TextStretch::Normal => cosmic_text::Stretch::Normal,
            TextStretch::SemiExpanded => cosmic_text::Stretch::SemiExpanded,
            TextStretch::Expanded => cosmic_text::Stretch::Expanded,
            TextStretch::ExtraExpanded => cosmic_text::Stretch::ExtraExpanded,
            TextStretch::UltraExpanded => cosmic_text::Stretch::UltraExpanded,
        }
    }
}
