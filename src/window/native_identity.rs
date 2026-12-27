//! Monotonic native ownership identities and lossless Win32 message transport.
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("native identity space exhausted")]
pub(crate) struct IdentityExhausted;

pub(super) fn next_identity(counter: &AtomicU64) -> Result<u64, IdentityExhausted> {
    // Store the last allocated ID. Exhaustion leaves MAX in place instead of wrapping and
    // reissuing an earlier owner after a zero-skipping retry.
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
            last.checked_add(1)
        })
        .map(|last| last + 1)
        .map_err(|_| IdentityExhausted)
}

#[cfg(any(target_os = "windows", test))]
pub(super) const fn message_parts(identity: u64) -> (usize, isize) {
    (identity as u32 as usize, (identity >> 32) as u32 as isize)
}

#[cfg(any(target_os = "windows", test))]
pub(super) const fn identity_from_message(low: usize, high: isize) -> u64 {
    (low as u32 as u64) | ((high as u32 as u64) << 32)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use super::*;

    #[test]
    fn identities_are_nonzero_and_exhaust_without_reusing_an_owner() {
        let fresh = AtomicU64::new(0);
        assert_eq!(next_identity(&fresh), Ok(1));
        assert_eq!(next_identity(&fresh), Ok(2));

        let final_owner = AtomicU64::new(u64::MAX - 1);
        assert_eq!(next_identity(&final_owner), Ok(u64::MAX));
        for _ in 0..2 {
            assert_eq!(next_identity(&final_owner), Err(IdentityExhausted));
        }
    }

    #[test]
    fn native_messages_preserve_both_halves_of_the_identity() {
        for id in [
            1,
            u64::from(u32::MAX),
            1 << 32,
            0x9876_5432_1234_abcd,
            u64::MAX,
        ] {
            let (low, high) = message_parts(id);
            assert_eq!(identity_from_message(low, high), id);
            assert_eq!(low as u32, id as u32);
            assert_eq!(high as u32, (id >> 32) as u32);
        }
    }
}
