use tokio::sync::oneshot;

use crate::window::automation::{UiActionOutput, UiAutomationError};

type ResizeCompletion = oneshot::Sender<Result<UiActionOutput, UiAutomationError>>;

/// Native completion and GPU presentation are independent facts. An intermediate WM_SIZE/frame
/// cannot acknowledge a pointer transaction that still owns the native modal loop.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ResizeWait {
    Presentation((u32, u32)),
    #[cfg(any(target_os = "windows", test))]
    Native {
        request: super::native_resize::NativeResizeId,
        presented: Option<(u32, u32)>,
    },
}

struct PendingResize<T> {
    target: T,
    wait: ResizeWait,
    completion: Option<ResizeCompletion>,
}

/// Coalesced frames acknowledge earlier, ready resize requests for the same window. Native
/// transactions remain pending until their own tagged outcome, including constrained no-ops.
pub(crate) struct ResizeTracker<T> {
    pending: Vec<PendingResize<T>>,
}

impl<T: Copy + Eq> ResizeTracker<T> {
    pub(crate) fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    pub(crate) fn register(
        &mut self,
        target: T,
        wait: ResizeWait,
        completion: Option<ResizeCompletion>,
    ) {
        self.pending.push(PendingResize {
            target,
            wait,
            completion,
        });
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn native_finished(
        &mut self,
        target: T,
        request: super::native_resize::NativeResizeId,
        applied: (u32, u32),
    ) {
        let Some((pending, presented)) = self.pending.iter_mut().find_map(|pending| {
            if pending.target == target
                && let ResizeWait::Native {
                    request: id,
                    presented,
                } = pending.wait
                && id == request
            {
                Some((pending, presented))
            } else {
                None
            }
        }) else {
            return;
        };
        pending.wait = ResizeWait::Presentation(applied);
        if presented == Some(applied) {
            self.complete_presented(target, applied);
        }
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn native_failed(
        &mut self,
        target: T,
        request: super::native_resize::NativeResizeId,
        error: UiAutomationError,
    ) {
        if let Some(index) = self.pending.iter().position(|pending| {
            pending.target == target
                && matches!(pending.wait, ResizeWait::Native { request: id, .. } if id == request)
        }) {
            Self::complete(self.pending.remove(index), Err(error));
        }
    }

    pub(crate) fn complete_presented(&mut self, target: T, presented: (u32, u32)) {
        #[cfg(any(target_os = "windows", test))]
        for pending in self
            .pending
            .iter_mut()
            .filter(|pending| pending.target == target)
        {
            if let ResizeWait::Native {
                presented: last, ..
            } = &mut pending.wait
            {
                *last = Some(presented);
            }
        }
        let Some(completed_through) = self.pending.iter().rposition(|pending| {
            pending.target == target
                && matches!(pending.wait, ResizeWait::Presentation(size) if size == presented)
        }) else {
            return;
        };
        for index in (0..=completed_through).rev() {
            if self.pending[index].target == target
                && matches!(self.pending[index].wait, ResizeWait::Presentation(_))
            {
                Self::complete(
                    self.pending.remove(index),
                    Ok(UiActionOutput::Resized {
                        width: presented.0,
                        height: presented.1,
                    }),
                );
            }
        }
    }

    pub(crate) fn complete_target(
        &mut self,
        target: T,
        result: Result<UiActionOutput, UiAutomationError>,
    ) {
        // Preserve the order of other windows' pending requests while retiring this owner.
        for index in (0..self.pending.len()).rev() {
            if self.pending[index].target == target {
                Self::complete(self.pending.remove(index), result.clone());
            }
        }
    }

    fn complete(pending: PendingResize<T>, result: Result<UiActionOutput, UiAutomationError>) {
        if let Some(completion) = pending.completion {
            let _ = completion.send(result);
        }
    }
}

#[cfg(test)]
mod tests;
