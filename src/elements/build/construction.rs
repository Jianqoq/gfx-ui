//! Resource ownership while a widget or a pool slot is being assembled.
use super::*;
use crate::layout::tree::ConstructionScope;
use rustc_hash::FxHashSet;
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
};

struct Construction<'ctx, 'build> {
    context: &'ctx mut BuildContext<'build>,
    scope: ConstructionScope,
}

impl Drop for Construction<'_, '_> {
    fn drop(&mut self) {
        self.context.tree.finish_construction();
    }
}

fn panic_error(phase: &str, payload: Box<dyn Any + Send>) -> anyhow::Error {
    let message = if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else {
        format!("panic payload of type {:?}", payload.as_ref().type_id())
    };
    anyhow::anyhow!("{phase} panicked: {message}")
}

impl<'build> BuildContext<'build> {
    /// Assemble newly owned widgets/resources before publishing their Rust owner.
    ///
    /// Success transfers the new resources to the returned value or its established layout
    /// owner. Failure retires every allocation in this scope, including completed nested builds.
    /// This does not undo mutations to committed widgets or external application state; setup
    /// callbacks must configure only the new objects until successful publication.
    /// Construction and unmount panics become build errors so required cleanup can finish.
    pub fn construct<T>(
        &mut self,
        create: impl FnOnce(&mut Self) -> crate::errors::Result<T>,
    ) -> crate::errors::Result<T> {
        let scope = self.tree.begin_construction();
        let owner = Construction {
            context: self,
            scope,
        };
        let result = match catch_unwind(AssertUnwindSafe(|| create(owner.context))) {
            Ok(result) => result,
            Err(payload) => Err(panic_error("widget construction", payload).into()),
        };
        match result {
            Ok(value) => Ok(value),
            Err(primary) => {
                let cleanup = owner.context.cleanup_construction(&owner.scope);
                Err(TeardownErrors::with_cleanup(primary, cleanup))
            }
        }
    }

    pub(super) fn invoke_unmount(
        &mut self,
        id: ElementId,
        cleanup: impl FnOnce(&mut Self) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        match catch_unwind(AssertUnwindSafe(|| cleanup(self))) {
            Ok(result) => result,
            Err(payload) => Err(panic_error("widget unmount callback", payload)
                .context(format!("unmount owner {id:?}"))),
        }
    }

    fn construction_cleanup_order(&self, nodes: &[ElementId]) -> anyhow::Result<Vec<ElementId>> {
        let owned: FxHashSet<_> = nodes.iter().copied().collect();
        let mut ordered = Vec::with_capacity(nodes.len());
        let mut stack = Vec::new();
        for &id in nodes {
            if !self.tree.has_node(id) {
                ordered.push(id);
                continue;
            }
            let node = self.tree.node(id)?;
            if node
                .parent()
                .is_some_and(|parent| owned.contains(&parent.id()))
            {
                continue;
            }
            stack.push((id, false));
            while let Some((id, visited)) = stack.pop() {
                if visited {
                    ordered.push(id);
                    continue;
                }
                stack.push((id, true));
                let node = self.tree.node(id)?;
                let children: Vec<_> = node
                    .child_ids()
                    .filter(|child| owned.contains(child))
                    .collect();
                stack.extend(children.into_iter().rev().map(|child| (child, false)));
            }
        }
        Ok(ordered)
    }

    fn cleanup_construction(&mut self, scope: &ConstructionScope) -> anyhow::Result<()> {
        let mut errors = TeardownErrors::default();
        loop {
            let owned = self.tree.construction_nodes(scope);
            let order = self.construction_cleanup_order(&owned)?;
            for id in order {
                errors.record(self.retire_element(id));
            }
            if self.tree.construction_node_count(scope) == owned.len()
                && !owned
                    .iter()
                    .any(|id| self.event_hooks.on_unmount.contains_key(id))
            {
                return errors.finish_anyhow();
            }
        }
    }
}
