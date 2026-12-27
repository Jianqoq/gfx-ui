use super::{
    DevtoolsLayoutEnumProperty, DevtoolsLayoutProperty, DevtoolsLayoutReading, DevtoolsLayoutValue,
    DevtoolsOverrideError, DevtoolsSelection, DevtoolsStyleProperty, DevtoolsTraceKey,
    DevtoolsTreeSnapshot,
    layout_overrides::{LayoutEdit, LayoutOverrides},
    target::{Overlay, OverlayKind},
    tree::reconcile_selection_from_tree,
};
use crate::{
    ids::ElementId,
    var::{State, StateCell},
    window::platform_window::{PlatformWindow, PlatformWindowId},
};
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak as RcWeak},
    sync::{Arc, Weak as ArcWeak},
};

#[derive(Clone, Debug, Default)]
pub(super) struct OverrideEntry {
    pub(super) values: LayoutOverrides,
    pub(super) authored_style: Option<taffy::Style>,
    pub(super) restore_pending: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct StyleOverrideEntry {
    pub(super) values: FxHashMap<DevtoolsStyleProperty, f32>,
    pub(super) clear_pending: bool,
}

pub(super) struct TargetWake {
    pub(super) window: ArcWeak<PlatformWindow>,
    pub(super) redraw_signal: RcWeak<Cell<bool>>,
}

pub(super) struct DevtoolsInner {
    pub(super) inspecting: StateCell<bool>,
    pub(super) hovered: State<Option<DevtoolsSelection>>,
    pub(super) selected: State<Option<DevtoolsSelection>>,
    pub(super) selection_revision: StateCell<u64>,
    pub(super) tree: State<Option<DevtoolsTreeSnapshot>>,
    pub(super) overrides: RefCell<FxHashMap<(PlatformWindowId, ElementId), OverrideEntry>>,
    pub(super) style_overrides: RefCell<FxHashMap<DevtoolsTraceKey, Rc<StyleOverrideEntry>>>,
    pub(super) targets: RefCell<FxHashMap<PlatformWindowId, TargetWake>>,
    pub(super) close_requested: Cell<bool>,
}

impl Default for DevtoolsInner {
    fn default() -> Self {
        Self {
            inspecting: StateCell::new(true),
            hovered: State::new(None),
            selected: State::new(None),
            selection_revision: StateCell::new(0),
            tree: State::new(None),
            overrides: RefCell::new(FxHashMap::default()),
            style_overrides: RefCell::new(FxHashMap::default()),
            targets: RefCell::new(FxHashMap::default()),
            close_requested: Cell::new(false),
        }
    }
}

/// Shared state connecting one or more inspected windows to a devtools UI.
#[derive(Clone, Default)]
pub struct DevtoolsSession {
    pub(super) inner: Rc<DevtoolsInner>,
}

impl DevtoolsSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inspecting_state(&self) -> StateCell<bool> {
        self.inner.inspecting.clone()
    }

    pub fn hovered_state(&self) -> State<Option<DevtoolsSelection>> {
        self.inner.hovered.clone()
    }

    pub fn selection_state(&self) -> State<Option<DevtoolsSelection>> {
        self.inner.selected.clone()
    }

    #[doc(hidden)]
    pub fn selection_revision_state(&self) -> StateCell<u64> {
        self.inner.selection_revision.clone()
    }

    pub fn tree_state(&self) -> State<Option<DevtoolsTreeSnapshot>> {
        self.inner.tree.clone()
    }

    pub fn is_inspecting(&self) -> bool {
        self.inner.inspecting.get_val()
    }

    pub fn set_inspecting(&self, inspecting: bool) {
        self.inner.inspecting.set_if_changed(inspecting);
        if !inspecting {
            self.set_hovered(None);
        }
        self.wake_all_targets();
    }

    pub(crate) fn deactivate(&self) {
        self.inner.inspecting.set_if_changed(false);
        self.inner.hovered.set(None);
        self.inner.selected.set(None);
        self.inner.tree.set(None);
        self.inner
            .selection_revision
            .set(self.inner.selection_revision.get_val().wrapping_add(1));
        self.wake_all_targets();
    }

    #[doc(hidden)]
    pub fn request_close(&self) {
        self.inner.close_requested.set(true);
    }

    #[doc(hidden)]
    pub fn select_element(&self, selection: DevtoolsSelection) {
        self.select(selection);
    }

    pub(crate) fn take_close_requested(&self) -> bool {
        self.inner.close_requested.replace(false)
    }

    pub fn set_layout_override(
        &self,
        property: DevtoolsLayoutProperty,
        value: f32,
    ) -> Result<(), DevtoolsOverrideError> {
        self.set_layout_override_value(
            property,
            DevtoolsLayoutValue::new(value, property.default_unit()),
        )
    }

