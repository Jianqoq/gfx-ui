mod action;
mod change_signal;
mod dispatch_queue;
mod element;
mod expectation;
mod gesture;
mod handle;
mod query;
mod scenario;
mod selector;
mod trace;
mod visitor;
mod wait;

pub use crate::rendering::screenshot::{Screenshot, ScreenshotRegion};
pub use action::{ResizeEdge, UiAction, UiActionOutput, UiAutomationError};
pub(crate) use change_signal::AutomationChangeHub;
pub(crate) use dispatch_queue::UiActionDispatchQueue;
pub use element::AutomationElement;
pub use expectation::{AutomationAssertionError, AutomationExpectation};
pub use handle::UiAutomation;
pub(crate) use handle::{UiActionRequest, UiActionRequestParts};
pub use scenario::{
    AutomationFailureArtifacts, AutomationScenario, AutomationScenarioError,
    AutomationScenarioReport, AutomationStepFailure, AutomationStepReport,
};
pub use selector::AutomationSelector;
pub use trace::{AutomationActionOutcome, AutomationActionReport};
pub(crate) use visitor::{UiActionDispatch, UiActionVisitor};
pub use wait::{
    AutomationWaitCondition, AutomationWaitMatch, AutomationWaitTarget, WaitForAbsence, WaitForAll,
    WaitForAny, WaitForElement,
};
