use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use super::{
    SemanticBool, SemanticChildren, SemanticCount, SemanticNumericRange, SemanticOrientation,
    SemanticPopup, SemanticRole, SemanticTableSource, SemanticTarget, SemanticTargets,
    SemanticText, SemanticValue,
};

/// Determines when component-managed labels may name a control.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AssociatedLabelPolicy {
    /// Supply related labels when there is no resolved explicit reference.
    #[default]
    AfterResolvedReferences,
    /// Generate a label reference only when the author has not declared one.
    GeneratedReference,
    /// Use visible host-language labels after explicit references and a nonblank name.
    NativeFallback,
}

#[derive(Clone, Default)]
pub(crate) struct SemanticProperties {
    pub(crate) logical_children: Option<SemanticChildren>,
    pub(crate) automation_id: Option<String>,
    pub(crate) role: SemanticRole,
    pub(crate) role_description: Option<SemanticText>,
    pub(crate) heading_level: Option<std::num::NonZeroUsize>,
    pub(crate) orientation: Option<SemanticOrientation>,
    pub(crate) name: Option<SemanticText>,
    pub(crate) name_from_content: bool,
    pub(crate) name_from_descendant_text: bool,
    pub(crate) exclude_from_descendant_text: bool,
    pub(crate) url: Option<SemanticText>,
    pub(crate) value: Option<SemanticValue>,
    pub(crate) placeholder: Option<SemanticText>,
    pub(crate) value_text: Option<SemanticText>,
    pub(crate) numeric_range: Option<SemanticNumericRange>,
    pub(crate) value_settable: bool,
    pub(crate) checked: Option<SemanticBool>,
    pub(crate) pressed: Option<SemanticBool>,
    pub(crate) indeterminate: Option<SemanticBool>,
    pub(crate) invalid: Option<SemanticBool>,
    pub(crate) selected: Option<SemanticBool>,
    pub(crate) expanded: Option<SemanticBool>,
    pub(crate) expansion_action: bool,
    pub(crate) item_count: Option<SemanticCount>,
    pub(crate) table_part: Option<SemanticTableSource>,
    pub(crate) active_descendant: Option<SemanticTarget>,
    pub(crate) accessibility_activation_focus: Option<SemanticTarget>,
    pub(crate) controls: Option<SemanticTargets>,
    pub(crate) labelled_by: Option<SemanticTargets>,
    pub(crate) associated_labels: Option<SemanticTargets>,
    pub(crate) associated_label_policy: AssociatedLabelPolicy,
    pub(crate) described_by: Option<SemanticTargets>,
    pub(crate) error_message: Option<SemanticTarget>,
    pub(crate) has_popup: Option<SemanticPopup>,
    pub(crate) multiselectable: Option<SemanticBool>,
    pub(crate) read_only: Option<SemanticBool>,
    pub(crate) required: Option<SemanticBool>,
    pub(crate) disabled: Option<SemanticBool>,
    pub(crate) multiline: Option<SemanticBool>,
    pub(crate) protected: Option<SemanticBool>,
    pub(crate) current_page: Option<SemanticBool>,
    pub(crate) index_scrollable: bool,
    pub(crate) clips_children: bool,
    pub(crate) modal: bool,
    pub(crate) excluded: bool,
}

impl SemanticProperties {
    /// Only static roles can outlive their input domain. Keep their identity and naming sources
    /// without carrying over control state, relationships that drive input, or native actions.
    pub(crate) fn into_passive_exit_root(self) -> Option<Self> {
        matches!(
            self.role,
            SemanticRole::Image
                | SemanticRole::Label
                | SemanticRole::Heading
                | SemanticRole::Paragraph
                | SemanticRole::Caption
                | SemanticRole::Separator
        )
        .then(|| Self {
            automation_id: self.automation_id,
            role: self.role,
            role_description: self.role_description,
            heading_level: self.heading_level,
            orientation: self.orientation,
            name: self.name,
            name_from_content: self.name_from_content,
            exclude_from_descendant_text: self.exclude_from_descendant_text,
            labelled_by: self.labelled_by,
            associated_labels: self.associated_labels,
            associated_label_policy: self.associated_label_policy,
            described_by: self.described_by,
            disabled: self.disabled,
            protected: self.protected,
            ..Self::default()
        })
    }

