use std::time::{Duration, Instant};

use crate::{
    semantics::SemanticRole,
    window::automation::{
        AutomationSelector, AutomationWaitTarget, UiAutomationError, WaitForAbsence, WaitForAll,
        WaitForAny, WaitForElement,
    },
};

use super::UiAutomation;

impl UiAutomation {
    /// Wait for one selector to become visible. Additional state and timeout constraints can be
    /// configured on the returned builder before awaiting it.
    pub fn wait_for(&self, selector: AutomationSelector) -> WaitForElement {
        WaitForElement::new(self.clone(), selector)
    }

    pub fn wait_for_id(&self, automation_id: impl Into<String>) -> WaitForElement {
        self.wait_for(AutomationSelector::by_id(automation_id))
    }

    pub fn wait_for_role(&self, role: SemanticRole) -> WaitForElement {
        self.wait_for(AutomationSelector::by_role(role))
    }

    pub fn wait_for_name(&self, name: impl Into<String>) -> WaitForElement {
        self.wait_for(AutomationSelector::by_name(name))
    }

    pub fn wait_for_text(&self, text: impl Into<String>) -> WaitForElement {
        self.wait_for(AutomationSelector::by_text(text))
    }

    /// Wait for the first semantic outcome satisfied by one coherent snapshot.
    ///
    /// Declaration order is priority when multiple targets match simultaneously.
    pub fn wait_for_any<I, Target>(&self, targets: I) -> WaitForAny
    where
        I: IntoIterator<Item = Target>,
        Target: Into<AutomationWaitTarget>,
    {
        WaitForAny::new(self.clone(), targets.into_iter().map(Into::into).collect())
    }

    /// Wait until every target is satisfied by one coherent semantic snapshot.
    ///
    /// Returned element handles preserve declaration order.
    pub fn wait_for_all<I, Target>(&self, targets: I) -> WaitForAll
    where
        I: IntoIterator<Item = Target>,
        Target: Into<AutomationWaitTarget>,
    {
        WaitForAll::new(self.clone(), targets.into_iter().map(Into::into).collect())
    }

    /// Wait until no visible element matches `selector`.
    pub fn wait_for_absent(&self, selector: AutomationSelector) -> WaitForAbsence {
        WaitForAbsence::new(self.clone(), selector)
    }

    pub fn wait_for_id_absent(&self, automation_id: impl Into<String>) -> WaitForAbsence {
        self.wait_for_absent(AutomationSelector::by_id(automation_id))
    }

    /// Advance pending frames until redraw and finite animations settle.
    ///
    /// Intentionally repeating animations remain non-idle and produce
    /// [`UiAutomationError::IdleWaitTimeout`] at `timeout`.
    pub async fn wait_until_idle(&self, timeout: Duration) -> Result<(), UiAutomationError> {
        const POLL_INTERVAL: Duration = Duration::from_millis(4);

        let started = Instant::now();
        loop {
            let remaining = timeout
                .checked_sub(started.elapsed())
                .ok_or(UiAutomationError::IdleWaitTimeout { timeout })?;
            let snapshot = tokio::time::timeout(remaining, self.semantics_snapshot())
                .await
                .map_err(|_| UiAutomationError::IdleWaitTimeout { timeout })??;
            if snapshot.idle {
                return Ok(());
            }
            let remaining = timeout
                .checked_sub(started.elapsed())
                .ok_or(UiAutomationError::IdleWaitTimeout { timeout })?;
            tokio::time::sleep(POLL_INTERVAL.min(remaining)).await;
        }
    }
}
