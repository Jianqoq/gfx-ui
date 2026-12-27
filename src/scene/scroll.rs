//! Scroll routing is independent of layout ownership, focus and pointer boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollParent {
    /// Continue through ordinary layout ancestors.
    #[default]
    Layout,
    /// A portal continues at the window root, skipping its logical layout parents.
    /// A root without a scroll handler has no document scroll behavior.
    WindowRoot,
    /// Keep scrolling in this subtree; do not chain an unconsumed remainder.
    None,
}
