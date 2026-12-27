use std::sync::{Arc, Mutex, MutexGuard};

use super::{UiAction, UiActionOutput, UiAutomationError};

/// Completion state recorded for one scenario action.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AutomationActionOutcome {
    InFlight,
    Queued,
    Completed(String),
    Failed(String),
    /// The caller stopped waiting, usually because its scenario step timed out.
    Abandoned,
}

/// One action issued while an [`AutomationScenario`](super::AutomationScenario) is running.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AutomationActionReport {
    pub sequence: usize,
    pub step: String,
    pub action: UiAction,
    pub outcome: AutomationActionOutcome,
}

#[derive(Default)]
struct TraceState {
    current_step: String,
    entries: Vec<AutomationActionReport>,
}

#[derive(Clone)]
pub(super) struct AutomationTrace {
    state: Arc<Mutex<TraceState>>,
}

impl AutomationTrace {
    pub(super) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(TraceState {
                current_step: String::from("<setup>"),
                entries: Vec::new(),
            })),
        }
    }

    pub(super) fn set_step(&self, step: impl Into<String>) {
        self.lock().current_step = step.into();
    }

    pub(super) fn begin(&self, action: UiAction) -> AutomationActionTrace {
        let mut state = self.lock();
        let sequence = state.entries.len();
        let step = state.current_step.clone();
        state.entries.push(AutomationActionReport {
            sequence,
            step,
            action,
            outcome: AutomationActionOutcome::InFlight,
        });
        AutomationActionTrace {
            trace: self.clone(),
            sequence,
            finished: false,
        }
    }

    pub(super) fn reports(&self) -> Vec<AutomationActionReport> {
        self.lock().entries.clone()
    }

    fn finish(&self, sequence: usize, outcome: AutomationActionOutcome) {
        let mut state = self.lock();
        let entry = state
            .entries
            .get_mut(sequence)
            .expect("trace ticket must refer to its reserved entry");
        entry.outcome = outcome;
    }

    fn lock(&self) -> MutexGuard<'_, TraceState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

pub(super) struct AutomationActionTrace {
    trace: AutomationTrace,
    sequence: usize,
    finished: bool,
}

impl AutomationActionTrace {
    pub(super) fn finish_queued(mut self) {
        self.finish(AutomationActionOutcome::Queued);
    }

    pub(super) fn finish_result(mut self, result: &Result<UiActionOutput, UiAutomationError>) {
        let outcome = match result {
            Ok(output) => AutomationActionOutcome::Completed(output_summary(output)),
            Err(error) => AutomationActionOutcome::Failed(error.to_string()),
        };
        self.finish(outcome);
    }

    fn finish(&mut self, outcome: AutomationActionOutcome) {
        self.trace.finish(self.sequence, outcome);
        self.finished = true;
    }
}

impl Drop for AutomationActionTrace {
    fn drop(&mut self) {
        if !self.finished {
            self.trace
                .finish(self.sequence, AutomationActionOutcome::Abandoned);
        }
    }
}

fn output_summary(output: &UiActionOutput) -> String {
    match output {
        UiActionOutput::Applied => String::from("applied"),
        UiActionOutput::Resized { width, height } => format!("resized to {width}x{height}"),
        UiActionOutput::Screenshot(screenshot) => {
            format!("captured {}x{}", screenshot.width(), screenshot.height())
        }
        UiActionOutput::Semantics(snapshot) => format!(
            "captured {} semantic nodes (idle={})",
            snapshot.nodes.len(),
            snapshot.idle
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_preserves_step_order_and_summarizes_large_outputs() {
        let trace = AutomationTrace::new();
        trace.set_step("capture");
        trace
            .begin(UiAction::RenderFrame)
            .finish_result(&Ok(UiActionOutput::Semantics(Default::default())));

        let entries = trace.reports();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].sequence, 0);
        assert_eq!(entries[0].step, "capture");
        assert_eq!(
            entries[0].outcome,
            AutomationActionOutcome::Completed(String::from(
                "captured 0 semantic nodes (idle=false)"
            ))
        );
    }

    #[test]
    fn trace_reserves_invocation_order_and_marks_dropped_actions_abandoned() {
        let trace = AutomationTrace::new();
        trace.set_step("concurrent");
        let first = trace.begin(UiAction::RenderFrame);
        let second = trace.begin(UiAction::ResetInput);
        second.finish_result(&Ok(UiActionOutput::Applied));
        drop(first);

        let entries = trace.reports();
        assert_eq!(entries[0].sequence, 0);
        assert_eq!(entries[0].action, UiAction::RenderFrame);
        assert_eq!(entries[0].outcome, AutomationActionOutcome::Abandoned);
        assert_eq!(entries[1].sequence, 1);
        assert_eq!(entries[1].action, UiAction::ResetInput);
        assert_eq!(
            entries[1].outcome,
            AutomationActionOutcome::Completed(String::from("applied"))
        );
    }
}
