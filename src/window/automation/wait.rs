use std::{
    future::{Future, IntoFuture},
    pin::Pin,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use crate::semantics::{AutomationSnapshot, AutomationValue};

use super::{
    AutomationElement, AutomationSelector, UiAutomation, UiAutomationError,
    query::{AutomationSnapshotQuery, automation_selector_exists},
};

mod all;
mod any;
mod target;

pub use all::WaitForAll;
pub use any::{AutomationWaitMatch, WaitForAny};
pub use target::{AutomationWaitCondition, AutomationWaitTarget};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
static NEXT_WAIT_SOURCE: AtomicU64 = AtomicU64::new(1);

/// Configurable, awaitable semantic element wait.
#[must_use = "a wait has no effect unless it is awaited"]
pub struct WaitForElement {
    automation: UiAutomation,
    target: AutomationWaitTarget,
    timeout: Duration,
}

impl WaitForElement {
    pub(super) fn new(automation: UiAutomation, selector: AutomationSelector) -> Self {
        Self {
            automation,
            target: AutomationWaitTarget::new(selector),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn visible(mut self) -> Self {
        self.target = self.target.visible();
        self
    }

    pub fn enabled(mut self) -> Self {
        self.target = self.target.enabled();
        self
    }

    pub fn disabled(mut self) -> Self {
        self.target = self.target.disabled();
        self
    }

    pub fn focused(mut self, expected: bool) -> Self {
        self.target = self.target.focused(expected);
        self
    }

    pub fn clickable(mut self, expected: bool) -> Self {
        self.target = self.target.clickable(expected);
        self
    }

    pub fn pressed(mut self, expected: bool) -> Self {
        self.target = self.target.pressed(expected);
        self
    }

    pub fn checked(mut self, expected: bool) -> Self {
        self.target = self.target.checked(expected);
        self
    }

    pub fn selected(mut self, expected: bool) -> Self {
        self.target = self.target.selected(expected);
        self
    }

    pub fn expanded(mut self, expected: bool) -> Self {
        self.target = self.target.expanded(expected);
        self
    }

    pub fn value(mut self, expected: impl Into<AutomationValue>) -> Self {
        self.target = self.target.value(expected);
        self
    }

    pub fn value_contains(mut self, expected: impl Into<String>) -> Self {
        self.target = self.target.value_contains(expected);
        self
    }

    pub fn value_near(mut self, expected: impl Into<f64>, tolerance: impl Into<f64>) -> Self {
        self.target = self.target.value_near(expected, tolerance);
        self
    }

    pub fn value_in_range(mut self, min: impl Into<f64>, max: impl Into<f64>) -> Self {
        self.target = self.target.value_in_range(min, max);
        self
    }

    pub fn value_settable(mut self, expected: bool) -> Self {
        self.target = self.target.value_settable(expected);
        self
    }

    pub fn item_count(mut self, expected: usize) -> Self {
        self.target = self.target.item_count(expected);
        self
    }

    async fn run(self) -> Result<AutomationElement, UiAutomationError> {
        self.target.validate()?;

        poll_semantics(
            &self.automation,
            self.timeout,
            || self.timeout_error(),
            |snapshot| {
                wait_target_match(&AutomationSnapshotQuery::new(snapshot), &self.target)
                    .map(|ready| ready.then_some(()))
            },
        )
        .await?;
        Ok(AutomationElement::new(
            self.automation,
            self.target.into_selector(),
        ))
    }

    fn timeout_error(&self) -> UiAutomationError {
        UiAutomationError::WaitTimeout {
            selector: self.target.selector().clone(),
            conditions: self.target.conditions_description(),
            timeout: self.timeout,
        }
    }
}

impl IntoFuture for WaitForElement {
    type Output = Result<AutomationElement, UiAutomationError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

/// Configurable, awaitable check for a semantic target to disappear.
#[must_use = "an absence wait has no effect unless it is awaited"]
pub struct WaitForAbsence {
    automation: UiAutomation,
    selector: AutomationSelector,
    timeout: Duration,
}

impl WaitForAbsence {
    pub(super) fn new(automation: UiAutomation, selector: AutomationSelector) -> Self {
        Self {
            automation,
            selector,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn run(self) -> Result<(), UiAutomationError> {
        if !self.selector.validate() {
            return Err(UiAutomationError::InvalidSelector);
        }
        poll_semantics(
            &self.automation,
            self.timeout,
            || self.timeout_error(),
            |snapshot| Ok((!automation_selector_exists(snapshot, &self.selector)?).then_some(())),
        )
        .await
    }

    fn timeout_error(&self) -> UiAutomationError {
        UiAutomationError::WaitTimeout {
            selector: self.selector.clone(),
            conditions: String::from("absent"),
            timeout: self.timeout,
        }
    }
}

impl IntoFuture for WaitForAbsence {
    type Output = Result<(), UiAutomationError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

pub(super) async fn poll_semantics<Output, TimeoutError, Ready>(
    automation: &UiAutomation,
    timeout: Duration,
    mut timeout_error: TimeoutError,
    mut ready: Ready,
) -> Result<Output, UiAutomationError>
where
    TimeoutError: FnMut() -> UiAutomationError + Send,
    Ready: FnMut(&AutomationSnapshot) -> Result<Option<Output>, UiAutomationError> + Send,
{
    let started = Instant::now();
    let source = next_wait_source();
    loop {
        // Observe before requesting the snapshot. A UI change during snapshot dispatch then
        // advances the revision and makes the subsequent wait complete immediately.
        let revision = automation.change_revision();
        let remaining = timeout
            .checked_sub(started.elapsed())
            .ok_or_else(&mut timeout_error)?;
        let snapshot =
            tokio::time::timeout(remaining, automation.semantics_snapshot_for_wait(source))
                .await
                .map_err(|_| timeout_error())??;
        if let Some(output) = ready(&snapshot)? {
            return Ok(output);
        }
        let remaining = timeout
            .checked_sub(started.elapsed())
            .ok_or_else(&mut timeout_error)?;
        tokio::time::timeout(remaining, automation.wait_for_change(revision, source))
            .await
            .map_err(|_| timeout_error())??;
    }
}

fn next_wait_source() -> u64 {
    loop {
        let source = NEXT_WAIT_SOURCE.fetch_add(1, Ordering::Relaxed);
        if source != 0 {
            return source;
        }
    }
}

pub(super) fn wait_target_match(
    query: &AutomationSnapshotQuery<'_>,
    target: &AutomationWaitTarget,
) -> Result<bool, UiAutomationError> {
    match query.resolve_node_ref(target.selector()) {
        Ok(node) => Ok(target.matches(node)),
        Err(
            UiAutomationError::ElementNotFound { .. } | UiAutomationError::AncestorNotFound { .. },
        ) => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use crate::semantics::{AutomationBounds, AutomationNode, AutomationNodeId, SemanticRole};

    use super::*;

    fn stateful_node() -> AutomationNode {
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
            automation_id: Some(String::from("toggle")),
            role: SemanticRole::Switch,
            orientation: None,
            name: Some(String::from("Availability")),
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
            focused: false,
            disabled: true,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: Some(false),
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

    #[test]
    fn wait_conditions_require_exact_optional_state() {
        let mut node = stateful_node();
        assert!(AutomationWaitCondition::Visible.matches(&node));
        assert!(!AutomationWaitCondition::Enabled(true).matches(&node));
        assert!(AutomationWaitCondition::Enabled(false).matches(&node));
        assert!(!AutomationWaitCondition::Clickable(true).matches(&node));
        assert!(AutomationWaitCondition::Clickable(false).matches(&node));
        assert!(AutomationWaitCondition::Checked(false).matches(&node));
        assert!(!AutomationWaitCondition::Checked(true).matches(&node));
        assert!(!AutomationWaitCondition::Selected(false).matches(&node));
        assert!(!AutomationWaitCondition::Value("ready".into()).matches(&node));
        assert!(!AutomationWaitCondition::ValueSettable(true).matches(&node));
        assert!(!AutomationWaitCondition::ItemCount(3).matches(&node));

        node.value = Some("ready".into());
        node.value_settable = true;
        node.item_count = Some(3);
        assert!(AutomationWaitCondition::Value("ready".into()).matches(&node));
        assert!(AutomationWaitCondition::ValueSettable(true).matches(&node));
        assert!(AutomationWaitCondition::ItemCount(3).matches(&node));
        assert!(
            AutomationWaitCondition::Value(f64::NAN.into())
                .validate()
                .is_err()
        );

        let combined = [
            AutomationWaitCondition::Visible,
            AutomationWaitCondition::Enabled(true),
            AutomationWaitCondition::Clickable(true),
        ];
        assert!(!combined.iter().all(|condition| condition.matches(&node)));
        node.disabled = false;
        node.clickable = true;
        assert!(combined.iter().all(|condition| condition.matches(&node)));
    }

    #[test]
    fn element_wait_treats_a_missing_ancestor_as_not_yet_visible() {
        let node = stateful_node();
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![node.id],
            nodes: vec![node],
        };
        assert!(
            !wait_target_match(
                &AutomationSnapshotQuery::new(&snapshot),
                &AutomationWaitTarget::new(
                    AutomationSelector::by_id("toggle").within("future-dialog"),
                ),
            )
            .unwrap()
        );
    }
    #[test]
    fn a_visible_wait_distinguishes_logical_presence_from_presentation() {
        let mut node = stateful_node();
        node.visible = false;
        assert!(
            !AutomationWaitCondition::Visible.matches(&node),
            "owned logical rows are present while their popup is hidden"
        );
        node.visible = true;
        node.bounds = AutomationBounds::default();
        assert!(
            AutomationWaitCondition::Visible.matches(&node),
            "a visible zero-extent owner is not a hidden row"
        );
    }
}
