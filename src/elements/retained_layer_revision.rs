/// Tracks the complete retained-layer identity without hashing recorded commands.
///
/// Tileink trusts explicit revisions, so changing any layer parameter advances the revision in
/// O(1). This is the invalidation contract, not a fallback.
pub(crate) struct RetainedLayerRevision<const N: usize> {
    signature: Option<[u32; N]>,
    revision: u64,
}

impl<const N: usize> RetainedLayerRevision<N> {
    pub(crate) const fn new() -> Self {
        Self {
            signature: None,
            revision: 0,
        }
    }

    pub(crate) fn update(&mut self, signature: [u32; N]) -> u64 {
        if self.signature.is_some_and(|current| current != signature) {
            self.revision = self.revision.wrapping_add(1);
        }
        self.signature = Some(signature);
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_advances_only_when_the_complete_signature_changes() {
        let mut revision = RetainedLayerRevision::<2>::new();
        assert_eq!(revision.update([1, 2]), 0);
        assert_eq!(revision.update([1, 2]), 0);
        assert_eq!(revision.update([2, 1]), 1);
    }
}
