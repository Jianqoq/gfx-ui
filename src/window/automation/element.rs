use crate::semantics::{AutomationNode, AutomationValue};

use super::{
    AutomationExpectation, AutomationSelector, UiAction, UiAutomation, UiAutomationError,
    WaitForAbsence, WaitForElement, query::resolve_automation_node,
};

/// A semantic element selected by reusable exact semantic criteria.
///
/// The handle does not retain coordinates or an internal element id. Every query/action resolves
/// the selector again, so relayout cannot leave it pointing at a recycled node.
#[derive(Clone)]
pub struct AutomationElement {
    automation: UiAutomation,
    selector: AutomationSelector,
}

impl AutomationElement {
    pub(super) fn new(automation: UiAutomation, selector: AutomationSelector) -> Self {
        Self {
            automation,
            selector,
        }
    }

    pub fn selector(&self) -> &AutomationSelector {
        &self.selector
    }

    pub fn automation_id(&self) -> Option<&str> {
        self.selector.automation_id()
    }

    pub async fn snapshot(&self) -> Result<AutomationNode, UiAutomationError> {
        resolve_automation_node(&self.automation.semantics_snapshot().await?, &self.selector)
    }

    /// Return whether at least one currently visible element still matches this handle's selector.
    pub async fn exists(&self) -> Result<bool, UiAutomationError> {
        self.automation.exists(self.selector.clone()).await
    }

    /// Wait for this selector to reach additional semantic state without rebuilding it.
    pub fn wait(&self) -> WaitForElement {
        self.automation.wait_for(self.selector.clone())
    }

    /// Wait until this selector no longer matches a visible semantic element.
    pub fn wait_for_absent(&self) -> WaitForAbsence {
        self.automation.wait_for_absent(self.selector.clone())
    }

    /// Assert this element's current semantic state without rebuilding its selector.
    pub fn expect(&self) -> AutomationExpectation {
        self.automation.expect(self.selector.clone())
    }

    pub async fn click(&self) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::ClickElement {
                selector: self.selector.clone(),
            })
            .await
    }

    pub async fn focus(&self) -> Result<(), UiAutomationError> {
        self.focus_with_visibility(true).await
    }

    /// Programmatically focus this element, independently of its visible keyboard affordance.
    /// Both values retain Programmatic origin; false does not synthesize pointer focus.
    pub async fn focus_with_visibility(
        &self,
        focus_visible: bool,
    ) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::FocusElement {
                selector: self.selector.clone(),
                focus_visible,
            })
            .await
    }

    pub async fn hover(&self) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::HoverElement {
                selector: self.selector.clone(),
            })
            .await
    }

    /// Focus the element and send text through the normal keyboard input path.
    pub async fn type_text(&self, text: impl Into<String>) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::TypeTextElement {
                selector: self.selector.clone(),
                text: text.into(),
            })
            .await
    }

    /// Replace the value through the control's semantic setter.
    ///
    /// Unlike [`Self::type_text`], this does not require focus and does not synthesize keyboard
    /// input; the component still applies its normal normalization and validation rules.
    pub async fn set_value(
        &self,
        value: impl Into<AutomationValue>,
    ) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::SetElementValue {
                selector: self.selector.clone(),
                value: value.into(),
            })
            .await
    }

    /// Begin at the element's current center and drag to a logical window coordinate.
    pub async fn drag_to(
        &self,
        position: (f32, f32),
        steps: usize,
    ) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::DragElement {
                selector: self.selector.clone(),
                to: position,
                steps,
            })
            .await
    }

    /// Hover the element before routing a wheel event to the scrollable control under it.
    pub async fn scroll(&self, delta_x: f32, delta_y: f32) -> Result<(), UiAutomationError> {
        self.hover().await?;
        self.automation.scroll(delta_x, delta_y).await
    }

    /// Bring the element center through standard ancestor ScrollBar controls into the window.
    pub async fn scroll_into_view(&self) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::ScrollElementIntoView {
                selector: self.selector.clone(),
            })
            .await
    }

    /// Materialize one logical item in a virtualized collection without requiring it to have
    /// current layout bounds.
    pub async fn scroll_to_index(&self, index: usize) -> Result<(), UiAutomationError> {
        self.automation
            .applied(UiAction::ScrollElementToIndex {
                selector: self.selector.clone(),
                index,
            })
            .await
    }

    pub async fn is_focused(&self) -> Result<bool, UiAutomationError> {
        Ok(self.snapshot().await?.focused)
    }

    pub async fn is_enabled(&self) -> Result<bool, UiAutomationError> {
        Ok(!self.snapshot().await?.disabled)
    }

    pub async fn pressed(&self) -> Result<Option<bool>, UiAutomationError> {
        Ok(self.snapshot().await?.pressed)
    }

    pub async fn checked(&self) -> Result<Option<bool>, UiAutomationError> {
        Ok(self.snapshot().await?.checked)
    }

    pub async fn selected(&self) -> Result<Option<bool>, UiAutomationError> {
        Ok(self.snapshot().await?.selected)
    }

    pub async fn expanded(&self) -> Result<Option<bool>, UiAutomationError> {
        Ok(self.snapshot().await?.expanded)
    }

    pub async fn item_count(&self) -> Result<Option<usize>, UiAutomationError> {
        Ok(self.snapshot().await?.item_count)
    }

    pub async fn is_index_scrollable(&self) -> Result<bool, UiAutomationError> {
        Ok(self.snapshot().await?.index_scrollable)
    }

    pub async fn value(&self) -> Result<Option<AutomationValue>, UiAutomationError> {
        Ok(self.snapshot().await?.value)
    }
}

#[cfg(test)]
mod tests {
    use crate::window::{
        app_event::AppEvent, automation::AutomationChangeHub, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindowId,
    };

    use super::*;

    #[test]
    fn element_state_builders_reuse_the_handle_selector() {
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        let element = AutomationElement::new(automation.clone(), AutomationSelector::by_id("row"));
        let runtime = tokio::runtime::Runtime::new().unwrap();

        let invalid_matcher = runtime.block_on(async { element.wait().value_contains("").await });
        assert!(matches!(
            invalid_matcher,
            Err(UiAutomationError::EmptySemanticTextMatcher)
        ));

        let invalid = AutomationElement::new(automation, AutomationSelector::by_id(""));
        let invalid_absence = runtime.block_on(async { invalid.wait_for_absent().await });
        assert_eq!(invalid_absence, Err(UiAutomationError::InvalidSelector));

        let _: AutomationExpectation = element.expect();
    }
}
