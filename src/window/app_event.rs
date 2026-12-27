use crate::window::automation::{
    AutomationScenarioError, AutomationScenarioReport, UiActionRequest,
};
use crate::window::platform_window::PlatformWindowId;

pub(crate) enum AppEvent {
    RedrawRequested(PlatformWindowId),
    ResumeUiAction(PlatformWindowId),
    UiAction(UiActionRequest),
    AutomationScenarioFinished {
        target: PlatformWindowId,
        result: Result<AutomationScenarioReport, AutomationScenarioError>,
    },
    UserMessage,
}
