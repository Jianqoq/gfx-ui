//! Independent focus, pointer and accessibility boundaries for native transient surfaces.
use crate::core::id::ElementId;

/// The entry policy runs when a scope opens, not on every subsequent layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FocusScopeInitialFocus {
    /// Choose the first sequential Tab target, or the focusable scope root if there is none.
    #[default]
    FirstTabbable,
    /// Include programmatic-only targets and the root in entry traversal.
    FirstFocusable,
    /// Prefer this live target, with the normal first-tabbable/root fallback.
    Target(ElementId),
    /// Leave the current owner untouched. Tab can continue outside until it enters the surface;
    /// this does not grant new external programmatic focus requests to a restrictive scope.
    Preserve,
}

/// Focus restoration runs after a scope is deactivated or removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FocusScopeReturnFocus {
    #[default]
    Previous,
    /// A missing/unavailable target falls back within the remaining active focus trap.
    Target(ElementId),
    /// Do not move focus. Removing a focused descendant still clears its ownership normally.
    None,
}

/// A surface can trap keyboard focus without suppressing background pointer input, or track
/// entry/restoration without imposing a modal boundary. Accessibility isolation is independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusScopeOptions {
    /// Wrap sequential Tab navigation once focus is inside this surface.
    pub trap_focus: bool,
    /// Also reject programmatic/pointer focus outside. Browser-style traps may leave this false.
    pub restrict_focus_requests: bool,
    pub block_background_pointer: bool,
    /// A live external control whose subtree remains pointer-accessible through this boundary.
    /// This does not grant keyboard focus or accessibility access.
    pub pointer_passthrough: Option<ElementId>,
    pub isolate_semantics: bool,
    pub initial_focus: FocusScopeInitialFocus,
    /// Logical Tab position for an untrapped portaled subtree. Its targets follow this live
    /// outside anchor without reparenting layout/semantics. Unavailable anchors keep tree order.
    pub tab_anchor: Option<ElementId>,
    pub return_focus: FocusScopeReturnFocus,
    pub dismiss_on_escape: bool,
    /// Request dismissal after an actual focus transition from inside to a live outside target.
    /// This is independent of trapping and does not retire the scope; the owner may veto it.
    /// Clearing focus/window blur and preserved initial focus outside do not request dismissal.
    pub dismiss_on_focus_out: bool,
}

impl Default for FocusScopeOptions {
    fn default() -> Self {
        Self {
            trap_focus: true,
            restrict_focus_requests: true,
            block_background_pointer: true,
            pointer_passthrough: None,
            isolate_semantics: true,
            initial_focus: FocusScopeInitialFocus::FirstTabbable,
            tab_anchor: None,
            return_focus: FocusScopeReturnFocus::Previous,
            dismiss_on_escape: true,
            dismiss_on_focus_out: false,
        }
    }
}