    pub(crate) fn is_explicit(&self) -> bool {
        self.logical_children.is_some()
            || self.role != SemanticRole::Generic
            || self.role_description.is_some()
            || self.heading_level.is_some()
            || self.orientation.is_some()
            || self.automation_id.is_some()
            || self.name.is_some()
            || self.url.is_some()
            || self.value.is_some()
            || self.placeholder.is_some()
            || self.value_text.is_some()
            || self.numeric_range.is_some()
            || self.value_settable
            || self.checked.is_some()
            || self.pressed.is_some()
            || self.indeterminate.is_some()
            || self.invalid.is_some()
            || self.selected.is_some()
            || self.expanded.is_some()
            || self.expansion_action
            || self.item_count.is_some()
            || self.active_descendant.is_some()
            || self.accessibility_activation_focus.is_some()
            || self.controls.is_some()
            || self.labelled_by.is_some()
            || self.associated_labels.is_some()
            || self.described_by.is_some()
            || self.error_message.is_some()
            || self.has_popup.is_some()
            || self.multiselectable.is_some()
            || self.read_only.is_some()
            || self.required.is_some()
            || self.disabled.is_some()
            || self.multiline.is_some()
            || self.protected.is_some()
            || self.current_page.is_some()
            || self.index_scrollable
            || self.clips_children
            || self.modal
            || self.excluded
    }
}

#[derive(Default)]
struct SemanticsInner {
    properties: SemanticProperties,
    redraw_signal: Option<Rc<Cell<bool>>>,
}

/// A weak reference to one real widget's semantic metadata, independent of its painted geometry.
/// Removal from the layout ancestry or retirement of the widget invalidates this reference.
#[derive(Clone)]
pub struct SemanticNodeRef {
    pub(crate) id: crate::ids::ElementId,
    metadata: Weak<RefCell<SemanticsInner>>,
}
impl SemanticNodeRef {
    pub fn id(&self) -> crate::ids::ElementId {
        self.id
    }
    pub(crate) fn read(&self) -> Option<SemanticProperties> {
        self.metadata
            .upgrade()
            .map(|inner| inner.borrow().properties.clone())
    }
}

/// Shared metadata handle used by components to expose live semantic state without subscriptions.
#[derive(Clone, Default)]
pub struct SemanticsHandle(Rc<RefCell<SemanticsInner>>);

impl SemanticsHandle {
    pub(crate) fn with_redraw_signal(redraw_signal: Rc<Cell<bool>>) -> Self {
        Self(Rc::new(RefCell::new(SemanticsInner {
            properties: SemanticProperties::default(),
            redraw_signal: Some(redraw_signal),
        })))
    }

    pub(crate) fn set_redraw_signal(&self, redraw_signal: Rc<Cell<bool>>) {
        self.0.borrow_mut().redraw_signal = Some(redraw_signal);
    }

    pub(crate) fn node_ref(&self, id: crate::ids::ElementId) -> SemanticNodeRef {
        SemanticNodeRef {
            id,
            metadata: Rc::downgrade(&self.0),
        }
    }

    /// Replace the visual child projection with explicit logical descendants. These references
    /// retain metadata when their rows are not painted, without granting hidden input actions.
    /// Only live descendants of this owner in the current semantic domain are published.
    pub fn set_logical_children(&self, children: impl Into<SemanticChildren>) {
        self.0.borrow_mut().properties.logical_children = Some(children.into());
        self.request_redraw();
    }
    /// Restore ordinary visibility-based child traversal.
    pub fn clear_logical_children(&self) {
        self.0.borrow_mut().properties.logical_children = None;
        self.request_redraw();
    }

    pub fn set_automation_id(&self, automation_id: impl Into<String>) {
        self.0.borrow_mut().properties.automation_id = Some(automation_id.into());
        self.request_redraw();
    }

    pub fn clear_automation_id(&self) {
        self.0.borrow_mut().properties.automation_id = None;
        self.request_redraw();
    }

    /// Publish current-page state without turning the item into a selected option.
    pub fn set_current_page(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.current_page = Some(value.into());
        self.request_redraw();
    }

    pub fn clear_current_page(&self) {
        self.0.borrow_mut().properties.current_page = None;
        self.request_redraw();
    }

    pub fn set_role(&self, role: SemanticRole) {
        self.0.borrow_mut().properties.role = role;
        self.request_redraw();
    }

    /// Localized role text for assistive technology. The intrinsic role and actions are unchanged.
    pub fn set_role_description(&self, description: impl Into<SemanticText>) {
        self.0.borrow_mut().properties.role_description = Some(description.into());
        self.request_redraw();
    }

    pub fn clear_role_description(&self) {
        self.0.borrow_mut().properties.role_description = None;
        self.request_redraw();
    }

