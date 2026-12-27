use std::sync::Arc;

use tokio::sync::oneshot;

use crate::window::{
    app_event::AppEvent, platform_event_loop::EventLoopProxy, platform_window::PlatformWindowId,
};

use super::{
    AutomationScenarioError, AutomationScenarioReport, UiAction, UiActionOutput, UiAutomationError,
    change_signal::AutomationChangeSignal, trace::AutomationTrace,
};

mod input;
mod query_api;
mod wait_api;
mod window_actions;

pub(crate) struct UiActionRequest {
    pub target: PlatformWindowId,
    pub action: UiAction,
    change_source: Option<u64>,
    completion: Option<oneshot::Sender<Result<UiActionOutput, UiAutomationError>>>,
}

pub(crate) struct UiActionRequestParts {
    pub target: PlatformWindowId,
    pub action: UiAction,
    pub change_source: Option<u64>,
    pub completion: Option<oneshot::Sender<Result<UiActionOutput, UiAutomationError>>>,
}

impl UiActionRequestParts {
    pub(crate) fn is_cancelled(&self) -> bool {
        self.completion
            .as_ref()
            .is_some_and(oneshot::Sender::is_closed)
    }
}

impl UiActionRequest {
    pub(crate) fn is_cancelled(&self) -> bool {
        self.completion
            .as_ref()
            .is_some_and(oneshot::Sender::is_closed)
    }

    pub(crate) fn into_parts(self) -> UiActionRequestParts {
        UiActionRequestParts {
            target: self.target,
            action: self.action,
            change_source: self.change_source,
            completion: self.completion,
        }
    }
}

/// Cloneable driver for deterministic, programmatic UI interaction.
///
/// Every awaited method completes only after the action has run on the UI thread. This makes the
/// same API useful for bug reproduction, integration tests, and application-defined
/// automation.
#[derive(Clone)]
pub struct UiAutomation {
    target: PlatformWindowId,
    proxy: Arc<EventLoopProxy<AppEvent>>,
    change_signal: AutomationChangeSignal,
    trace: Option<AutomationTrace>,
}

impl UiAutomation {
    pub(crate) fn new(
        target: PlatformWindowId,
        proxy: Arc<EventLoopProxy<AppEvent>>,
        change_signal: AutomationChangeSignal,
    ) -> Self {
        Self {
            target,
            proxy,
            change_signal,
            trace: None,
        }
    }

    pub(super) fn traced(&self, trace: AutomationTrace) -> Self {
        Self {
            target: self.target,
            proxy: Arc::clone(&self.proxy),
            change_signal: self.change_signal.clone(),
            trace: Some(trace),
        }
    }

    pub(super) fn change_revision(&self) -> u64 {
        self.change_signal.revision()
    }

    pub(super) async fn wait_for_change(
        &self,
        revision: u64,
        source: u64,
    ) -> Result<(), UiAutomationError> {
        self.change_signal.wait_after(revision, source).await
    }

    pub(crate) fn finish_scenario(
        &self,
        result: Result<AutomationScenarioReport, AutomationScenarioError>,
    ) -> Result<(), UiAutomationError> {
        self.proxy
            .send_event(AppEvent::AutomationScenarioFinished {
                target: self.target,
                result,
            })
            .map_err(UiAutomationError::from_event_loop)
    }

    /// Queue an action without waiting for it to run.
    pub fn enqueue(&self, action: UiAction) -> Result<(), UiAutomationError> {
        let trace = self.trace.as_ref().map(|trace| trace.begin(action.clone()));
        let result = action.validate().and_then(|()| {
            self.send(UiActionRequest {
                target: self.target,
                action,
                change_source: None,
                completion: None,
            })
        });
        if let Some(trace) = trace {
            match &result {
                Ok(()) => trace.finish_queued(),
                Err(error) => trace.finish_result(&Err(error.clone())),
            }
        }
        result
    }

    /// Run an action on the UI thread and wait for its result.
    pub async fn perform(&self, action: UiAction) -> Result<UiActionOutput, UiAutomationError> {
        self.perform_with_change_source(action, None).await
    }

    pub(super) async fn perform_with_change_source(
        &self,
        action: UiAction,
        change_source: Option<u64>,
    ) -> Result<UiActionOutput, UiAutomationError> {
        let trace = self.trace.as_ref().map(|trace| trace.begin(action.clone()));
        let result = async {
            action.validate()?;
            let (completion, receiver) = oneshot::channel();
            self.send(UiActionRequest {
                target: self.target,
                action,
                change_source,
                completion: Some(completion),
            })?;
            receiver
                .await
                .map_err(|_| UiAutomationError::CompletionDropped)?
        }
        .await;
        if let Some(trace) = trace {
            trace.finish_result(&result);
        }
        result
    }

    pub(super) async fn applied(&self, action: UiAction) -> Result<(), UiAutomationError> {
        self.perform(action).await.map(|_| ())
    }

    fn send(&self, request: UiActionRequest) -> Result<(), UiAutomationError> {
        self.proxy
            .send_event(AppEvent::UiAction(request))
            .map_err(UiAutomationError::from_event_loop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        semantics::AutomationSnapshot,
        window::{
            automation::{
                AutomationElement, AutomationSelector, AutomationWaitTarget, WaitForAbsence,
                WaitForAll, WaitForAny, WaitForElement,
            },
            platform_event_loop::NativeEventLoop,
        },
    };

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn automation_handle_and_actions_are_cross_thread_safe() {
        assert_send_sync::<UiAutomation>();
        assert_send_sync::<UiAction>();
        assert_send_sync::<AutomationSnapshot>();
        assert_send_sync::<AutomationElement>();
        assert_send_sync::<AutomationSelector>();
        assert_send_sync::<crate::window::automation::AutomationWaitMatch>();
        assert_send_sync::<AutomationWaitTarget>();
        assert_send_sync::<WaitForElement>();
        assert_send_sync::<WaitForAbsence>();
        assert_send_sync::<WaitForAll>();
        assert_send_sync::<WaitForAny>();
    }

    #[test]
    fn dropping_an_awaited_action_cancels_it_before_dispatch() {
        let (completion, receiver) = oneshot::channel();
        drop(receiver);
        let request = UiActionRequest {
            target: PlatformWindowId::next().unwrap(),
            action: UiAction::RenderFrame,
            change_source: None,
            completion: Some(completion),
        };

        assert!(request.is_cancelled());
    }

    #[test]
    fn scenario_completion_is_routed_to_its_original_window() {
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = crate::window::automation::AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        let report = AutomationScenarioReport {
            name: String::from("smoke"),
            steps: Vec::new(),
            actions: Vec::new(),
        };

        automation.finish_scenario(Ok(report.clone())).unwrap();

        match event_loop.try_user_event().unwrap() {
            AppEvent::AutomationScenarioFinished {
                target: actual_target,
                result: Ok(actual_report),
            } => {
                assert_eq!(actual_target, target);
                assert_eq!(actual_report, report);
            }
            _ => panic!("expected successful scenario completion"),
        }
    }
}
