pub const BUBBLE_MOUSE_DOWN: u32 = 1 << 0;
pub const BUBBLE_CLICKED: u32 = 1 << 1;
pub const BUBBLE_HOVERED: u32 = 1 << 2;
pub const BUBBLE_HOVERED_OUT: u32 = 1 << 3;
pub const BUBBLE_DRAG_STARTED: u32 = 1 << 4;
pub const BUBBLE_DRAGGING: u32 = 1 << 5;
pub const BUBBLE_DRAG_ENDED: u32 = 1 << 6;
pub const BUBBLE_SELECTED: u32 = 1 << 7;
pub const BUBBLE_DESELECTED: u32 = 1 << 8;
pub const BUBBLE_FOCUSED: u32 = 1 << 9;
pub const BUBBLE_BLURRED: u32 = 1 << 10;
pub const BUBBLE_WHEEL: u32 = 1 << 11;
pub const BUBBLE_MOUSE_MOVE: u32 = 1 << 12;
pub const BUBBLE_MOUSE_UP: u32 = 1 << 13;
pub const BUBBLE_ACTIVATED: u32 = 1 << 14;
pub const NO_BUBBLE: u32 = 0;

pub type BubbleFlags = u32;
