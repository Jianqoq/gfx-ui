use crate::{ids::ElementId, input::CursorIcon};

#[derive(Debug, Clone)]
pub struct HitTestEntry {
    pub target: ElementId,
    pub position: (f32, f32),
    pub cursor: Option<CursorIcon>,
}

#[derive(Debug, Clone)]
pub struct BoxHitTestResult {
    /// the path of the hit test, the first entry is the leaf node, the last entry is the root node.
    path: Vec<HitTestEntry>,
    ignored_subtree: Option<ElementId>,
    pointer_allowed: bool,
    disabled_cursor_hits: bool,
    input_blocked: bool,
}

impl Default for BoxHitTestResult {
    fn default() -> Self {
        Self::new()
    }
}
impl BoxHitTestResult {
    pub fn pointer_events_allow(&self, authored: crate::interaction::PointerEvents) -> bool {
        authored.resolve(self.pointer_allowed)
    }
    /// Evaluate a physical subtree's targeting policy. Returned errors also restore inheritance.
    /// As with its partial hit path, a panicking hit pass invalidates this result; discard it.
    pub fn with_pointer_events<R>(
        &mut self,
        authored: crate::interaction::PointerEvents,
        hit: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let allowed = authored.resolve(self.pointer_allowed);
        if allowed == self.pointer_allowed {
            return hit(self);
        }
        let inherited = std::mem::replace(&mut self.pointer_allowed, allowed);
        let result = hit(self);
        self.pointer_allowed = inherited;
        result
    }
    pub fn new() -> Self {
        Self {
            path: Vec::new(),
            ignored_subtree: None,
            pointer_allowed: true,
            disabled_cursor_hits: false,
            input_blocked: false,
        }
    }
    pub(crate) fn ignoring_subtree(id: ElementId) -> Self {
        Self {
            path: Vec::new(),
            ignored_subtree: Some(id),
            pointer_allowed: true,
            disabled_cursor_hits: false,
            input_blocked: false,
        }
    }
    pub fn ignores_subtree(&self, id: ElementId) -> bool {
        self.ignored_subtree == Some(id)
    }
    /// Native pointer queries can inspect explicitly Auto disabled cursor surfaces without
    /// making them input targets. Ordinary geometry queries keep the availability gate.
    pub(crate) fn include_disabled_cursor_hits(&mut self) {
        self.disabled_cursor_hits = true;
    }
    pub(crate) fn allows_disabled_cursor(&self, policy: crate::interaction::PointerEvents) -> bool {
        self.disabled_cursor_hits && policy == crate::interaction::PointerEvents::Auto
    }
    pub(crate) fn input_blocked(&self) -> bool {
        self.input_blocked
    }
    pub fn add(&mut self, entry: HitTestEntry) {
        self.add_for_input(entry, true);
    }
    /// Record painted cursor geometry separately from native activation availability.
    /// A disabled front surface occludes input instead of clicking through to an ancestor.
    pub fn add_for_input(&mut self, entry: HitTestEntry, enabled: bool) {
        self.input_blocked |= !enabled;
        self.path.push(entry);
    }
    pub fn is_empty(&self) -> bool {
        self.path.is_empty()
    }
    /// the path of the hit test, the first entry is the leaf node, the last entry is the root node.
    pub fn entries(&self) -> &[HitTestEntry] {
        &self.path
    }
}
