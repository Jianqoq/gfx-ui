//! Platform-neutral types shared by native window backends.
//!
//! Backends translate their native coordinate and cursor APIs into these types. Keeping them
//! independent of a window/event-loop implementation lets Win32, AppKit, Wayland, and X11 share
//! the public window API without leaking backend-specific crates into widget code.

pub use cursor_icon::CursorIcon;
pub use dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};

pub mod file_dialog;
