use std::ops::{BitOr, BitOrAssign};

/// Keyboard activation keys for a control; pointer and accessibility activation are unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivationKeys {
    #[default]
    EnterAndSpace,
    Space,
    Enter,
    None,
}

/// Focus entry for a surface that keeps its programmatic focus target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusPolicy {
    #[default]
    Default,
    PreserveOnPointer,
    ProgrammaticOnly,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct KeyboardActivationPolicy {
    pub(crate) space_on_press: bool,
    pub(crate) enter_repeats: bool,
    pub(crate) space_capture_repeats: bool,
    pub(crate) space_on_focused_release: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Interaction(pub(crate) u32);

impl Interaction {
    /// No interaction capabilities. This is distinct from [`Self::DISABLED`], which temporarily
    /// suppresses capabilities without discarding them.
    pub const NONE: Interaction = Interaction(0);
    pub const CLICKABLE: Interaction = Interaction(1 << 0);
    pub const HOVERABLE: Interaction = Interaction(1 << 1);
    pub const DRAGGABLE: Interaction = Interaction(1 << 2);
    pub const SELECTABLE: Interaction = Interaction(1 << 3);
    pub const FOCUSABLE: Interaction = Interaction(1 << 4);
    pub const EDITABLE: Interaction = Interaction(1 << 5);
    pub const PRESSABLE: Interaction = Interaction(1 << 6);
    pub const SCROLLABLE: Interaction = Interaction(1 << 7);
    pub const FOCUS_PRESERVING: Interaction = Interaction(1 << 8);
    pub const MOUSE_MOVE: Interaction = Interaction(1 << 9);
    /// Responds to the platform-independent control activation event.
    pub const ACTIVATABLE: Interaction = Interaction(1 << 10);
    /// Temporarily suppresses direct input targeting while preserving the element's capabilities.
    pub const DISABLED: Interaction = Interaction(1 << 11);
    /// Handles deterministic content-space scrolling independently of device wheel input.
    pub const SEMANTIC_SCROLLABLE: Interaction = Interaction(1 << 12);
    /// While focused, receives key input before focus, dismissal, and Command routing.
    pub const KEY_CAPTURE: Interaction = Interaction(1 << 13);
    /// While focused, receives plain Tab/Shift+Tab instead of global focus traversal.
    pub const TAB_CAPTURE: Interaction = Interaction(1 << 14);
    /// Pointer-only native window chrome remains available while a client-area modal is active.
    pub const NATIVE_WINDOW_CHROME: Interaction = Interaction(1 << 15);
    const SKIP_ENTER_ACTIVATION: Interaction = Interaction(1 << 16);
    const SKIP_SPACE_ACTIVATION: Interaction = Interaction(1 << 17);
    /// Remains pointer/programmatically focusable but is excluded from sequential traversal.
    pub const SKIP_TAB: Interaction = Interaction(1 << 18);
    /// Handles native focus requests without becoming a pointer or Tab focus target.
    pub const ACCESSIBILITY_FOCUSABLE: Interaction = Interaction(1 << 19);
    const POINTER_AUTO: Interaction = Interaction(1 << 20);
    const POINTER_NONE: Interaction = Interaction(1 << 21);
    /// Explicit global surface allowed through modal pointer, focus-request and semantic boundaries.
    pub const MODAL_BRANCH: Interaction = Interaction(1 << 22);
    /// Allows visual hover over a disabled element with hover handlers.
    pub const HOVER_WHEN_DISABLED: Interaction = Interaction(1 << 23);
    pub const DESCENDANT_CLICK_ACTIVATION: Interaction = Interaction(1 << 24);
    pub const SPACE_ACTIVATION_ON_PRESS: Interaction = Interaction(1 << 25);
    pub const ENTER_ACTIVATION_REPEATS: Interaction = Interaction(1 << 26);
    pub const PRESERVE_FOCUS_ON_POINTER: Interaction = Interaction(1 << 27);
    const SUPPRESS_SEQUENTIAL_FOCUS: Interaction = Interaction(1 << 28);
    pub const SPACE_CAPTURE_REPEATS: Interaction = Interaction(1 << 29);
    pub const SPACE_ACTIVATION_ON_FOCUSED_RELEASE: Interaction = Interaction(1 << 30);
    pub const BLUR_ON_DISABLED_POINTER_PRESS: Interaction = Interaction(1 << 31);
}

impl Interaction {
    pub(crate) fn pointer_events(self) -> crate::interaction::PointerEvents {
        use crate::interaction::PointerEvents;
        if self.contains(Self::POINTER_NONE) {
            PointerEvents::None
        } else if self.contains(Self::POINTER_AUTO) {
            PointerEvents::Auto
        } else {
            PointerEvents::Inherit
        }
    }
    pub(crate) fn set_pointer_events(&mut self, value: crate::interaction::PointerEvents) {
        self.set(
            Self::POINTER_AUTO,
            value == crate::interaction::PointerEvents::Auto,
        );
        self.set(
            Self::POINTER_NONE,
            value == crate::interaction::PointerEvents::None,
        );
    }
    #[inline]
    pub fn contains(&self, flag: Interaction) -> bool {
        self.0 & flag.0 != 0
    }

    pub(crate) fn set_focus_policy(&mut self, policy: FocusPolicy) {
        self.set(
            Self::PRESERVE_FOCUS_ON_POINTER,
            policy != FocusPolicy::Default,
        );
        self.set(
            Self::SUPPRESS_SEQUENTIAL_FOCUS,
            policy == FocusPolicy::ProgrammaticOnly,
        );
    }

    pub(crate) fn focus_policy(self) -> FocusPolicy {
        if self.contains(Self::SUPPRESS_SEQUENTIAL_FOCUS) {
            FocusPolicy::ProgrammaticOnly
        } else if self.contains(Self::PRESERVE_FOCUS_ON_POINTER) {
            FocusPolicy::PreserveOnPointer
        } else {
            FocusPolicy::Default
        }
    }

    pub(crate) fn allows_tab_stop(self) -> bool {
        !self.contains(Self::SKIP_TAB | Self::SUPPRESS_SEQUENTIAL_FOCUS)
    }

    pub(crate) fn set_activation_keys(&mut self, keys: ActivationKeys) {
        self.set(
            Self::SKIP_ENTER_ACTIVATION,
            !matches!(keys, ActivationKeys::Enter | ActivationKeys::EnterAndSpace),
        );
        self.set(
            Self::SKIP_SPACE_ACTIVATION,
            !matches!(keys, ActivationKeys::Space | ActivationKeys::EnterAndSpace),
        );
    }

    pub(crate) fn allows_activation_key(self, key: &crate::input::Key) -> bool {
        use crate::input::{Key, NamedKey};
        match key {
            Key::Named(NamedKey::Enter) => !self.contains(Self::SKIP_ENTER_ACTIVATION),
            Key::Named(NamedKey::Space) => !self.contains(Self::SKIP_SPACE_ACTIVATION),
            _ => false,
        }
    }

    pub(crate) fn keeps_hover_when_disabled(self) -> bool {
        self.contains(Self::HOVER_WHEN_DISABLED) && self.contains(Self::HOVERABLE)
    }

    #[inline]
    pub fn is_enabled(self) -> bool {
        !self.contains(Self::DISABLED)
    }

    #[inline]
    pub fn set_enabled(&mut self, enabled: bool) {
        self.set(Self::DISABLED, !enabled);
    }

    #[inline]
    pub(crate) fn set(&mut self, flag: Self, present: bool) {
        if present {
            self.0 |= flag.0;
        } else {
            self.0 &= !flag.0;
        }
    }

    #[inline]
    pub(crate) fn exposes_semantics(self) -> bool {
        self.contains(
            Self::CLICKABLE
                | Self::ACCESSIBILITY_FOCUSABLE
                | Self::ACTIVATABLE
                | Self::FOCUSABLE
                | Self::EDITABLE
                | Self::SELECTABLE,
        )
    }
}

impl BitOr for Interaction {
    type Output = Interaction;
    fn bitor(self, rhs: Self) -> Self::Output {
        Interaction(self.0 | rhs.0)
    }
}

impl BitOrAssign for Interaction {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[cfg(test)]
mod tests {
    use super::Interaction;

    #[test]
    fn disabling_preserves_capabilities_for_reenable() {
        let mut interaction = Interaction::CLICKABLE | Interaction::FOCUSABLE;

        interaction.set_enabled(false);
        assert!(!interaction.is_enabled());
        assert!(interaction.contains(Interaction::CLICKABLE));
        assert!(interaction.contains(Interaction::FOCUSABLE));

        interaction.set_enabled(true);
        assert!(interaction.is_enabled());
        assert!(interaction.contains(Interaction::CLICKABLE));
        assert!(interaction.contains(Interaction::FOCUSABLE));
    }

    #[test]
    fn only_user_operable_capabilities_create_implicit_semantics() {
        assert!(!(Interaction::HOVERABLE | Interaction::MOUSE_MOVE).exposes_semantics());
        assert!(!Interaction::SEMANTIC_SCROLLABLE.exposes_semantics());
        assert!(Interaction::CLICKABLE.exposes_semantics());
        assert!(Interaction::FOCUSABLE.exposes_semantics());
        assert!(Interaction::EDITABLE.exposes_semantics());
    }
}
