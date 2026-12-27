//! Authored pointer targeting, independent of focus and activation capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerEvents {
    /// Follow the physical parent's pointer targeting policy.
    #[default]
    Inherit,
    /// Become a pointer target even inside a pointer-inert parent.
    Auto,
    /// Suppress ordinary descendant targets while preserving keyboard/native activation.
    /// A descendant may explicitly restore targeting with Auto.
    None,
}
impl PointerEvents {
    pub(crate) fn resolve(self, inherited: bool) -> bool {
        match self {
            Self::Inherit => inherited,
            Self::Auto => true,
            Self::None => false,
        }
    }
}