    pub(crate) fn role(&self) -> SemanticRole {
        self.0.borrow().properties.role
    }

    /// Positive by construction; headings may use levels beyond the HTML h1-h6 elements.
    pub fn set_heading_level(&self, level: std::num::NonZeroUsize) {
        self.0.borrow_mut().properties.heading_level = Some(level);
        self.request_redraw();
    }

    pub fn clear_heading_level(&self) {
        self.0.borrow_mut().properties.heading_level = None;
        self.request_redraw();
    }

    pub fn clear_role(&self) {
        self.set_role(SemanticRole::Generic);
    }

    pub fn set_orientation(&self, orientation: SemanticOrientation) {
        self.0.borrow_mut().properties.orientation = Some(orientation);
        self.request_redraw();
    }

    pub fn clear_orientation(&self) {
        self.0.borrow_mut().properties.orientation = None;
        self.request_redraw();
    }

    pub fn set_name(&self, name: impl Into<SemanticText>) {
        self.replace_name(Some(name.into()), false);
    }

    /// Supply a node's own semantic text before its children when used as a label or description.
    /// The text still appears as the declared name in automation snapshots. An explicit name
    /// assigned with `set_name` replaces this content-based source.
    pub fn set_name_from_content(&self, text: impl Into<SemanticText>) {
        self.replace_name(Some(text.into()), true);
    }

    /// Let visible, passive Text descendants supply the ordinary platform name fallback.
    /// Authored names and label relationships keep their usual precedence. Unnamed button
    /// roots can opt in without changing the semantics of Text elsewhere in the scene.
    pub fn set_name_from_descendant_text(&self, value: bool) {
        let mut inner = self.0.borrow_mut();
        if inner.properties.name_from_descendant_text != value {
            inner.properties.name_from_descendant_text = value;
            drop(inner);
            self.request_redraw();
        }
    }

    /// Omit this node's passive visual text from ancestor name inference.
    /// Use for a painted copy of text already declared by the name owner.
    /// Explicit semantic names, relations, and the text's own descendants remain available.
    pub fn set_excluded_from_descendant_text(&self, excluded: bool) {
        let mut inner = self.0.borrow_mut();
        if inner.properties.exclude_from_descendant_text != excluded {
            inner.properties.exclude_from_descendant_text = excluded;
            drop(inner);
            self.request_redraw();
        }
    }

    pub fn clear_name(&self) {
        self.replace_name(None, false);
    }

    fn replace_name(&self, name: Option<SemanticText>, from_content: bool) {
        let mut inner = self.0.borrow_mut();
        inner.properties.name_from_content = from_content;
        let retired = std::mem::replace(&mut inner.properties.name, name);
        drop(inner);
        drop(retired);
        self.request_redraw();
    }

    /// Publish an address verbatim. This is metadata, not a navigation request.
    pub fn set_url(&self, url: impl Into<SemanticText>) {
        let url = url.into();
        let retired = self.0.borrow_mut().properties.url.replace(url);
        // Application-owned computed sources may read/reconfigure metadata from Drop.
        // Publish the replacement before releasing the old source outside the borrow.
        drop(retired);
        self.request_redraw();
    }

    pub fn clear_url(&self) {
        let retired = self.0.borrow_mut().properties.url.take();
        drop(retired);
        self.request_redraw();
    }

    pub fn set_value(&self, value: impl Into<SemanticValue>) {
        self.0.borrow_mut().properties.value = Some(value.into());
        self.request_redraw();
    }

    pub fn clear_value(&self) {
        self.0.borrow_mut().properties.value = None;
        self.request_redraw();
    }

    /// Publish an editing hint independently of the control's accessible name and value.
    pub fn set_placeholder(&self, placeholder: impl Into<SemanticText>) {
        let source = placeholder.into();
        let retired = self.0.borrow_mut().properties.placeholder.replace(source);
        // Computed sources may reenter the metadata when their last reference is dropped.
        drop(retired);
        self.request_redraw();
    }

    pub fn clear_placeholder(&self) {
        let retired = self.0.borrow_mut().properties.placeholder.take();
        drop(retired);
        self.request_redraw();
    }

    /// Publish readable numeric value text without changing the raw value or its actions.
    pub fn set_value_text(&self, value_text: impl Into<SemanticText>) {
        let value_text = value_text.into();
        let retired = self
            .0
            .borrow_mut()
            .properties
            .value_text
            .replace(value_text);
        // A retired computed source can reenter metadata from Drop. Publish first and release
        // outside the borrow so its newer declaration remains authoritative.
        drop(retired);
        self.request_redraw();
    }

