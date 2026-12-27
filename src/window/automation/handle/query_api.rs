use crate::{
    semantics::{AutomationSnapshot, SemanticRole},
    window::automation::{
        AutomationElement, AutomationSelector, UiAction, UiActionOutput, UiAutomationError,
        query::{
            AutomationSnapshotQuery, automation_selector_exists, resolve_automation_node,
            try_resolve_automation_node,
        },
    },
};

use super::UiAutomation;

impl UiAutomation {
    /// Return a coherent semantic snapshot, rendering pending UI work first when necessary.
    pub async fn semantics_snapshot(&self) -> Result<AutomationSnapshot, UiAutomationError> {
        self.semantics_snapshot_with_source(None).await
    }

    pub(in crate::window::automation) async fn semantics_snapshot_for_wait(
        &self,
        source: u64,
    ) -> Result<AutomationSnapshot, UiAutomationError> {
        self.semantics_snapshot_with_source(Some(source)).await
    }

    async fn semantics_snapshot_with_source(
        &self,
        source: Option<u64>,
    ) -> Result<AutomationSnapshot, UiAutomationError> {
        match self
            .perform_with_change_source(UiAction::SnapshotSemantics, source)
            .await?
        {
            UiActionOutput::Semantics(snapshot) => Ok(snapshot),
            _ => Err(UiAutomationError::ActionFailed(
                "semantic snapshot returned no semantic tree".into(),
            )),
        }
    }

    /// Find one currently visible element by exact semantic criteria.
    pub async fn find(
        &self,
        selector: AutomationSelector,
    ) -> Result<AutomationElement, UiAutomationError> {
        resolve_automation_node(&self.semantics_snapshot().await?, &selector)?;
        Ok(AutomationElement::new(self.clone(), selector))
    }

    /// Resolve a stable automation id and return a handle that re-resolves it for every action.
    pub async fn find_by_id(
        &self,
        automation_id: impl Into<String>,
    ) -> Result<AutomationElement, UiAutomationError> {
        self.find(AutomationSelector::by_id(automation_id)).await
    }

    pub async fn find_by_role(
        &self,
        role: SemanticRole,
    ) -> Result<AutomationElement, UiAutomationError> {
        self.find(AutomationSelector::by_role(role)).await
    }

    pub async fn find_by_name(
        &self,
        name: impl Into<String>,
    ) -> Result<AutomationElement, UiAutomationError> {
        self.find(AutomationSelector::by_name(name)).await
    }

    pub async fn find_by_text(
        &self,
        text: impl Into<String>,
    ) -> Result<AutomationElement, UiAutomationError> {
        self.find(AutomationSelector::by_text(text)).await
    }

    /// Find every currently visible match in semantic depth-first tree order.
    ///
    /// Each returned handle carries a zero-based [`AutomationSelector::nth`] occurrence and
    /// re-evaluates that occurrence before later queries or actions. Prefer stable automation ids
    /// when controls can reorder between this call and the interaction.
    pub async fn find_all(
        &self,
        selector: AutomationSelector,
    ) -> Result<Vec<AutomationElement>, UiAutomationError> {
        let snapshot = self.semantics_snapshot().await?;
        let query = AutomationSnapshotQuery::new(&snapshot);
        let matches = query.try_resolve_nodes(&selector)?;
        if matches.is_empty() {
            return Ok(Vec::new());
        }
        if selector.match_index().is_some() {
            return Ok(vec![AutomationElement::new(self.clone(), selector)]);
        }
        Ok((0..matches.len())
            .map(|index| AutomationElement::new(self.clone(), selector.clone().nth(index)))
            .collect())
    }

    pub async fn find_all_by_role(
        &self,
        role: SemanticRole,
    ) -> Result<Vec<AutomationElement>, UiAutomationError> {
        self.find_all(AutomationSelector::by_role(role)).await
    }

    pub async fn find_all_by_name(
        &self,
        name: impl Into<String>,
    ) -> Result<Vec<AutomationElement>, UiAutomationError> {
        self.find_all(AutomationSelector::by_name(name)).await
    }

    pub async fn find_all_by_text(
        &self,
        text: impl Into<String>,
    ) -> Result<Vec<AutomationElement>, UiAutomationError> {
        self.find_all(AutomationSelector::by_text(text)).await
    }

    /// Count current matches without requiring the selector to be unique.
    pub async fn count(&self, selector: AutomationSelector) -> Result<usize, UiAutomationError> {
        let snapshot = self.semantics_snapshot().await?;
        Ok(AutomationSnapshotQuery::new(&snapshot)
            .try_resolve_nodes(&selector)?
            .len())
    }

    /// Find one optional element without treating normal absence as an error.
    ///
    /// Duplicate matches still return [`UiAutomationError::AmbiguousElement`]; use [`Self::exists`]
    /// when only the presence of one or more matches matters.
    pub async fn try_find(
        &self,
        selector: AutomationSelector,
    ) -> Result<Option<AutomationElement>, UiAutomationError> {
        let snapshot = self.semantics_snapshot().await?;
        Ok(try_resolve_automation_node(&snapshot, &selector)?
            .map(|_| AutomationElement::new(self.clone(), selector)))
    }

    pub async fn try_find_by_id(
        &self,
        automation_id: impl Into<String>,
    ) -> Result<Option<AutomationElement>, UiAutomationError> {
        self.try_find(AutomationSelector::by_id(automation_id))
            .await
    }

    pub async fn try_find_by_role(
        &self,
        role: SemanticRole,
    ) -> Result<Option<AutomationElement>, UiAutomationError> {
        self.try_find(AutomationSelector::by_role(role)).await
    }

    pub async fn try_find_by_name(
        &self,
        name: impl Into<String>,
    ) -> Result<Option<AutomationElement>, UiAutomationError> {
        self.try_find(AutomationSelector::by_name(name)).await
    }

    pub async fn try_find_by_text(
        &self,
        text: impl Into<String>,
    ) -> Result<Option<AutomationElement>, UiAutomationError> {
        self.try_find(AutomationSelector::by_text(text)).await
    }

    /// Return whether at least one visible element matches `selector`.
    ///
    /// Unlike [`Self::try_find`], multiple target matches count as present. An ambiguous `within`
    /// ancestor remains an error because the hierarchy constraint itself is invalid.
    pub async fn exists(&self, selector: AutomationSelector) -> Result<bool, UiAutomationError> {
        automation_selector_exists(&self.semantics_snapshot().await?, &selector)
    }
}
