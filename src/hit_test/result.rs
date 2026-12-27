use crate::{
    core::foreground::{ForegroundBoundary, ForegroundHits},
    ids::ElementId,
    input::CursorIcon,
};
use std::rc::Rc;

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
    disabled_pointer_geometry: bool,
    input_blocked: bool,
    foreground: Option<ForegroundSearch>,
    presented_foregrounds: Option<Rc<ForegroundHits>>,
}

#[derive(Debug, Clone)]
struct ForegroundSearch {
    targets: Rc<[ElementId]>,
    path_start: usize,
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
            disabled_pointer_geometry: false,
            input_blocked: false,
            foreground: None,
            presented_foregrounds: None,
        }
    }
    pub(crate) fn ignoring_subtree(id: ElementId) -> Self {
        Self {
            path: Vec::new(),
            ignored_subtree: Some(id),
            pointer_allowed: true,
            disabled_pointer_geometry: false,
            input_blocked: false,
            foreground: None,
            presented_foregrounds: None,
        }
    }
    pub fn ignores_subtree(&self, id: ElementId) -> bool {
        self.ignored_subtree == Some(id)
    }
    /// Native pointer queries include opted-in hover or cursor geometry for disabled surfaces.
    /// Ordinary geometry queries keep the availability gate.
    pub(crate) fn include_disabled_pointer_geometry(&mut self) {
        self.disabled_pointer_geometry = true;
    }
    pub(crate) fn allows_disabled_pointer_geometry(
        &self,
        policy: crate::interaction::PointerEvents,
        keeps_hover: bool,
    ) -> bool {
        self.disabled_pointer_geometry
            && (keeps_hover || policy == crate::interaction::PointerEvents::Auto)
    }
    pub(crate) fn input_blocked(&self) -> bool {
        self.input_blocked
    }
    pub(crate) fn accepts_ordinary_target(&self) -> bool {
        self.foreground.is_none()
    }

    pub(crate) fn set_presented_foregrounds(&mut self, foregrounds: Option<Rc<ForegroundHits>>) {
        self.presented_foregrounds = foregrounds;
    }

    pub(crate) fn with_foreground_boundary(
        &mut self,
        boundary: ForegroundBoundary,
        mut hit: impl FnMut(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        if self.foreground.is_none()
            && let Some(targets) = self
                .presented_foregrounds
                .as_ref()
                .and_then(|frame| frame.get(&boundary))
                .cloned()
            && self.with_foreground_targets(&targets, &mut hit)?
        {
            return Ok(true);
        }
        hit(self)
    }

    #[doc(hidden)]
    pub fn with_portal_foreground(
        &mut self,
        id: ElementId,
        hit: impl FnMut(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        self.with_foreground_boundary(ForegroundBoundary::Portal(id), hit)
    }

    #[doc(hidden)]
    pub fn with_declared_clip_foreground(
        &mut self,
        id: ElementId,
        hit: impl FnMut(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        self.with_foreground_boundary(ForegroundBoundary::DeclaredClip(id), hit)
    }

    #[doc(hidden)]
    pub fn with_effect_foreground(
        &mut self,
        id: ElementId,
        hit: impl FnMut(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        self.with_foreground_boundary(ForegroundBoundary::Effect(id), hit)
    }
    pub(crate) fn with_foreground_targets(
        &mut self,
        targets: &Rc<[ElementId]>,
        hit: impl FnOnce(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        if self.foreground.is_some() || targets.is_empty() {
            return Ok(false);
        }
        let path_start = self.path.len();
        self.foreground = Some(ForegroundSearch {
            targets: targets.clone(),
            path_start,
        });
        let result = hit(self);
        self.foreground = None;
        result.map(|_| self.path.len() > path_start)
    }
    #[doc(hidden)]
    pub fn with_foreground_widget(
        &mut self,
        id: ElementId,
        hit: impl FnOnce(&mut Self) -> crate::errors::Result<bool>,
    ) -> crate::errors::Result<bool> {
        let Some(search) = &self.foreground else {
            return hit(self);
        };
        if search.targets.contains(&id) {
            let previous = self.foreground.take();
            let result = hit(self);
            self.foreground = previous;
            result
        } else {
            let before = self.path.len();
            hit(self).map(|_| self.path.len() > before)
        }
    }
    pub fn add(&mut self, entry: HitTestEntry) {
        self.add_for_input(entry, true);
    }
    /// Record painted cursor geometry separately from native activation availability.
    /// A disabled front surface occludes input instead of clicking through to an ancestor.
    pub fn add_for_input(&mut self, entry: HitTestEntry, enabled: bool) {
        // An ordinary ancestor contributes its event path only after the
        // foreground subtree has actually accepted the hit.
        if self
            .foreground
            .as_ref()
            .is_some_and(|search| self.path.len() == search.path_start)
        {
            return;
        }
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