    pub fn clear_value_text(&self) {
        let retired = self.0.borrow_mut().properties.value_text.take();
        drop(retired);
        self.request_redraw();
    }

    pub fn set_numeric_range(&self, range: SemanticNumericRange) {
        self.0.borrow_mut().properties.numeric_range = Some(range);
        self.request_redraw();
    }

    pub fn clear_numeric_range(&self) {
        self.0.borrow_mut().properties.numeric_range = None;
        self.request_redraw();
    }

    /// Enable or disable an already registered value setter (for example, reactive readonly).
    /// This publishes availability; it does not install a setter callback.
    pub fn set_value_settable(&self, value_settable: bool) {
        self.0.borrow_mut().properties.value_settable = value_settable;
        self.request_redraw();
    }

    /// The on/off state of a toggle button, independent of checkbox checked state.
    pub fn set_pressed(&self, pressed: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.pressed = Some(pressed.into());
        self.request_redraw();
    }
    pub fn clear_pressed(&self) {
        self.0.borrow_mut().properties.pressed = None;
        self.request_redraw();
    }

    pub fn set_checked(&self, checked: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.checked = Some(checked.into());
        self.request_redraw();
    }

    pub fn clear_checked(&self) {
        self.0.borrow_mut().properties.checked = None;
        self.request_redraw();
    }

    /// Publish mixed state separately: an indeterminate checkbox may retain either checked value.
    pub fn set_indeterminate(&self, indeterminate: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.indeterminate = Some(indeterminate.into());
        self.request_redraw();
    }

    pub fn clear_indeterminate(&self) {
        self.0.borrow_mut().properties.indeterminate = None;
        self.request_redraw();
    }

    pub fn set_invalid(&self, invalid: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.invalid = Some(invalid.into());
        self.request_redraw();
    }

    pub fn clear_invalid(&self) {
        self.0.borrow_mut().properties.invalid = None;
        self.request_redraw();
    }

    pub fn set_selected(&self, selected: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.selected = Some(selected.into());
        self.request_redraw();
    }

    pub fn clear_selected(&self) {
        self.0.borrow_mut().properties.selected = None;
        self.request_redraw();
    }

    pub fn set_expanded(&self, expanded: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.expanded = Some(expanded.into());
        self.request_redraw();
    }

    pub fn clear_expanded(&self) {
        let mut inner = self.0.borrow_mut();
        inner.properties.expanded = None;
        inner.properties.expansion_action = false;
        drop(inner);
        self.request_redraw();
    }

    /// Declare whether the element's click/activation handler applies expansion requests.
    pub fn set_expansion_action(&self, enabled: bool) {
        self.0.borrow_mut().properties.expansion_action = enabled;
        self.request_redraw();
    }

    /// Publish the total number of logical items, including items not currently materialized.
    pub fn set_item_count(&self, item_count: impl Into<SemanticCount>) {
        self.0.borrow_mut().properties.item_count = Some(item_count.into());
        self.request_redraw();
    }

    pub fn clear_item_count(&self) {
        self.0.borrow_mut().properties.item_count = None;
        self.request_redraw();
    }

    /// Publish a table dimension or position for an existing table, row or cell role.
    pub fn set_table_part(&self, part: impl Into<SemanticTableSource>) {
        let part = part.into();
        let retired = self.0.borrow_mut().properties.table_part.replace(part);
        drop(retired);
        self.request_redraw();
    }

    pub fn clear_table_part(&self) {
        let retired = self.0.borrow_mut().properties.table_part.take();
        drop(retired);
        self.request_redraw();
    }

    /// Establish this input owner before native semantic activation, without changing pointer
    /// focus policy. Focus callbacks complete before the original activation is dispatched.
    pub fn set_accessibility_activation_focus(&self, target: impl Into<SemanticTarget>) {
        self.0
            .borrow_mut()
            .properties
            .accessibility_activation_focus = Some(target.into());
        self.request_redraw();
    }
    pub fn clear_accessibility_activation_focus(&self) {
        self.0
            .borrow_mut()
            .properties
            .accessibility_activation_focus = None;
        self.request_redraw();
    }

    /// Publish the live descendant navigated by a composite control that retains DOM focus.
    pub fn set_active_descendant(&self, target: impl Into<SemanticTarget>) {
        self.0.borrow_mut().properties.active_descendant = Some(target.into());
        self.request_redraw();
    }

