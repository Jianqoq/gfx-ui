use std::{
    future::{Future, IntoFuture},
    pin::Pin,
    time::Duration,
};

use super::{AutomationWaitTarget, DEFAULT_TIMEOUT, poll_semantics, wait_target_match};
use crate::window::automation::{
    AutomationElement, UiAutomation, UiAutomationError, query::AutomationSnapshotQuery,
};

/// Configurable, awaitable barrier for several semantic UI states.
///
/// Every target is evaluated against the same snapshot. This avoids both repeated snapshot work
/// and combinations of states that never existed in one rendered frame.
#[must_use = "a wait has no effect unless it is awaited"]
pub struct WaitForAll {
    automation: UiAutomation,
    targets: Vec<AutomationWaitTarget>,
    timeout: Duration,
}

impl WaitForAll {
    pub(crate) fn new(automation: UiAutomation, targets: Vec<AutomationWaitTarget>) -> Self {
        Self {
            automation,
            targets,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn run(self) -> Result<Vec<AutomationElement>, UiAutomationError> {
        if self.targets.is_empty() {
            return Err(UiAutomationError::EmptyWaitAllSet);
        }
        self.targets
            .iter()
            .try_for_each(AutomationWaitTarget::validate)?;

        poll_semantics(
            &self.automation,
            self.timeout,
            || self.timeout_error(),
            |snapshot| all_targets_match(snapshot, &self.targets),
        )
        .await?;

        Ok(self
            .targets
            .into_iter()
            .map(|target| AutomationElement::new(self.automation.clone(), target.into_selector()))
            .collect())
    }

    fn timeout_error(&self) -> UiAutomationError {
        UiAutomationError::WaitAllTimeout {
            targets: self
                .targets
                .iter()
                .map(AutomationWaitTarget::description)
                .collect::<Vec<_>>()
                .join(" and "),
            timeout: self.timeout,
        }
    }
}

impl IntoFuture for WaitForAll {
    type Output = Result<Vec<AutomationElement>, UiAutomationError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

fn all_targets_match(
    snapshot: &crate::semantics::AutomationSnapshot,
    targets: &[AutomationWaitTarget],
) -> Result<Option<()>, UiAutomationError> {
    let query = AutomationSnapshotQuery::new(snapshot);
    let mut ready = true;
    for target in targets {
        // Evaluate every selector even after a missing target so invalid ambiguity cannot be hidden
        // behind another pending condition.
        ready &= wait_target_match(&query, target)?;
    }
    Ok(ready.then_some(()))
}

#[cfg(test)]
mod tests {
    use crate::semantics::{
        AutomationBounds, AutomationNode, AutomationNodeId, AutomationSnapshot, AutomationValue,
        SemanticRole,
    };
    use crate::window::{
        app_event::AppEvent, automation::AutomationSelector, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindowId,
    };

    use super::*;

    fn node(id: u64, automation_id: &str, value: &str) -> AutomationNode {
        AutomationNode {
            visible: true,
            url: None,
            id: AutomationNodeId(id),
            parent: None,
            children: Vec::new(),
            active_descendant: None,
            controls: Vec::new(),
            labelled_by: Vec::new(),
            described_by: Vec::new(),
            error_message: None,
            read_only: None,
            required: None,
            multiline: None,
            current_page: None,
            has_popup: None,
            multiselectable: None,
            heading_level: None,
            clips_children: false,
            modal: false,
            automation_id: Some(automation_id.into()),
            role: SemanticRole::Label,
            orientation: None,
            name: None,
            value: Some(AutomationValue::Text(value.into())),
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 100.0, 20.0),
            focused: false,
            disabled: false,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        }
    }

    fn test_automation() -> (NativeEventLoop<AppEvent>, UiAutomation) {
        let event_loop = NativeEventLoop::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = crate::window::automation::AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        (event_loop, automation)
    }

    #[test]
    fn all_targets_must_match_the_same_snapshot() {
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1), AutomationNodeId(2)],
            nodes: vec![node(1, "status", "Ready"), node(2, "count", "3")],
        };
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Ready"),
            AutomationWaitTarget::new(AutomationSelector::by_id("count")).value("3"),
        ];
        assert_eq!(all_targets_match(&snapshot, &targets), Ok(Some(())));

        let pending = [
            targets[0].clone(),
            AutomationWaitTarget::new(AutomationSelector::by_id("count")).value("4"),
        ];
        assert_eq!(all_targets_match(&snapshot, &pending), Ok(None));
    }

    #[test]
    fn ambiguity_is_not_hidden_behind_an_earlier_missing_target() {
        let duplicate = node(1, "status", "Ready");
        let mut second = duplicate.clone();
        second.id = AutomationNodeId(2);
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![duplicate.id, second.id],
            nodes: vec![duplicate, second],
        };
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_id("missing")),
            AutomationWaitTarget::new(AutomationSelector::by_id("status")),
        ];

        assert!(matches!(
            all_targets_match(&snapshot, &targets),
            Err(UiAutomationError::AmbiguousElement { count: 2, .. })
        ));
    }

    #[test]
    fn empty_wait_set_fails_before_accessing_the_window() {
        let (_event_loop, automation) = test_automation();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let result = runtime.block_on(async {
            automation
                .wait_for_all(Vec::<AutomationSelector>::new())
                .await
        });
        assert!(matches!(result, Err(UiAutomationError::EmptyWaitAllSet)));
    }

    #[test]
    fn timeout_reports_every_required_target() {
        let (_event_loop, automation) = test_automation();
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Ready"),
            AutomationWaitTarget::new(AutomationSelector::by_id("results")).item_count(3),
        ];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let result = runtime.block_on(async {
            automation
                .wait_for_all(targets)
                .timeout(Duration::from_millis(1))
                .await
        });
        let Err(UiAutomationError::WaitAllTimeout { targets, timeout }) = result else {
            panic!("expected wait_for_all timeout");
        };
        assert_eq!(timeout, Duration::from_millis(1));
        assert!(targets.contains("id=\"status\" [visible and value=Text(\"Ready\")]"));
        assert!(targets.contains("id=\"results\" [visible and item_count=3]"));
    }
}
