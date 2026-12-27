#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextOverflow {
    /// Paint text outside its layout box when the selected wrapping mode permits it.
    #[default]
    Visible,
    /// Hard-clip this text draw to its layout box without creating a clip layer.
    Clip,
}
