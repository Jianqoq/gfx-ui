//! Paint acknowledgement and framework redraw ownership form one transaction.
use std::{
    num::NonZeroU64,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) fn acknowledged_request(
    pending: &AtomicU64,
    acknowledgement: anyhow::Result<()>,
) -> anyhow::Result<Option<NonZeroU64>> {
    acknowledgement?;
    Ok(NonZeroU64::new(pending.swap(0, Ordering::AcqRel)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_paint_preserves_the_request_and_success_consumes_the_latest_epoch_once() {
        let pending = AtomicU64::new(41);
        let error =
            acknowledged_request(&pending, Err(anyhow::anyhow!("paint context unavailable")))
                .unwrap_err();
        assert_eq!(error.to_string(), "paint context unavailable");
        assert_eq!(pending.load(Ordering::Acquire), 41);
        pending.store(42, Ordering::Release);
        assert_eq!(
            acknowledged_request(&pending, Ok(()))
                .unwrap()
                .map(NonZeroU64::get),
            Some(42)
        );
        assert_eq!(acknowledged_request(&pending, Ok(())).unwrap(), None);
    }
}
