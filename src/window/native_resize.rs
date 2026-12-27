//! Owner-thread native sizing. The platform owns message delivery; this module owns the request.
use std::sync::atomic::AtomicU64;

use super::{
    automation::{ResizeEdge, UiAutomationError},
    native_identity,
    platform_window::PlatformWindowId,
};

mod controller;
mod geometry;

pub(super) use controller::ResizeController;
pub(super) use geometry::{ResizePlan, ScreenPoint, ScreenRect};

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NativeResizeId(u64);

impl NativeResizeId {
    pub(super) fn next() -> Result<Self, native_identity::IdentityExhausted> {
        native_identity::next_identity(&NEXT_REQUEST).map(Self)
    }

    pub(super) fn message_parts(self) -> (usize, isize) {
        native_identity::message_parts(self.0)
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ResizeError {
    #[error("native resize already owns the desktop pointer")]
    Busy,
    #[error("native resize owner closed")]
    OwnerClosed,
    #[error("native sizing command did not enter its modal loop")]
    NotEntered,
    #[error("native sizing ended before the requested input completed")]
    Interrupted,
    #[error("native sizing ended with an empty client area")]
    EmptyClient,
}

#[derive(Debug, thiserror::Error)]
#[error("native resize input inserted {inserted} of {expected} events")]
pub(super) struct InputFailure {
    pub(super) inserted: u32,
    pub(super) expected: u32,
    #[source]
    pub(super) source: Option<anyhow::Error>,
}

/// The concrete Win32 adapter is statically dispatched. No controller borrow crosses these calls:
/// native messages can reenter the same controller while a platform operation is running.
pub(super) trait ResizePlatform {
    fn native_mode_active(&self) -> anyhow::Result<bool>;
    fn cursor_position(&self) -> anyhow::Result<ScreenPoint>;
    fn move_cursor(&self, point: ScreenPoint) -> anyhow::Result<()>;
    fn post_begin(&self, request: NativeResizeId) -> anyhow::Result<()>;
    fn post_drive(&self, request: NativeResizeId) -> anyhow::Result<()>;
    fn run_native_loop(&self, edge: ResizeEdge) -> anyhow::Result<()>;
    fn inject_completion(&self) -> Result<(), InputFailure>;
    fn release_button(&self) -> Result<(), InputFailure>;
    fn cancel_native_loop(&self);
    fn client_size(&self) -> anyhow::Result<(u32, u32)>;
    fn failed(&self, request: NativeResizeId, error: UiAutomationError);
    fn finished(&self, request: NativeResizeId, result: anyhow::Result<(u32, u32)>);
}

#[cfg(test)]
mod tests;
