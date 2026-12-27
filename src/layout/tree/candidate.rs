use super::*;

impl LayoutTree {
    pub(crate) fn begin_candidate_transaction(
        &mut self,
    ) -> anyhow::Result<LayoutCandidateTransaction> {
        if self.candidate.is_some() {
            anyhow::bail!("a layout candidate transaction is already active");
        }
        let token = self.next_candidate_token;
        self.next_candidate_token = self
            .next_candidate_token
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("layout candidate transaction token exhausted"))?;
        self.candidate = Some(LayoutCandidateLog {
            token,
            created: Vec::new(),
            owned: FxHashSet::default(),
            live: FxHashSet::default(),
        });
        Ok(LayoutCandidateTransaction {
            token,
            structure_generation: self.structure_generation,
            flow_generation: self.flow_generation,
            removed_nodes_len: self.removed_nodes.len(),
        })
    }

    pub(crate) fn candidate_nodes(
        &self,
        transaction: LayoutCandidateTransaction,
    ) -> anyhow::Result<Vec<ElementId>> {
        self.candidate_nodes_since(transaction, 0)
    }

    pub(crate) fn candidate_node_count(
        &self,
        transaction: LayoutCandidateTransaction,
    ) -> anyhow::Result<usize> {
        let candidate = self
            .candidate
            .as_ref()
            .filter(|candidate| candidate.token == transaction.token)
            .ok_or_else(|| anyhow::anyhow!("layout candidate transaction is not active"))?;
        Ok(candidate.created.len())
    }

    pub(crate) fn candidate_nodes_since(
        &self,
        transaction: LayoutCandidateTransaction,
        start: usize,
    ) -> anyhow::Result<Vec<ElementId>> {
        let candidate = self
            .candidate
            .as_ref()
            .filter(|candidate| candidate.token == transaction.token)
            .ok_or_else(|| anyhow::anyhow!("layout candidate transaction is not active"))?;
        anyhow::ensure!(
            start <= candidate.created.len(),
            "candidate node checkpoint is out of bounds"
        );
        Ok(candidate.created[start..].to_vec())
    }

    pub(crate) fn commit_candidate_children(
        &mut self,
        transaction: LayoutCandidateTransaction,
        parent: ElementId,
        expected_children: &[ElementId],
        final_children: &[ElementId],
    ) -> anyhow::Result<()> {
        let candidate = self
            .candidate
            .as_ref()
            .filter(|candidate| candidate.token == transaction.token)
            .ok_or_else(|| anyhow::anyhow!("layout candidate transaction is not active"))?;
        anyhow::ensure!(
            !candidate.live.contains(&parent),
            "candidate child commit parent must already be committed"
        );
        anyhow::ensure!(
            self.node(parent)?
                .child_ids()
                .eq(expected_children.iter().copied()),
            "dynamic host children changed while a mutation batch was preparing"
        );

        let mut seen = FxHashSet::default();
        let mut candidate_roots = FxHashSet::default();
        for &child in final_children {
            anyhow::ensure!(seen.insert(child), "dynamic host children must be unique");
            if candidate.live.contains(&child) {
                anyhow::ensure!(
                    self.parent(child)?.is_none(),
                    "a candidate child root is already attached"
                );
                candidate_roots.insert(child);
            } else {
                anyhow::ensure!(
                    self.parent(child)? == Some(parent),
                    "dynamic host commit cannot attach a foreign committed node"
                );
            }
        }
        for &node in &candidate.live {
            let parent = self.parent(node)?;
            if let Some(parent) = parent {
                anyhow::ensure!(
                    candidate.live.contains(&parent),
                    "a candidate subtree crosses into committed layout ancestry"
                );
            } else {
                anyhow::ensure!(
                    candidate_roots.contains(&node),
                    "every detached candidate root must be mounted"
                );
            }
        }
        // Every mutator maintains an acyclic tree. The ownership/root checks above therefore
        // prove each candidate reaches a mounted root; a second ancestry graph and cycle pass
        // are redundant. No callback runs between token validation and this publication.
        self.set_children_unchecked(parent, final_children)?;
        self.candidate = None;
        Ok(())
    }

    pub(crate) fn rollback_candidate_transaction(
        &mut self,
        transaction: LayoutCandidateTransaction,
    ) -> anyhow::Result<Vec<ElementId>> {
        let mut candidate = self.take_candidate(transaction)?;
        for &id in candidate.created.iter().rev() {
            if candidate.live.remove(&id) {
                self.remove_node_data(id)?;
            }
        }
        self.removed_nodes.truncate(transaction.removed_nodes_len);
        self.structure_generation = transaction.structure_generation;
        self.flow_generation = transaction.flow_generation;
        Ok(candidate.created)
    }

    fn take_candidate(
        &mut self,
        transaction: LayoutCandidateTransaction,
    ) -> anyhow::Result<LayoutCandidateLog> {
        self.candidate
            .take_if(|candidate| candidate.token == transaction.token)
            .ok_or_else(|| anyhow::anyhow!("layout candidate transaction is not active"))
    }

    pub(super) fn ensure_candidate_node(&self, id: ElementId) -> anyhow::Result<()> {
        if let Some(candidate) = &self.candidate
            && !candidate.live.contains(&id)
        {
            anyhow::bail!("candidate construction cannot mutate a committed layout node");
        }
        Ok(())
    }

    // Window resources have no candidate owner to retire on rollback. Reject publication
    // before mutation rather than letting a failed dynamic factory alter committed content.
    pub(crate) fn validate_window_resource_mutation(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.candidate.is_none(),
            "candidate construction cannot mutate window resources"
        );
        Ok(())
    }

    pub(crate) fn validate_candidate_owner(&self, id: ElementId) -> anyhow::Result<()> {
        self.ensure_candidate_node(id)
    }

    pub(crate) fn validate_candidate_retirement(&self, id: ElementId) -> anyhow::Result<()> {
        if let Some(candidate) = &self.candidate
            && !candidate.owned.contains(&id)
        {
            anyhow::bail!("candidate cleanup cannot retire a committed layout node");
        }
        Ok(())
    }
}
