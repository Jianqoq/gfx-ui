#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Name(&'static str),
    Serif,
    SansSerif,
    Cursive,
    Fantasy,
    Monospace,
}

impl Family {
    pub(crate) fn to_cosmic(self) -> cosmic_text::Family<'static> {
        match self {
            Family::Name(name) => cosmic_text::Family::Name(name),
            Family::Serif => cosmic_text::Family::Serif,
            Family::SansSerif => cosmic_text::Family::SansSerif,
            Family::Cursive => cosmic_text::Family::Cursive,
            Family::Fantasy => cosmic_text::Family::Fantasy,
            Family::Monospace => cosmic_text::Family::Monospace,
        }
    }
}
