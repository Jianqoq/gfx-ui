use std::{
    collections::HashSet, fmt, future::Future, path::PathBuf, pin::Pin, sync::Arc, time::Duration,
};

use super::{AutomationActionReport, UiAutomation, trace::AutomationTrace};

mod artifacts;

const DEFAULT_STEP_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_ARTIFACT_TIMEOUT: Duration = Duration::from_secs(3);

type ScenarioFuture = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>;
type ScenarioStepFn = Arc<dyn Fn(UiAutomation) -> ScenarioFuture + Send + Sync>;

#[derive(Clone)]
struct ScenarioStep {
    name: String,
    run: ScenarioStepFn,
}

/// Identity of one successfully completed scenario step.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct AutomationStepReport {
    pub name: String,
}

/// Successful result of an automation scenario.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AutomationScenarioReport {
    pub name: String,
    pub steps: Vec<AutomationStepReport>,
    pub actions: Vec<AutomationActionReport>,
}

/// Files retained after a scenario failure. Missing artifacts are explained by `capture_errors`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct AutomationFailureArtifacts {
    pub directory: Option<PathBuf>,
    pub failure_report: Option<PathBuf>,
    pub action_log: Option<PathBuf>,
    pub semantic_snapshot: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub capture_errors: Vec<String>,
}

impl fmt::Display for AutomationFailureArtifacts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.directory {
            Some(directory) => write!(formatter, "{}", directory.display())?,
            None => formatter.write_str("not captured")?,
        }
        if !self.capture_errors.is_empty() {
            write!(
                formatter,
                " ({}: {})",
                if self.capture_errors.len() == 1 {
                    "capture error"
                } else {
                    "capture errors"
                },
                self.capture_errors.join("; ")
            )?;
        }
        Ok(())
    }
}

/// Configuration or execution failure from [`AutomationScenario`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AutomationScenarioError {
    #[error("invalid automation scenario '{scenario}': {reason}")]
    Invalid { scenario: String, reason: String },
    #[error(transparent)]
    StepFailed(Box<AutomationStepFailure>),
}

/// Original step error together with the trace and diagnostics captured for it.
///
/// The payload is boxed by [`AutomationScenarioError`] so routine configuration errors remain
/// cheap to return even though a failed run can carry several paths and action reports.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[error(
    "automation scenario '{scenario}' failed in step '{step}': {source}; diagnostics: {artifacts}"
)]
pub struct AutomationStepFailure {
    pub scenario: String,
    pub step: String,
    pub artifacts: AutomationFailureArtifacts,
    pub actions: Vec<AutomationActionReport>,
    #[source]
    pub source: anyhow::Error,
}

/// Reusable sequence of named automation steps with bounded execution.
///
/// Every action issued by the traced [`UiAutomation`] is recorded. A failed step captures a full
/// screenshot, semantic snapshot, action log, and root error without replacing the original
/// failure when diagnostics are unavailable.
#[derive(Clone)]
pub struct AutomationScenario {
    name: String,
    steps: Vec<ScenarioStep>,
    step_timeout: Duration,
    artifact_timeout: Duration,
    artifact_root: PathBuf,
}

