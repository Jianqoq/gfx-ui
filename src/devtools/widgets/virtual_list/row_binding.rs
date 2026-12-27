#[cfg(test)]
use gfx_ui::var::DerivedCell;
use gfx_ui::var::StateCell;
use std::{cell::Cell, rc::Rc};

/// Stable state owned by one pooled row slot.
///
/// The row widget stays alive while `index` changes as the viewport scrolls. Event handlers must
/// read this value at dispatch time instead of capturing the index used during one bind.
#[derive(Clone)]
pub struct VirtualListRowBinding {
    index: StateCell<Option<usize>>,
    live: Rc<Cell<bool>>,
}

impl VirtualListRowBinding {
    pub(crate) fn new() -> Self {
        Self {
            index: StateCell::new(None),
            live: Rc::new(Cell::new(true)),
        }
    }

    pub fn index(&self) -> Option<usize> {
        self.index.get_val()
    }

    /// Derive presentation state from the changing logical index without exposing mutable row
    /// identity to application code.
    #[cfg(test)]
    pub fn map<T: Copy + 'static>(
        &self,
        compute: impl Fn(Option<usize>) -> T + 'static,
    ) -> DerivedCell<T> {
        self.index.map(compute)
    }

    pub(crate) fn set_index(&self, index: Option<usize>) {
        if self.live.get() {
            self.index.set_if_changed(index);
        }
    }

    pub(super) fn retire(&self) {
        self.live.set(false);
        self.index.set_if_changed(None);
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
    // StateCell observers follow normal synchronous/batch notification semantics, not a separate
    // transaction that could roll back observer side effects.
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
