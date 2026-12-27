use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::errors::TeardownErrors;

use super::*;

static POINTER_OWNED: AtomicBool = AtomicBool::new(false);

/// Independent UI event loops still mutate the same desktop cursor. Keep ownership until the
/// request (including reentrant native cleanup) is retired, with automatic rollback on errors.
struct PointerOwner;

impl PointerOwner {
    fn acquire() -> anyhow::Result<Self> {
        POINTER_OWNED
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self)
            .map_err(|_| ResizeError::Busy.into())
    }
}

impl Drop for PointerOwner {
    fn drop(&mut self) {
        POINTER_OWNED.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Entering,
    Entered,
    Input,
    Cleaning,
}

struct Active {
    original: ScreenPoint,
    stage: Stage,
    held: bool,
    closed: bool,
    errors: TeardownErrors,
}

enum State {
    Queued,
    Active(Active),
}

struct Request {
    _pointer: PointerOwner,
    owner: PlatformWindowId,
    id: NativeResizeId,
    plan: ResizePlan,
    state: State,
    caller_failed: bool,
}

/// Owner-thread native transaction. Model borrows end before every platform call.
#[derive(Default)]
pub(in crate::window) struct ResizeController {
    request: RefCell<Option<Request>>,
}

impl ResizeController {
    pub(in crate::window) fn start(
        &self,
        owner: PlatformWindowId,
        plan: ResizePlan,
        platform: &impl ResizePlatform,
    ) -> anyhow::Result<NativeResizeId> {
        if platform.native_mode_active()? {
            return Err(ResizeError::Busy.into());
        }
        let id = {
            let mut slot = self.request.borrow_mut();
            if slot.is_some() {
                return Err(ResizeError::Busy.into());
            }
            let id = NativeResizeId::next()?;
            let pointer = PointerOwner::acquire()?;
            *slot = Some(Request {
                _pointer: pointer,
                owner,
                id,
                plan,
                state: State::Queued,
                caller_failed: false,
            });
            id
        };
        // Posting commits only queued work. Cursor capture/mutation starts in the actual native
        // dispatch, so a failed post or a retired queued owner cannot strand a moved cursor.
        if let Err(error) = platform.post_begin(id) {
            drop(self.take(owner, id.0));
            return Err(error);
        }
        Ok(id)
    }

    pub(in crate::window) fn begin(
        &self,
        owner: PlatformWindowId,
        identity: u64,
        platform: &impl ResizePlatform,
    ) {
        let Some((id, plan)) = self
            .with_request(owner, identity, |request| {
                matches!(request.state, State::Queued).then_some((request.id, request.plan))
            })
            .flatten()
        else {
            return;
        };
        let original = match platform.native_mode_active().and_then(|busy| {
            if busy {
                Err(ResizeError::Busy.into())
            } else {
                platform.cursor_position()
            }
        }) {
            Ok(original) => original,
            Err(error) => {
                if self.take(owner, identity).is_some() {
                    platform.failed(id, UiAutomationError::ActionFailed(format!("{error:#}")));
                    platform.finished(id, Err(error));
                }
                return;
            }
        };
        let activated = self
            .with_request(owner, identity, |request| {
                request.state = State::Active(Active {
                    original,
                    stage: Stage::Entering,
                    held: false,
                    closed: false,
                    errors: TeardownErrors::default(),
                });
            })
            .is_some();
        if !activated {
            return;
        }
        if let Err(error) = platform.move_cursor(plan.start) {
            self.record(owner, identity, error);
        } else if self.can_continue(owner, identity)
            && let Err(error) = platform.run_native_loop(plan.edge)
        {
            self.record(owner, identity, error);
        }
        self.finish(owner, identity, platform);
    }

