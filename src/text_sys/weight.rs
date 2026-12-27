#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextWeight(pub u16);

impl TextWeight {
    /// 100
    pub const THIN: TextWeight = TextWeight(100);
    /// 200
    pub const EXTRA_LIGHT: TextWeight = TextWeight(200);
    /// 300
    pub const LIGHT: TextWeight = TextWeight(300);
    /// 400
    pub const NORMAL: TextWeight = TextWeight(400);
    /// 500
    pub const MEDIUM: TextWeight = TextWeight(500);
    /// 600
    pub const SEMIBOLD: TextWeight = TextWeight(600);
    /// 700
    pub const BOLD: TextWeight = TextWeight(700);
    /// 800
    pub const EXTRA_BOLD: TextWeight = TextWeight(800);
    /// 900
    pub const BLACK: TextWeight = TextWeight(900);

    pub(crate) fn to_cosmic(self) -> cosmic_text::Weight {
        cosmic_text::Weight(self.0)
    }
}
