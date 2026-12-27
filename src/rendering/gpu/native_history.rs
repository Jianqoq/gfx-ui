//! Target history identities never wrap or become shared by distinct native allocations.
pub(super) fn next(current: u64) -> anyhow::Result<u64> {
    current
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("native target history exhausted"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_last_identity_is_usable_and_exhaustion_is_an_error() {
        assert_eq!(super::next(0).unwrap(), 1);
        assert_eq!(super::next(u64::MAX - 1).unwrap(), u64::MAX);
        assert_eq!(
            super::next(u64::MAX).unwrap_err().to_string(),
            "native target history exhausted"
        );
    }
}