    pub(in crate::window) fn entered(
        &self,
        owner: PlatformWindowId,
        platform: &impl ResizePlatform,
    ) {
        let id = {
            let mut slot = self.request.borrow_mut();
            let Some(request) = slot.as_mut().filter(|request| request.owner == owner) else {
                return;
            };
            let State::Active(active) = &mut request.state else {
                return;
            };
            if active.closed || !matches!(active.stage, Stage::Entering) {
                return;
            }
            active.stage = Stage::Entered;
            request.id
        };
        if let Err(error) = platform.post_drive(id) {
            self.fail_running(owner, id, error, platform);
        }
    }

    pub(in crate::window) fn drive(
        &self,
        owner: PlatformWindowId,
        identity: u64,
        platform: &impl ResizePlatform,
    ) {
        let Some((id, target)) = self
            .with_request(owner, identity, |request| {
                let State::Active(active) = &mut request.state else {
                    return None;
                };
                if active.closed || !matches!(active.stage, Stage::Entered) {
                    return None;
                }
                active.stage = Stage::Input;
                Some((request.id, request.plan.target))
            })
            .flatten()
        else {
            return;
        };
        if let Err(error) = platform.move_cursor(target) {
            self.fail_running(owner, id, error, platform);
            return;
        }
        if !self.can_continue(owner, identity) {
            return;
        }
        if let Err(error) = platform.inject_completion() {
            if error.inserted == 1 {
                let _ = self.with_active(owner, identity, |active| active.held = true);
            }
            self.fail_running(owner, id, error.into(), platform);
        }
    }

    pub(in crate::window) fn destroyed(
        &self,
        owner: PlatformWindowId,
        platform: &impl ResizePlatform,
    ) {
        let retired = {
            let mut slot = self.request.borrow_mut();
            let Some(request) = slot.as_mut().filter(|request| request.owner == owner) else {
                return;
            };
            match &mut request.state {
                State::Queued => slot.take(),
                State::Active(active) => {
                    if active.closed {
                        return;
                    }
                    active.closed = true;
                    if !request.caller_failed {
                        active
                            .errors
                            .record_error(anyhow::Error::new(ResizeError::OwnerClosed).into());
                    }
                    None
                }
            }
        };
        let id = retired.as_ref().map(|request| request.id).or_else(|| {
            self.request
                .borrow()
                .as_ref()
                .filter(|request| request.owner == owner)
                .map(|request| request.id)
        });
        if let Some(id) = id {
            if retired.is_some() {
                platform.failed(id, UiAutomationError::WindowClosed);
            } else {
                self.fail_caller(owner, id, UiAutomationError::WindowClosed, platform);
            }
        }
        if let Some(request) = retired {
            platform.finished(request.id, Err(ResizeError::OwnerClosed.into()));
        }
        // An active request remains owned until its actual native call returns; restoration
        // during WM_DESTROY/WM_EXITSIZEMOVE could otherwise change an unfinished sizing loop.
    }

    fn fail_running(
        &self,
        owner: PlatformWindowId,
        id: NativeResizeId,
        primary: anyhow::Error,
        platform: &impl ResizePlatform,
    ) {
        let message = format!("{primary:#}");
        self.record(owner, id.0, primary);
        self.fail_caller(
            owner,
            id,
            UiAutomationError::ActionFailed(message),
            platform,
        );
        if let Err(error) = self.release_if_held(owner, id.0, platform) {
            self.record(owner, id.0, error);
        }
        if self.with_active(owner, id.0, |active| !active.closed) == Some(true) {
            platform.cancel_native_loop();
        }
    }

