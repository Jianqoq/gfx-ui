#[cfg(test)]
use super::VirtualListRowBinding;
#[cfg(test)]
use gfx_ui::drag_drop::{ReorderId, ReorderPlacement};
#[cfg(test)]
use projection::projected_destination;
#[cfg(test)]
use std::cell::Cell;
#[cfg(test)]
use std::{cell::RefCell, rc::Rc};

mod projection;

pub(super) use projection::{
    ReorderPin, ReorderProjection, projected_placeholder_top, projected_top,
};

#[cfg(test)]
type IndexResolver = Rc<dyn Fn(usize) -> Option<ReorderId>>;
#[cfg(test)]
type EnabledResolver = Rc<dyn Fn() -> bool>;
#[cfg(test)]
type SharedEnabledResolver = Rc<RefCell<EnabledResolver>>;
#[cfg(test)]
fn reorder_is_enabled(enabled: &SharedEnabledResolver) -> bool {
    let predicate = enabled.borrow().clone();
    predicate()
}

#[cfg(test)]
fn bound_id(
    binding: &VirtualListRowBinding,
    resolve: &IndexResolver,
    enabled: &SharedEnabledResolver,
) -> Option<ReorderId> {
    reorder_is_enabled(enabled)
        .then(|| binding.index().and_then(|index| resolve(index)))
        .flatten()
}

#[cfg(test)]
fn bound_projection_destination(
    pin: &ReorderPin,
    binding: &VirtualListRowBinding,
    placement: ReorderPlacement,
) -> Option<usize> {
    let source = pin.source_index()?;
    let target = binding.index()?;
    (source != target).then(|| projected_destination(source, target, placement))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> ReorderId {
        ReorderId::new(value).unwrap()
    }

    // Regression: pool slots are stable elements but not stable logical rows. Capturing the mount
    // index made a scrolled row drag the item that used to occupy the slot.
    #[test]
    fn pooled_identity_is_resolved_after_every_rebind() {
        let binding = VirtualListRowBinding::new();
        let ids = Rc::new(vec![id("zero"), id("one"), id("two")]);
        let resolve: IndexResolver = Rc::new(move |index| ids.get(index).cloned());

        binding.set_index(Some(0));
        let enabled: SharedEnabledResolver = Rc::new(RefCell::new(Rc::new(|| true)));
        assert_eq!(bound_id(&binding, &resolve, &enabled), Some(id("zero")));
        binding.set_index(Some(2));
        assert_eq!(bound_id(&binding, &resolve, &enabled), Some(id("two")));
        binding.set_index(None);
        assert_eq!(bound_id(&binding, &resolve, &enabled), None);

        let replace = Rc::downgrade(&enabled);
        *enabled.borrow_mut() = Rc::new(move || {
            *replace.upgrade().unwrap().borrow_mut() = Rc::new(|| false);
            true
        });
        binding.set_index(Some(1));
        assert_eq!(bound_id(&binding, &resolve, &enabled), Some(id("one")));
        assert_eq!(bound_id(&binding, &resolve, &enabled), None);

        binding.set_index(Some(1));
        *enabled.borrow_mut() = Rc::new(|| false);
        assert_eq!(bound_id(&binding, &resolve, &enabled), None);
    }

    #[test]
    fn pointer_frequency_projection_uses_only_pinned_and_bound_indices() {
        let resolutions = Rc::new(Cell::new(0));
        let pin = ReorderPin::new(
            {
                let resolutions = Rc::clone(&resolutions);
                move |_| {
                    resolutions.set(resolutions.get() + 1);
                    Some(0)
                }
            },
            Rc::new(Cell::new(false)),
        );
        pin.begin(gfx_ui::ids::ElementId::new(7), id("source"), Some(10));
        let binding = VirtualListRowBinding::new();
        binding.set_index(Some(19_999));

        for _ in 0..1_000 {
            assert_eq!(
                bound_projection_destination(&pin, &binding, ReorderPlacement::After),
                Some(19_999)
            );
        }

        // A fast drag may deliver hundreds of Over events before a frame. None may trigger the
        // controller's O(N) identity validation; validation still runs once when drop commits.
        assert_eq!(resolutions.get(), 0);
    }
}