    pub fn set_layout_override_value(
        &self,
        property: DevtoolsLayoutProperty,
        value: DevtoolsLayoutValue,
    ) -> Result<(), DevtoolsOverrideError> {
        let edit = LayoutEdit::new(property, value)?;
        let mut selected = self
            .inner
            .selected
            .get_ref()
            .clone()
            .ok_or(DevtoolsOverrideError::NoSelection)?;
        let mut overrides = self.inner.overrides.borrow_mut();
        let entry = overrides
            .entry((selected.window_id, selected.element_id))
            .or_default();
        entry.restore_pending = false;
        entry.values.set(edit);
        drop(overrides);
        selected.computed.set(property, value);
        let target = selected.window_id;
        self.inner.selected.set(Some(selected));
        self.wake_target(target);
        Ok(())
    }

    /// Read the current declaration, including automatic and non-scalar values.
    pub fn layout_reading(
        &self,
        property: DevtoolsLayoutProperty,
    ) -> Option<DevtoolsLayoutReading> {
        let selected = self.inner.selected.get_ref();
        let selected = selected.as_ref()?;
        let overrides = self.inner.overrides.borrow();
        Some(
            match overrides
                .get(&(selected.window_id, selected.element_id))
                .and_then(|entry| entry.values.get(property))
            {
                Some(value) => DevtoolsLayoutReading::Authored(value),
                None => selected.computed.reading(property),
            },
        )
    }

    /// Current numeric value. Automatic, empty and non-scalar declarations have no invented seed.
    pub fn layout_value(&self, property: DevtoolsLayoutProperty) -> Option<DevtoolsLayoutValue> {
        self.layout_reading(property)?.value()
    }

    /// Apply one of the options exposed by [`DevtoolsLayoutEnumProperty::options`].
    pub fn set_layout_enum_override(
        &self,
        property: DevtoolsLayoutEnumProperty,
        index: usize,
    ) -> Result<(), DevtoolsOverrideError> {
        if index >= property.options().len() {
            return Err(DevtoolsOverrideError::UnsupportedOption);
        }
        let mut selected = self
            .inner
            .selected
            .get_ref()
            .clone()
            .ok_or(DevtoolsOverrideError::NoSelection)?;
        let mut overrides = self.inner.overrides.borrow_mut();
        let entry = overrides
            .entry((selected.window_id, selected.element_id))
            .or_default();
        entry.restore_pending = false;
        entry.values.set_enum(property, index);
        drop(overrides);
        selected.computed.set_enum_value(property, Some(index));
        let target = selected.window_id;
        self.inner.selected.set(Some(selected));
        self.wake_target(target);
        Ok(())
    }

    /// Current dropdown index for a discrete layout property on the selected element.
    pub fn layout_enum_value(&self, property: DevtoolsLayoutEnumProperty) -> Option<usize> {
        let selected = self.inner.selected.get_ref();
        let selected = selected.as_ref()?;
        self.inner
            .overrides
            .borrow()
            .get(&(selected.window_id, selected.element_id))
            .and_then(|entry| entry.values.get_enum(property))
            .or_else(|| selected.computed.enum_value(property))
    }

    /// Set one primitive-owned visual property on the exact selected trace row.
    pub fn set_style_override(
        &self,
        property: DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), DevtoolsOverrideError> {
        if !property.accepts_value(value) {
            return Err(DevtoolsOverrideError::InvalidValue);
        }
        let mut selected = self
            .inner
            .selected
            .get_ref()
            .clone()
            .ok_or(DevtoolsOverrideError::NoSelection)?;
        if selected.style.value(property).is_none() {
            return Err(DevtoolsOverrideError::UnsupportedProperty);
        }
        let mut overrides = self.inner.style_overrides.borrow_mut();
        let entry = Rc::make_mut(overrides.entry(selected.trace_key()).or_default());
        entry.values.insert(property, value);
        drop(overrides);
        selected.style.set(property, value);
        let target = selected.window_id;
        self.inner.selected.set(Some(selected));
        self.wake_target(target);
        Ok(())
    }

    /// Current editable primitive style value, preferring its transient override.
    pub fn style_value(&self, property: DevtoolsStyleProperty) -> Option<f32> {
        let selected = self.inner.selected.get_ref();
        let selected = selected.as_ref()?;
        self.inner
            .style_overrides
            .borrow()
            .get(&selected.trace_key())
            .and_then(|entry| entry.values.get(&property).copied())
            .or_else(|| selected.style.value(property))
    }

    /// Restore every edited layout and primitive style property on the selected trace.
    pub fn clear_selected_overrides(&self) -> bool {
        let Some(selected) = self.inner.selected.get_ref().clone() else {
            return false;
        };
        let layout_changed = if let Some(entry) = self
            .inner
            .overrides
            .borrow_mut()
            .get_mut(&(selected.window_id, selected.element_id))
        {
            entry.values = LayoutOverrides::default();
            entry.restore_pending = true;
            true
        } else {
            false
        };
        let style_changed = if let Some(entry) = self
            .inner
            .style_overrides
            .borrow_mut()
            .get_mut(&selected.trace_key())
        {
            let entry = Rc::make_mut(entry);
            entry.values.clear();
            // Clearing owns a primitive-layer reset even if a new edit arrives before the frame.
            entry.clear_pending = true;
            true
        } else {
            false
        };
        let changed = layout_changed || style_changed;
        if changed {
            self.wake_target(selected.window_id);
        }
        changed
    }