    fn finish(&self, owner: PlatformWindowId, identity: u64, platform: &impl ResizePlatform) {
        let Some((original, errors)) = self.with_active(owner, identity, |active| {
            if active.errors.errors().is_empty() {
                match active.stage {
                    Stage::Entering => active
                        .errors
                        .record_error(anyhow::Error::new(ResizeError::NotEntered).into()),
                    Stage::Entered => active
                        .errors
                        .record_error(anyhow::Error::new(ResizeError::Interrupted).into()),
                    Stage::Input | Stage::Cleaning => {}
                }
            }
            active.stage = Stage::Cleaning;
            (active.original, std::mem::take(&mut active.errors))
        }) else {
            return;
        };
        let result = errors.finish_anyhow().and_then(|()| {
            let size = platform.client_size()?;
            // An empty native client is a real surface state, but cannot acknowledge a positive
            // resize: waiting for presentation of that extent would leave its caller pending.
            if size.0 == 0 || size.1 == 0 {
                return Err(ResizeError::EmptyClient.into());
            }
            Ok(size)
        });
        if let Err(error) = &result {
            self.fail_caller(
                owner,
                NativeResizeId(identity),
                UiAutomationError::ActionFailed(format!("{error:#}")),
                platform,
            );
        }
        let mut cleanup = TeardownErrors::default();
        cleanup.record(self.release_if_held(owner, identity, platform));
        cleanup.record(platform.move_cursor(original));
        // Keep the global pointer reservation through native cleanup. Reentrant destruction or
        // another request during restoration must not replace this transaction's ownership.
        let Some(request) = self.take(owner, identity) else {
            return;
        };
        if let State::Active(active) = request.state {
            cleanup.record(active.errors.finish_anyhow());
        }
        let cleanup = cleanup.finish_anyhow();
        let result = match result {
            Ok(size) => cleanup.map(|()| size),
            Err(primary) => Err(TeardownErrors::with_cleanup(primary, cleanup)),
        };
        if !request.caller_failed
            && let Err(error) = &result
        {
            platform.failed(
                request.id,
                UiAutomationError::ActionFailed(format!("{error:#}")),
            );
        }
        platform.finished(request.id, result);
    }

    fn fail_caller(
        &self,
        owner: PlatformWindowId,
        id: NativeResizeId,
        error: UiAutomationError,
        platform: &impl ResizePlatform,
    ) {
        if self.with_request(owner, id.0, |request| {
            !std::mem::replace(&mut request.caller_failed, true)
        }) == Some(true)
        {
            platform.failed(id, error);
        }
    }

    fn release_if_held(
        &self,
        owner: PlatformWindowId,
        identity: u64,
        platform: &impl ResizePlatform,
    ) -> anyhow::Result<()> {
        if self.with_active(owner, identity, |active| active.held) == Some(true) {
            platform.release_button()?;
            let _ = self.with_active(owner, identity, |active| active.held = false);
        }
        Ok(())
    }

    fn can_continue(&self, owner: PlatformWindowId, identity: u64) -> bool {
        self.with_active(owner, identity, |active| {
            !active.closed && active.errors.errors().is_empty()
        }) == Some(true)
    }

    fn record(&self, owner: PlatformWindowId, identity: u64, error: anyhow::Error) {
        let _ = self.with_active(owner, identity, |active| {
            active.errors.record_error(error.into())
        });
    }

    fn with_active<R>(
        &self,
        owner: PlatformWindowId,
        identity: u64,
        update: impl FnOnce(&mut Active) -> R,
    ) -> Option<R> {
        self.with_request(owner, identity, |request| match &mut request.state {
            State::Active(active) => Some(update(active)),
            State::Queued => None,
        })
        .flatten()
    }

    fn with_request<R>(
        &self,
        owner: PlatformWindowId,
        identity: u64,
        update: impl FnOnce(&mut Request) -> R,
    ) -> Option<R> {
        let mut slot = self.request.borrow_mut();
        let request = slot
            .as_mut()
            .filter(|request| request.owner == owner && request.id.0 == identity)?;
        Some(update(request))
    }

    fn take(&self, owner: PlatformWindowId, identity: u64) -> Option<Request> {
        let mut slot = self.request.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|request| request.owner == owner && request.id.0 == identity)
        {
            slot.take()
        } else {
            None
        }
    }
}
