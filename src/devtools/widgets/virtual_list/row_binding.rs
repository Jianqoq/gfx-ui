use std::{cell::Cell, rc::Rc};

/// Stable state owned by one pooled row slot.
///
/// The row widget stays alive while `index` changes as the viewport scrolls. Event handlers must
/// read this value at dispatch time instead of capturing the index used during one bind.
#[derive(Clone)]
pub struct VirtualListRowBinding(Rc<RowIdentity>);

struct RowIdentity {
    index: Cell<Option<usize>>,
    live: Cell<bool>,
}

impl VirtualListRowBinding {
    pub(super) fn new() -> Self {
        Self(Rc::new(RowIdentity {
            index: Cell::new(None),
            live: Cell::new(true),
        }))
    }

    pub fn index(&self) -> Option<usize> {
        self.0.index.get()
    }

    pub(super) fn set_index(&self, index: Option<usize>) {
        if self.0.live.get() {
            self.0.index.set(index);
        }
    }

    pub(super) fn retire(&self) {
        self.0.live.set(false);
        self.0.index.set(None);
    }
}

pub(super) fn bind_row_identity<T, E>(
    binding: &VirtualListRowBinding,
    index: usize,
    bind: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let previous = binding.index();
    // The binder observes the incoming identity. On Err only identity is restored, so layout can
    // retry this item; arbitrary widget or application mutations are the binder's responsibility.
    binding.set_index(Some(index));
    match bind() {
        Ok(value) => Ok(value),
        Err(error) => {
            binding.set_index(previous);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_row_bind_restores_the_previous_logical_identity_for_retry() {
        let binding = VirtualListRowBinding::new();
        binding.set_index(Some(7));

        let result = bind_row_identity(&binding, 42, || Err::<(), _>("bind failed"));

        assert_eq!(result, Err("bind failed"));
        assert_eq!(binding.index(), Some(7));
        let result = bind_row_identity(&binding, 42, || {
            binding.retire();
            Err::<(), _>("removed during bind")
        });
        assert_eq!(result, Err("removed during bind"));
        assert_eq!(
            binding.index(),
            None,
            "rollback must not revive a removed row"
        );
    }
}