    pub(super) fn register_target(
        &self,
        window: &Arc<PlatformWindow>,
        redraw_signal: &Rc<Cell<bool>>,
    ) {
        self.register_target_wake(
            window.id(),
            TargetWake {
                window: Arc::downgrade(window),
                redraw_signal: Rc::downgrade(redraw_signal),
            },
        );
    }

    pub(super) fn register_target_wake(&self, window_id: PlatformWindowId, target: TargetWake) {
        self.inner.targets.borrow_mut().insert(window_id, target);
        // Initial activation wakes all targets after the host opens. A window registered into an
        // already-active session needs its own first frame so it can publish tree and geometry.
        if self.is_inspecting() {
            self.wake_target(window_id);
        }
    }

    pub(super) fn unregister_target(&self, window_id: PlatformWindowId) {
        // Publish retirement together: a hovered/tree observer must not edit a retired selection.
        crate::var::batch(|| {
            self.inner.targets.borrow_mut().remove(&window_id);
            self.inner
                .overrides
                .borrow_mut()
                .retain(|(target, _), _| *target != window_id);
            self.inner
                .style_overrides
                .borrow_mut()
                .retain(|key, _| key.element.window_id != window_id);
            if self
                .inner
                .hovered
                .get_ref()
                .as_ref()
                .is_some_and(|selection| selection.window_id == window_id)
            {
                self.inner.hovered.set(None);
            }
            if self
                .inner
                .selected
                .get_ref()
                .as_ref()
                .is_some_and(|selection| selection.window_id == window_id)
            {
                self.inner.selected.set(None);
            }
            if self
                .inner
                .tree
                .get_ref()
                .as_ref()
                .is_some_and(|tree| tree.window_id == window_id)
            {
                self.inner.tree.set(None);
            }
        });
    }

    pub(super) fn wake_target(&self, window_id: PlatformWindowId) {
        let targets = self.inner.targets.borrow();
        let Some(target) = targets.get(&window_id) else {
            return;
        };
        if let Some(signal) = target.redraw_signal.upgrade() {
            signal.set(true);
        }
        if let Some(window) = target.window.upgrade() {
            window.request_redraw();
        }
    }

    pub(super) fn wake_all_targets(&self) {
        let ids: Vec<_> = self.inner.targets.borrow().keys().copied().collect();
        for id in ids {
            self.wake_target(id);
        }
    }

    pub(super) fn set_hovered(&self, selection: Option<DevtoolsSelection>) -> bool {
        if *self.inner.hovered.get_ref() != selection {
            self.inner.hovered.set(selection);
            true
        } else {
            false
        }
    }

    pub(super) fn select(&self, selection: DevtoolsSelection) {
        let target = selection.window_id;
        self.inner.selected.set(Some(selection));
        self.inner
            .selection_revision
            .set(self.inner.selection_revision.get_val().wrapping_add(1));
        self.wake_target(target);
    }

    pub(super) fn set_tree(&self, tree: DevtoolsTreeSnapshot) {
        reconcile_selection_from_tree(&self.inner.hovered, &tree);
        reconcile_selection_from_tree(&self.inner.selected, &tree);
        let projection_is_unchanged = self
            .inner
            .tree
            .get_ref()
            .as_ref()
            .is_some_and(|current| current.has_same_projection(&tree));
        if !projection_is_unchanged {
            self.inner.tree.set(Some(tree));
        }
    }

    pub(super) fn refresh_cached_styles(&self, refreshed: &[Option<DevtoolsSelection>]) {
        let current = self.inner.tree.get_ref();
        let Some(current_tree) = current.as_ref() else {
            return;
        };
        let needs_update = refreshed.iter().flatten().any(|selection| {
            current_tree.elements.iter().any(|element| {
                element.selection.is_same_trace(selection)
                    && element.selection.style != selection.style
            })
        });
        if !needs_update {
            return;
        }
        let mut tree = current_tree.clone();
        drop(current);
        for selection in refreshed.iter().flatten() {
            if let Some(element) = tree
                .elements
                .iter_mut()
                .find(|element| element.selection.is_same_trace(selection))
            {
                element.selection.style = selection.style;
            }
        }
        self.inner.tree.set(Some(tree));
    }

    pub(super) fn overlays_for(&self, window_id: PlatformWindowId) -> Vec<Overlay> {
        if !self.is_inspecting() {
            return Vec::new();
        }
        let mut overlays = Vec::with_capacity(2);
        if let Some(selection) = self
            .inner
            .selected
            .get_ref()
            .clone()
            .filter(|selection| selection.window_id == window_id)
        {
            overlays.push(Overlay {
                bounds: selection.bounds,
                kind: OverlayKind::Selected,
            });
        }
        if let Some(selection) = self
            .inner
            .hovered
            .get_ref()
            .clone()
            .filter(|selection| selection.window_id == window_id)
        {
            overlays.push(Overlay {
                bounds: selection.bounds,
                kind: OverlayKind::Hovered,
            });
        }
        overlays
    }
}
