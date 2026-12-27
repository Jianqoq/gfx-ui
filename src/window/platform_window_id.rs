use std::sync::atomic::AtomicU64;

use super::native_identity::{IdentityExhausted, next_identity};

static NEXT_WINDOW_ID: AtomicU64 = AtomicU64::new(0);

/// Stable application-facing identity for a native window.
///
/// The ID comes from a process-wide sequence instead of a native handle because operating systems
/// may reuse handles after a window closes. This prevents queued automation or platform events
/// from being delivered to an unrelated replacement window.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PlatformWindowId(u64);

impl PlatformWindowId {
    #[cfg(any(test, not(target_os = "windows")))]
    pub(crate) const INVALID: Self = Self(0);

    pub(crate) fn next() -> Result<Self, IdentityExhausted> {
        next_identity(&NEXT_WINDOW_ID).map(Self)
    }

    pub(crate) const fn as_u64(self) -> u64 {
        self.0
    }

    #[cfg(target_os = "macos")]
    pub(crate) const fn from_u64(value: u64) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::PlatformWindowId;

    #[test]
    fn generated_ids_are_nonzero_and_unique() {
        let first = PlatformWindowId::next().unwrap();
        let second = PlatformWindowId::next().unwrap();

        assert_ne!(first, PlatformWindowId::INVALID);
        assert_ne!(first, second);
    }
}