impl AutomationScenario {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            steps: Vec::new(),
            step_timeout: DEFAULT_STEP_TIMEOUT,
            artifact_timeout: DEFAULT_ARTIFACT_TIMEOUT,
            artifact_root: PathBuf::from("target/automation-artifacts"),
        }
    }

    pub fn step<F, Fut>(mut self, name: impl Into<String>, run: F) -> Self
    where
        F: Fn(UiAutomation) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.steps.push(ScenarioStep {
            name: name.into(),
            run: Arc::new(move |automation| Box::pin(run(automation))),
        });
        self
    }

    pub fn step_timeout(mut self, timeout: Duration) -> Self {
        self.step_timeout = timeout;
        self
    }

    pub fn artifact_timeout(mut self, timeout: Duration) -> Self {
        self.artifact_timeout = timeout;
        self
    }

    pub fn artifact_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.artifact_root = path.into();
        self
    }

    /// Run every step in declaration order using one traced automation handle.
    pub async fn run(
        &self,
        automation: UiAutomation,
    ) -> Result<AutomationScenarioReport, AutomationScenarioError> {
        self.validate()?;
        let trace = AutomationTrace::new();
        let automation = automation.traced(trace.clone());
        let mut reports = Vec::with_capacity(self.steps.len());

        for step in &self.steps {
            trace.set_step(step.name.clone());
            let mut task = tokio::spawn((step.run)(automation.clone()));
            let result = match tokio::time::timeout(self.step_timeout, &mut task).await {
                Ok(Ok(result)) => result,
                Ok(Err(error)) => Err(anyhow::anyhow!("step task failed: {error}")),
                Err(_) => {
                    task.abort();
                    let _ = task.await;
                    Err(anyhow::anyhow!(
                        "step exceeded its {:?} timeout",
                        self.step_timeout
                    ))
                }
            };
            match result {
                Ok(()) => reports.push(AutomationStepReport {
                    name: step.name.clone(),
                }),
                Err(source) => {
                    trace.set_step("<failure diagnostics>");
                    let artifacts = self
                        .capture_failure(&automation, &trace, &step.name, &source, &reports)
                        .await;
                    return Err(AutomationScenarioError::StepFailed(Box::new(
                        AutomationStepFailure {
                            scenario: self.name.clone(),
                            step: step.name.clone(),
                            artifacts,
                            actions: trace.reports(),
                            source,
                        },
                    )));
                }
            }
        }

        Ok(AutomationScenarioReport {
            name: self.name.clone(),
            steps: reports,
            actions: trace.reports(),
        })
    }

    fn validate(&self) -> Result<(), AutomationScenarioError> {
        if self.name.trim().is_empty() {
            return self.invalid("scenario name must not be empty");
        }
        if self.steps.is_empty() {
            return self.invalid("at least one step is required");
        }
        if self.step_timeout.is_zero() {
            return self.invalid("step timeout must be greater than zero");
        }
        if self.artifact_timeout.is_zero() {
            return self.invalid("artifact timeout must be greater than zero");
        }
        let mut names = HashSet::with_capacity(self.steps.len());
        for step in &self.steps {
            if step.name.trim().is_empty() {
                return self.invalid("step names must not be empty");
            }
            if !names.insert(step.name.as_str()) {
                return self.invalid(format!("duplicate step name {:?}", step.name));
            }
        }
        Ok(())
    }

    fn invalid<T>(&self, reason: impl Into<String>) -> Result<T, AutomationScenarioError> {
        Err(AutomationScenarioError::Invalid {
            scenario: self.name.clone(),
            reason: reason.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::window::{
        app_event::AppEvent, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindowId,
    };

    use super::*;

    async fn noop_step(_: UiAutomation) -> anyhow::Result<()> {
        Ok(())
    }

    fn test_automation() -> (NativeEventLoop<AppEvent>, UiAutomation) {
        let event_loop = NativeEventLoop::new().unwrap();
        let target = PlatformWindowId::next().unwrap();
        let changes = crate::window::automation::AutomationChangeHub::default();
        let automation =
            UiAutomation::new(target, event_loop.create_proxy(), changes.signal(target));
        (event_loop, automation)
    }

    fn unavailable_artifact_root(test_name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "gfx-ui-scenario-artifact-file-{}-{test_name}",
            std::process::id()
        ));
        std::fs::write(&path, b"not a directory").unwrap();
        path
    }

    #[test]
    fn validation_rejects_empty_and_duplicate_steps_before_window_access() {
        let empty = AutomationScenario::new("empty");
        assert!(matches!(
            empty.validate(),
            Err(AutomationScenarioError::Invalid { .. })
        ));

        let duplicate = AutomationScenario::new("duplicate")
            .step("same", noop_step)
            .step("same", noop_step);
        assert!(matches!(
            duplicate.validate(),
            Err(AutomationScenarioError::Invalid { reason, .. }) if reason.contains("duplicate")
        ));
    }

    #[test]
    fn scenario_runs_named_steps_in_declaration_order() {
        let (_event_loop, automation) = test_automation();
        let actual = Arc::new(Mutex::new(Vec::new()));
        let first_actual = Arc::clone(&actual);
        let second_actual = Arc::clone(&actual);
        let scenario = AutomationScenario::new("ordered")
            .step("first", move |_| {
                let actual = Arc::clone(&first_actual);
                async move {
                    actual.lock().unwrap().push("first");
                    Ok(())
                }
            })
            .step("second", move |_| {
                let actual = Arc::clone(&second_actual);
                async move {
                    actual.lock().unwrap().push("second");
                    Ok(())
                }
            });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let report = runtime.block_on(scenario.run(automation)).unwrap();

        assert_eq!(*actual.lock().unwrap(), ["first", "second"]);
        assert_eq!(
            report
                .steps
                .iter()
                .map(|step| step.name.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert!(report.actions.is_empty());
    }

    #[test]
    fn timed_out_step_preserves_its_error_when_artifact_storage_is_unavailable() {
        let (_event_loop, automation) = test_automation();
        let artifact_root = unavailable_artifact_root("timeout");
        let scenario = AutomationScenario::new("timeout")
            .step_timeout(Duration::from_millis(1))
            .artifact_timeout(Duration::from_millis(1))
            .artifact_root(&artifact_root)
            .step("pending", |_| async {
                std::future::pending::<()>().await;
                Ok(())
            });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let error = runtime.block_on(scenario.run(automation)).unwrap_err();
        let AutomationScenarioError::StepFailed(failure) = error else {
            panic!("expected step failure");
        };

        assert!(failure.source.to_string().contains("timeout"));
        assert_eq!(failure.step, "pending");
        assert!(failure.artifacts.directory.is_none());
        assert!(
            failure
                .artifacts
                .capture_errors
                .iter()
                .any(|error| error.contains("input reset exceeded"))
        );
        assert!(
            failure
                .artifacts
                .capture_errors
                .iter()
                .any(|error| error.contains("could not create artifact directory"))
        );
        std::fs::remove_file(artifact_root).unwrap();
    }

    #[test]
    fn panicking_step_becomes_a_scenario_failure_instead_of_detaching() {
        let (_event_loop, automation) = test_automation();
        let artifact_root = unavailable_artifact_root("panic");
        let scenario = AutomationScenario::new("panic")
            .artifact_timeout(Duration::from_millis(1))
            .artifact_root(&artifact_root)
            .step("panics", |_| async {
                panic!("intentional scenario panic");
                #[allow(unreachable_code)]
                Ok(())
            });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        let error = runtime.block_on(scenario.run(automation)).unwrap_err();
        let AutomationScenarioError::StepFailed(failure) = error else {
            panic!("expected step failure");
        };

        let source = failure.source.to_string();
        assert!(source.contains("panicked"));
        assert!(source.contains("intentional scenario panic"));
        std::fs::remove_file(artifact_root).unwrap();
    }
}
