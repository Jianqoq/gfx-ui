use std::time::Instant;

use crate::build::FrameWidget;
use crate::{
    build::Widget,
    frame::{FrameAttempt, FrameDeferReason, FrameTransaction},
    rendering::screenshot::{Screenshot, ScreenshotRegion},
    ui::UI,
    utils::async_executor::AsyncExecutor,
    window::{automation::UiAutomationError, window::WindowState},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScreenshotCapture {
    Region(ScreenshotRegion),
    Full,
}

impl ScreenshotCapture {
    fn region(self, physical_size: (u32, u32)) -> Result<ScreenshotRegion, UiAutomationError> {
        let region = match self {
            Self::Region(region) => region,
            Self::Full => ScreenshotRegion::new(0, 0, physical_size.0, physical_size.1),
        };
        if region.fits(physical_size) {
            Ok(region)
        } else {
            Err(UiAutomationError::ScreenshotOutOfBounds {
                region,
                surface_width: physical_size.0,
                surface_height: physical_size.1,
            })
        }
    }
}

pub(crate) fn render_frame<W: FrameWidget>(
    state: &mut WindowState<W>,
    frame_started_at: Instant,
) -> crate::errors::Result<FrameTransaction<()>> {
    present_transaction(state, frame_started_at, |ui, async_executor, advance| {
        ui.render_attempt(async_executor, advance)
    })
}

pub(crate) fn screenshot<W: FrameWidget>(
    state: &mut WindowState<W>,
    region: ScreenshotRegion,
    frame_started_at: Instant,
) -> anyhow::Result<FrameTransaction<Screenshot>> {
    screenshot_capture(state, ScreenshotCapture::Region(region), frame_started_at)
}

pub(crate) fn screenshot_full<W: FrameWidget>(
    state: &mut WindowState<W>,
    frame_started_at: Instant,
) -> anyhow::Result<FrameTransaction<Screenshot>> {
    screenshot_capture(state, ScreenshotCapture::Full, frame_started_at)
}

fn screenshot_capture<W: FrameWidget>(
    state: &mut WindowState<W>,
    capture: ScreenshotCapture,
    frame_started_at: Instant,
) -> anyhow::Result<FrameTransaction<Screenshot>> {
    present_transaction(state, frame_started_at, |ui, async_executor, advance| {
        // Pending resizes are applied before the frame coordinator invokes this closure. Resolve
        // and validate the capture against that final transaction size, not the previous frame.
        let region = capture
            .region(ui.physical_size())
            .map_err(anyhow::Error::new)?;
        ui.screenshot(region, async_executor, advance)
    })
    .map_err(screenshot_error)
}

/// Runs one complete frame transaction. Retry policy, abort cleanup, and the stalled latch all
/// live in `FrameCoordinator`, so native redraws and automation screenshots cannot diverge.
fn present_transaction<W: Widget, T>(
    state: &mut WindowState<W>,
    frame_started_at: Instant,
    mut attempt: impl FnMut(&mut UI<W>, &AsyncExecutor, bool) -> crate::errors::Result<FrameAttempt<T>>,
) -> crate::errors::Result<FrameTransaction<T>> {
    let pending_redraw_epoch = state.window.pending_redraw_epoch();
    apply_pending_resizes(state)?;
    let redraw_signal = state.ui.redraw_signal.clone();
    let transaction = state.frame_coordinator.run(
        state.ui.as_mut(),
        &redraw_signal,
        |ui, advance| attempt(ui, &state.async_executor, advance),
        |ui| ui.discard_pending_interaction_requests(),
        |ui| ui.scene.dynamic_mutation_pending_stamp(),
    )?;
    match transaction {
        FrameTransaction::Presented(output) => {
            finish_presented_frame(state, frame_started_at, pending_redraw_epoch)?;
            Ok(FrameTransaction::Presented(output))
        }
        FrameTransaction::Deferred(reason) => {
            schedule_deferred_frame(state, reason);
            Ok(FrameTransaction::Deferred(reason))
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DeferredRedraw {
    NextPaint,
    At(Instant),
}

fn deferred_redraw(
    reason: FrameDeferReason,
    now: Instant,
    interval: std::time::Duration,
) -> DeferredRedraw {
    match reason {
        FrameDeferReason::Timeout => DeferredRedraw::At(now + interval),
        #[cfg(feature = "vulkan")]
        FrameDeferReason::Outdated => DeferredRedraw::At(now + interval),
        FrameDeferReason::Occluded => DeferredRedraw::NextPaint,
    }
}

fn schedule_deferred_frame<W: Widget>(state: &mut WindowState<W>, reason: FrameDeferReason) {
    match deferred_redraw(reason, Instant::now(), state.frame_interval) {
        DeferredRedraw::NextPaint => state.window.arm_redraw_for_next_paint(),
        DeferredRedraw::At(deadline) => state.window.request_redraw_at(deadline),
    }
}

fn finish_presented_frame<W: Widget>(
    state: &mut WindowState<W>,
    frame_started_at: Instant,
    pending_redraw_epoch: u64,
) -> crate::errors::Result<()> {
    // A successful frame supersedes only the native paint request that already existed when the
    // transaction began. Epoch comparison preserves a newer request raised during layout/render.
    state.window.complete_redraw_epoch(pending_redraw_epoch);
    synchronize_frame_time(&mut state.last_frame_time, frame_started_at);
    // Presentation has completed even if native semantic publication fails. Retire its scheduler
    // timestamp and epoch first, then preserve the actual publication failure for the caller.
    if state.window.accessibility_is_active() {
        let snapshot = state.ui.automation_snapshot()?;
        state.window.publish_accessibility(&snapshot)?;
    }
    Ok(())
}

fn apply_pending_resizes<W: Widget>(state: &mut WindowState<W>) -> crate::errors::Result<()> {
    let Some(sizes) = state.pending_viewport_resize else {
        return Ok(());
    };
    state.ui.resize_viewport(sizes)?;
    state.pending_viewport_resize = None;
    Ok(())
}

fn synchronize_frame_time(last_frame_time: &mut Instant, frame_started_at: Instant) {
    *last_frame_time = frame_started_at;
}

fn screenshot_error(error: crate::errors::AppError) -> anyhow::Error {
    match error {
        crate::errors::AppError::Other(source) => source,
        error => anyhow::Error::new(error),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        DeferredRedraw, ScreenshotCapture, deferred_redraw, screenshot_error,
        synchronize_frame_time,
    };
    use crate::frame::FrameDeferReason;

    #[test]
    fn programmatic_frame_replaces_stale_scheduler_anchor() {
        let frame_started_at = Instant::now();
        let mut last_frame_time = frame_started_at - Duration::from_secs(1);

        synchronize_frame_time(&mut last_frame_time, frame_started_at);

        assert_eq!(last_frame_time, frame_started_at);
    }

    #[test]
    fn deferred_surface_retries_wait_for_the_correct_external_signal() {
        let now = Instant::now();
        let interval = Duration::from_millis(7);

        assert_eq!(
            deferred_redraw(FrameDeferReason::Timeout, now, interval),
            DeferredRedraw::At(now + interval)
        );
        assert_eq!(
            deferred_redraw(FrameDeferReason::Occluded, now, interval),
            DeferredRedraw::NextPaint
        );
        #[cfg(feature = "vulkan")]
        assert_eq!(
            deferred_redraw(FrameDeferReason::Outdated, now, interval),
            DeferredRedraw::At(now + interval)
        );
    }

    #[test]
    fn full_screenshot_region_uses_the_size_inside_its_frame_transaction() {
        assert_eq!(
            ScreenshotCapture::Full.region((900, 640)).unwrap(),
            crate::rendering::screenshot::ScreenshotRegion::new(0, 0, 900, 640)
        );
    }

    #[test]
    fn regional_screenshot_is_validated_against_the_transaction_size() {
        let region = crate::rendering::screenshot::ScreenshotRegion::new(800, 500, 100, 140);
        assert_eq!(
            ScreenshotCapture::Region(region).region((900, 640)),
            Ok(region)
        );
        assert_eq!(
            ScreenshotCapture::Region(region).region((850, 600)),
            Err(
                crate::window::automation::UiAutomationError::ScreenshotOutOfBounds {
                    region,
                    surface_width: 850,
                    surface_height: 600,
                }
            )
        );
    }

    #[test]
    fn regional_screenshot_keeps_its_typed_bounds_error() {
        let expected = crate::window::automation::UiAutomationError::ScreenshotOutOfBounds {
            region: crate::rendering::screenshot::ScreenshotRegion::new(800, 500, 100, 140),
            surface_width: 850,
            surface_height: 600,
        };
        let transported = screenshot_error(crate::errors::AppError::Other(anyhow::Error::new(
            expected.clone(),
        )));

        assert_eq!(
            transported
                .downcast::<crate::window::automation::UiAutomationError>()
                .unwrap(),
            expected
        );
    }
}