    pub fn clear_active_descendant(&self) {
        self.0.borrow_mut().properties.active_descendant = None;
        self.request_redraw();
    }

    pub(crate) fn set_index_scrollable(&self, index_scrollable: bool) {
        self.0.borrow_mut().properties.index_scrollable = index_scrollable;
        self.request_redraw();
    }

    /// Declare that descendants are visually and interactively clipped to this element.
    pub fn set_clips_children(&self, clips_children: bool) {
        self.0.borrow_mut().properties.clips_children = clips_children;
        self.request_redraw();
    }

    /// Declare that this semantic subtree is the active modal interaction domain.
    pub fn set_modal(&self, modal: bool) {
        self.0.borrow_mut().properties.modal = modal;
        self.request_redraw();
    }

    /// Exclude this node and its descendants from semantic snapshots.
    pub fn set_excluded(&self, excluded: bool) {
        self.0.borrow_mut().properties.excluded = excluded;
        self.request_redraw();
    }

    /// Publish controlled elements, corresponding to ARIA controls. Hidden, stale and
    /// out-of-domain targets are omitted from snapshots; order is preserved without duplicates.
    pub fn set_controls(&self, value: impl Into<SemanticTargets>) {
        self.0.borrow_mut().properties.controls = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_controls(&self) {
        self.0.borrow_mut().properties.controls = None;
        self.request_redraw();
    }

    /// Publish ordered label relationships; missing/hidden targets are omitted from snapshots.
    pub fn set_labelled_by(&self, value: impl Into<SemanticTargets>) {
        self.0.borrow_mut().properties.labelled_by = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_labelled_by(&self) {
        self.0.borrow_mut().properties.labelled_by = None;
        self.request_redraw();
    }

    /// Track associated Label widgets independently of application-declared label references.
    /// Their precedence is selected by [Self::set_associated_label_policy].
    pub fn set_associated_labels(&self, value: impl Into<SemanticTargets>) {
        let value = value.into();
        let retired = self
            .0
            .borrow_mut()
            .properties
            .associated_labels
            .replace(value);
        drop(retired);
        self.request_redraw();
    }

    /// Select precedence for associated labels without changing their activation relations.
    pub fn set_associated_label_policy(&self, policy: AssociatedLabelPolicy) {
        let mut inner = self.0.borrow_mut();
        if inner.properties.associated_label_policy != policy {
            inner.properties.associated_label_policy = policy;
            drop(inner);
            self.request_redraw();
        }
    }

    /// Use associated labels only when the control has no nonblank explicit name.
    /// Enable this for native HTML-style controls whose host-language labels are fallbacks.
    pub fn set_associated_labels_fallback(&self, fallback: bool) {
        self.set_associated_label_policy(if fallback {
            AssociatedLabelPolicy::NativeFallback
        } else {
            AssociatedLabelPolicy::AfterResolvedReferences
        });
    }

    /// Publish ordered description relationships in the current semantic domain.
    pub fn set_described_by(&self, value: impl Into<SemanticTargets>) {
        self.0.borrow_mut().properties.described_by = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_described_by(&self) {
        self.0.borrow_mut().properties.described_by = None;
        self.request_redraw();
    }

    /// Associate a validation error without implicitly setting invalid or moving focus.
    pub fn set_error_message(&self, value: impl Into<SemanticTarget>) {
        self.0.borrow_mut().properties.error_message = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_error_message(&self) {
        self.0.borrow_mut().properties.error_message = None;
        self.request_redraw();
    }

    /// Declare semantic unavailability without changing native focus or event-routing policy.
    /// Composite handlers still guard their actions, like an ARIA-disabled focusable control.
    pub fn set_disabled(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.disabled = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_disabled(&self) {
        self.0.borrow_mut().properties.disabled = None;
        self.request_redraw();
    }

    /// Declare a required value without introducing a validation or submission policy.
    pub fn set_required(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.required = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_required(&self) {
        self.0.borrow_mut().properties.required = None;
        self.request_redraw();
    }

    /// Declare popup kind without installing focus, activation or expansion behavior.
    pub fn set_has_popup(&self, kind: SemanticPopup) {
        self.0.borrow_mut().properties.has_popup = Some(kind);
        self.request_redraw();
    }
    pub fn clear_has_popup(&self) {
        self.0.borrow_mut().properties.has_popup = None;
        self.request_redraw();
    }
    /// Declare a selectable container's multiple-selection policy, independently of its children.
    pub fn set_multiselectable(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.multiselectable = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_multiselectable(&self) {
        self.0.borrow_mut().properties.multiselectable = None;
        self.request_redraw();
    }

    /// Publish read-only metadata; component handlers still own mutation policy.
    pub fn set_read_only(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.read_only = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_read_only(&self) {
        self.0.borrow_mut().properties.read_only = None;
        self.request_redraw();
    }

    /// Declare whether a text field accepts multiple lines.
    /// Declare a live password policy. Snapshots redact text, and native TextField uses
    /// the platform password role. The actual SetValue channel remains writable when enabled.
    pub fn set_protected(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.protected = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_protected(&self) {
        self.0.borrow_mut().properties.protected = None;
        self.request_redraw();
    }

    pub fn set_multiline(&self, value: impl Into<SemanticBool>) {
        self.0.borrow_mut().properties.multiline = Some(value.into());
        self.request_redraw();
    }
    pub fn clear_multiline(&self) {
        self.0.borrow_mut().properties.multiline = None;
        self.request_redraw();
    }

    pub(crate) fn read(&self) -> SemanticProperties {
        self.0.borrow().properties.clone()
    }

    fn request_redraw(&self) {
        if let Some(redraw_signal) = &self.0.borrow().redraw_signal {
            redraw_signal.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_structural_semantics_requests_registration_frame() {
        let redraw = Rc::new(Cell::new(false));
        let handle = SemanticsHandle::with_redraw_signal(redraw.clone());

        handle.set_automation_id("late-bound");
        handle.set_item_count(12);
        handle.set_clips_children(true);
        handle.set_modal(true);
        handle.set_excluded(true);

        assert!(redraw.get());
        assert_eq!(handle.read().automation_id.as_deref(), Some("late-bound"));
        assert_eq!(handle.read().item_count.unwrap().read(), 12);
        assert!(handle.read().clips_children);
        assert!(handle.read().modal);
        assert!(handle.read().excluded);
    }

    #[test]
    fn clearing_expansion_state_also_removes_its_action_contract() {
        let handle = SemanticsHandle::default();
        handle.set_expanded(true);
        handle.set_expansion_action(true);

        handle.clear_expanded();

        let properties = handle.read();
        assert!(properties.expanded.is_none());
        assert!(!properties.expansion_action);
    }

    #[test]
    fn mixed_and_validation_metadata_are_explicit_reactive_and_clearable() {
        let handle = SemanticsHandle::default();
        let mixed = crate::var::StateCell::new(true);
        let invalid = crate::var::StateCell::new(true);
        handle.set_indeterminate(&mixed);
        handle.set_invalid(&invalid);
        assert!(handle.read().is_explicit());
        assert!(handle.read().indeterminate.as_ref().unwrap().read());
        assert!(handle.read().invalid.as_ref().unwrap().read());
        mixed.set(false);
        invalid.set(false);
        assert!(!handle.read().indeterminate.as_ref().unwrap().read());
        assert!(!handle.read().invalid.as_ref().unwrap().read());
        handle.clear_indeterminate();
        handle.clear_invalid();
        assert!(!handle.read().is_explicit());
    }

    #[test]
    fn orientation_is_explicit_and_clearable() {
        let handle = SemanticsHandle::default();
        handle.set_orientation(SemanticOrientation::Horizontal);
        assert!(handle.read().is_explicit());
        assert_eq!(
            handle.read().orientation,
            Some(SemanticOrientation::Horizontal)
        );

        handle.clear_orientation();
        assert_eq!(handle.read().orientation, None);
        assert!(!handle.read().is_explicit());
    }
    #[test]
    fn popup_and_multiple_selection_metadata_are_independent_live_and_clearable() {
        let redraw = Rc::new(Cell::new(false));
        let handle = SemanticsHandle::with_redraw_signal(redraw.clone());
        assert!(!handle.read().is_explicit());
        let multiple = crate::var::StateCell::new(false);
        handle.set_has_popup(SemanticPopup::ListBox);
        handle.set_multiselectable(&multiple);
        assert!(redraw.get());
        assert!(handle.read().is_explicit());
        assert_eq!(handle.read().has_popup, Some(SemanticPopup::ListBox));
        assert!(!handle.read().multiselectable.as_ref().unwrap().read());
        multiple.set(true);
        assert!(handle.read().multiselectable.as_ref().unwrap().read());
        assert!(!handle.read().expansion_action);
        assert!(handle.read().selected.is_none());
        handle.clear_has_popup();
        handle.clear_multiselectable();
        assert!(!handle.read().is_explicit());
    }
}
