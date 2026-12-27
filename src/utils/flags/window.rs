use std::ops::BitOr;

use crate::utils::flags::flag::Flag;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowFlags(Flag);

impl WindowFlags {
    pub const RESIZABLE: WindowFlags = WindowFlags(Flag::new(0));
    pub const TRANSPARENT: WindowFlags = WindowFlags(Flag::new(1));
    pub const OPEN_ON_START: WindowFlags = WindowFlags(Flag::new(2));
    pub const PROFILE: WindowFlags = WindowFlags(Flag::new(5));
    /// Enables retained dirty-tile rendering for this window.
    ///
    /// Without this flag gfx_ui records an immediate Canvas and redraws the
    /// complete frame without retained scene or layer history.
    pub const RETAIN: WindowFlags = WindowFlags(Flag::new(6));
    /// Keeps a utility window above ordinary top-level windows.
    ///
    /// Use this sparingly for detached inspectors and control surfaces which must remain available
    /// while their primary window is active. Callers remain responsible for positioning the
    /// utility window so it does not obscure primary content.
    pub const ALWAYS_ON_TOP: WindowFlags = WindowFlags(Flag::new(7));
    /// Requests a client-drawn title area while preserving native resize and Snap behavior.
    ///
    /// Call `Widget::on_native_window_drag()` on the draggable region. The pointer-routed chrome
    /// capability preserves the native move loop, Aero Snap, and dragging above client modals.
    pub const HIDE_TITLE_BAR: WindowFlags = WindowFlags(Flag::new(4));

    pub fn resizable(&self) -> bool {
        self.0.contains(Self::RESIZABLE.0)
    }
    pub fn transparent(&self) -> bool {
        self.0.contains(Self::TRANSPARENT.0)
    }
    pub fn open_on_start(&self) -> bool {
        self.0.contains(Self::OPEN_ON_START.0)
    }
    pub fn profile(&self) -> bool {
        self.0.contains(Self::PROFILE.0)
    }
    pub fn retain(&self) -> bool {
        self.0.contains(Self::RETAIN.0)
    }
    pub fn hide_title_bar(&self) -> bool {
        self.0.contains(Self::HIDE_TITLE_BAR.0)
    }
    pub fn always_on_top(&self) -> bool {
        self.0.contains(Self::ALWAYS_ON_TOP.0)
    }
    pub fn add(&mut self, flag: WindowFlags) {
        self.0.add(flag.0);
    }
    pub fn remove(&mut self, flag: WindowFlags) {
        self.0.remove(flag.0);
    }
    pub fn contains(&self, flag: WindowFlags) -> bool {
        self.0.contains(flag.0)
    }
}

impl Default for WindowFlags {
    fn default() -> Self {
        Self::RESIZABLE | Self::RETAIN
    }
}

impl BitOr for WindowFlags {
    type Output = WindowFlags;
    fn bitor(self, rhs: Self) -> Self::Output {
        WindowFlags(self.0 | rhs.0)
    }
}

#[cfg(test)]
mod tests {
    use super::WindowFlags;

    #[test]
    fn retain_can_be_enabled_and_disabled_independently() {
        let mut flags = WindowFlags::default();
        assert!(flags.retain());
        flags.remove(WindowFlags::RETAIN);
        assert!(!flags.retain());
        assert!(flags.resizable());
        flags.add(WindowFlags::RETAIN);
        assert!(flags.retain());
    }

    #[test]
    fn always_on_top_can_be_enabled_independently() {
        let mut flags = WindowFlags::default();
        assert!(!flags.always_on_top());
        flags.add(WindowFlags::ALWAYS_ON_TOP);
        assert!(flags.always_on_top());
        assert!(flags.resizable());
        flags.remove(WindowFlags::ALWAYS_ON_TOP);
        assert!(!flags.always_on_top());
    }
}
