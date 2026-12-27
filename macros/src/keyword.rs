#[derive(Debug, Clone, PartialEq)]
pub struct KeyWord;

impl KeyWord {
    pub const APP: &'static str = "app";
    pub const ARGS: &'static str = "args";
    pub const CHILD: &'static str = "child";
    pub const COMPONENT: &'static str = "component";
    pub const DEFAULT: &'static str = "default";
    pub const HIERARCHY: &'static str = "hierarchy";
    pub const STATE: &'static str = "state";
    pub const OVERLAY: &'static str = "overlay";
    pub const PORTAL: &'static str = "portal";
    pub const CLIP: &'static str = "clip";
    pub const VIEW_TRANSFORM: &'static str = "view_transform";
    pub const OPACITY: &'static str = "opacity";
}
