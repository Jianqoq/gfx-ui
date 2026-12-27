use std::{
    future::{Future, IntoFuture},
    pin::Pin,
    time::Duration,
};

use super::{AutomationWaitTarget, DEFAULT_TIMEOUT, poll_semantics, wait_target_match};
use crate::window::automation::{
    AutomationElement, UiAutomation, UiAutomationError, query::AutomationSnapshotQuery,
};

/// The first candidate satisfied by one coherent semantic snapshot.
///
/// Candidate order is deterministic priority: if one snapshot satisfies multiple targets, the
/// lowest index wins.
#[derive(Clone)]
pub struct AutomationWaitMatch {
    index: usize,
    element: AutomationElement,
}

impl AutomationWaitMatch {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn element(&self) -> &AutomationElement {
        &self.element
    }

    pub fn into_element(self) -> AutomationElement {
        self.element
    }
}

/// Configurable, awaitable race between semantic UI outcomes.
///
/// All targets are evaluated against each same snapshot, avoiding the inconsistent observations
/// and repeated snapshot work caused by racing independent element waits.
#[must_use = "a wait has no effect unless it is awaited"]
pub struct WaitForAny {
    automation: UiAutomation,
    targets: Vec<AutomationWaitTarget>,
    timeout: Duration,
}

impl WaitForAny {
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

    async fn run(self) -> Result<AutomationWaitMatch, UiAutomationError> {
        if self.targets.is_empty() {
            return Err(UiAutomationError::EmptyWaitAnySet);
        }
        self.targets
            .iter()
            .try_for_each(AutomationWaitTarget::validate)?;

        let index = poll_semantics(
            &self.automation,
            self.timeout,
            || self.timeout_error(),
            |snapshot| first_matching_target(snapshot, &self.targets),
        )
        .await?;
        let selector = self.targets[index].selector().clone();
        Ok(AutomationWaitMatch {
            index,
            element: AutomationElement::new(self.automation, selector),
        })
    }

    fn timeout_error(&self) -> UiAutomationError {
        UiAutomationError::WaitAnyTimeout {
            targets: self
                .targets
                .iter()
                .map(AutomationWaitTarget::description)
                .collect::<Vec<_>>()
                .join(" or "),
            timeout: self.timeout,
        }
    }
}

impl IntoFuture for WaitForAny {
    type Output = Result<AutomationWaitMatch, UiAutomationError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

fn first_matching_target(
    snapshot: &crate::semantics::AutomationSnapshot,
    targets: &[AutomationWaitTarget],
) -> Result<Option<usize>, UiAutomationError> {
    let query = AutomationSnapshotQuery::new(snapshot);
    for (index, target) in targets.iter().enumerate() {
        if wait_target_match(&query, target)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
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

    fn status(value: &str) -> AutomationNode {
        AutomationNode {
            visible: true,
            url: None,
            id: AutomationNodeId(1),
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
            automation_id: Some(String::from("status")),
            role: SemanticRole::Label,
            orientation: None,
            name: Some(String::from("Job status")),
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
    fn matching_uses_one_snapshot_and_returns_the_satisfied_branch() {
        let node = status("Failed");
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![node.id],
            nodes: vec![node],
        };
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Ready"),
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Failed"),
        ];

        assert_eq!(first_matching_target(&snapshot, &targets).unwrap(), Some(1));
    }

    #[test]
    fn declaration_order_breaks_a_simultaneous_match_deterministically() {
        let node = status("Ready");
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![node.id],
            nodes: vec![node],
        };
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_role(SemanticRole::Label)),
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Ready"),
        ];

        assert_eq!(first_matching_target(&snapshot, &targets).unwrap(), Some(0));
    }

    #[test]
    fn missing_targets_remain_pending_but_ambiguous_targets_fail() {
        let node = status("Running");
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![node.id],
            nodes: vec![node.clone()],
        };
        let missing = [AutomationWaitTarget::new(AutomationSelector::by_id(
            "missing",
        ))];
        assert_eq!(first_matching_target(&snapshot, &missing).unwrap(), None);

        let mut duplicate = node;
        duplicate.id = AutomationNodeId(2);
        let ambiguous = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1), duplicate.id],
            nodes: vec![snapshot.nodes[0].clone(), duplicate],
        };
        assert!(matches!(
            first_matching_target(
                &ambiguous,
                &[AutomationWaitTarget::new(AutomationSelector::by_id(
                    "status"
                ))]
            ),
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
                .wait_for_any(Vec::<AutomationSelector>::new())
                .await
        });
        assert!(matches!(result, Err(UiAutomationError::EmptyWaitAnySet)));
    }

    #[test]
    fn wait_timeout_reports_every_candidate_condition() {
        let (_event_loop, automation) = test_automation();
        let targets = [
            AutomationWaitTarget::new(AutomationSelector::by_id("status")).value("Ready"),
            AutomationWaitTarget::new(AutomationSelector::by_id("error")).clickable(true),
        ];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let result = runtime.block_on(async {
            automation
                .wait_for_any(targets)
                .timeout(Duration::from_millis(1))
                .await
        });
        let Err(UiAutomationError::WaitAnyTimeout {
            targets, timeout, ..
        }) = result
        else {
            panic!("expected wait_for_any timeout");
        };
        assert_eq!(timeout, Duration::from_millis(1));
        assert!(targets.contains("id=\"status\" [visible and value=Text(\"Ready\")]"));
        assert!(targets.contains("id=\"error\" [visible and clickable=true]"));
    }
}
