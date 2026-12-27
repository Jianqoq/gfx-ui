use super::*;
use tokio::sync::oneshot::error::TryRecvError;

fn wait(
    tracker: &mut ResizeTracker<u8>,
    target: u8,
    state: ResizeWait,
) -> tokio::sync::oneshot::Receiver<Result<UiActionOutput, UiAutomationError>> {
    let (completion, result) = oneshot::channel();
    tracker.register(target, state, Some(completion));
    result
}

fn native(
    request: super::super::native_resize::NativeResizeId,
    presented: Option<(u32, u32)>,
) -> ResizeWait {
    ResizeWait::Native { request, presented }
}

fn assert_resized(
    result: &mut tokio::sync::oneshot::Receiver<Result<UiActionOutput, UiAutomationError>>,
    size: (u32, u32),
) {
    assert!(
        matches!(result.try_recv(), Ok(Ok(UiActionOutput::Resized { width, height })) if (width, height) == size)
    );
}

#[test]
fn coalesced_present_completes_only_ready_superseded_requests() {
    let mut tracker = ResizeTracker::new();
    let mut first = wait(&mut tracker, 1, ResizeWait::Presentation((1600, 1000)));
    let mut final_request = wait(&mut tracker, 1, ResizeWait::Presentation((1472, 928)));
    tracker.complete_presented(1, (1568, 982));
    assert_eq!(first.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(final_request.try_recv(), Err(TryRecvError::Empty));
    tracker.complete_presented(1, (1472, 928));
    assert_resized(&mut first, (1472, 928));
    assert_resized(&mut final_request, (1472, 928));
    assert!(tracker.pending.is_empty());
}

#[test]
fn native_completion_requires_both_actual_end_and_final_presentation() {
    for frame_before_end in [false, true] {
        let mut tracker = ResizeTracker::new();
        let request = super::super::native_resize::NativeResizeId::next().unwrap();
        let mut result = wait(&mut tracker, 1, native(request, Some((640, 480))));
        tracker.complete_presented(1, (700, 500));
        if frame_before_end {
            tracker.complete_presented(1, (800, 600));
        }
        assert_eq!(result.try_recv(), Err(TryRecvError::Empty));
        tracker.native_finished(1, request, (800, 600));
        if !frame_before_end {
            assert_eq!(result.try_recv(), Err(TryRecvError::Empty));
            tracker.complete_presented(1, (800, 600));
        }
        assert_resized(&mut result, (800, 600));
        assert!(tracker.pending.is_empty());
    }
}

#[test]
fn constrained_no_op_native_resize_uses_the_already_accepted_viewport() {
    let mut tracker = ResizeTracker::new();
    let request = super::super::native_resize::NativeResizeId::next().unwrap();
    let mut result = wait(&mut tracker, 1, native(request, Some((320, 240))));
    tracker.native_finished(1, request, (320, 240));
    assert_resized(&mut result, (320, 240));
}

#[test]
fn ordinary_presentation_cannot_drain_a_still_active_native_transaction() {
    let mut tracker = ResizeTracker::new();
    let request = super::super::native_resize::NativeResizeId::next().unwrap();
    let mut earlier = wait(&mut tracker, 1, ResizeWait::Presentation((500, 400)));
    let mut active = wait(&mut tracker, 1, native(request, None));
    let mut ordinary = wait(&mut tracker, 1, ResizeWait::Presentation((800, 600)));
    tracker.complete_presented(1, (800, 600));
    assert_resized(&mut earlier, (800, 600));
    assert_resized(&mut ordinary, (800, 600));
    assert_eq!(active.try_recv(), Err(TryRecvError::Empty));
    tracker.native_finished(1, request, (800, 600));
    assert_resized(&mut active, (800, 600));
}

#[test]
fn tagged_failures_and_retired_callbacks_do_not_complete_another_request() {
    let mut tracker = ResizeTracker::new();
    let retired = super::super::native_resize::NativeResizeId::next().unwrap();
    let replacement = super::super::native_resize::NativeResizeId::next().unwrap();
    let mut failed = wait(&mut tracker, 1, native(retired, None));
    let mut other = wait(&mut tracker, 2, native(replacement, None));
    tracker.native_failed(2, retired, UiAutomationError::WindowClosed);
    assert_eq!(failed.try_recv(), Err(TryRecvError::Empty));
    tracker.native_failed(1, retired, UiAutomationError::WindowClosed);
    assert!(matches!(
        failed.try_recv(),
        Ok(Err(UiAutomationError::WindowClosed))
    ));
    let mut result = wait(&mut tracker, 1, native(replacement, None));
    tracker.native_finished(1, retired, (100, 100));
    tracker.native_failed(1, retired, UiAutomationError::WindowClosed);
    tracker.complete_presented(1, (800, 600));
    tracker.native_finished(1, replacement, (800, 600));
    assert_resized(&mut result, (800, 600));
    assert_eq!(other.try_recv(), Err(TryRecvError::Empty));
    tracker.complete_target(2, Err(UiAutomationError::WindowClosed));
    assert!(matches!(
        other.try_recv(),
        Ok(Err(UiAutomationError::WindowClosed))
    ));
    assert!(tracker.pending.is_empty());
}
