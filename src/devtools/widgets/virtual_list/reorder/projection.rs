#[cfg(test)]
use gfx_ui::drag_drop::{ReorderOperation, ReorderPlacement};
#[cfg(test)]
use std::cell::Cell;
use std::{cell::RefCell, rc::Rc};

use gfx_ui::{drag_drop::ReorderId, ids::ElementId, var::StateCell};

use super::super::VirtualExtentIndex;

type ItemIndexResolver = Rc<dyn Fn(&ReorderId) -> Option<usize>>;

#[derive(Clone)]
pub(in crate::devtools::widgets::virtual_list) struct PinnedRow {
    pub(in crate::devtools::widgets::virtual_list) element: ElementId,
    pub(in crate::devtools::widgets::virtual_list) item: ReorderId,
    /// Current source index, or `None` after the source item was removed during capture.
    pub(in crate::devtools::widgets::virtual_list) index: Option<usize>,
    pub(in crate::devtools::widgets::virtual_list) projecting: bool,
    pub(in crate::devtools::widgets::virtual_list) destination: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::devtools::widgets::virtual_list) struct ReorderProjection {
    pub(in crate::devtools::widgets::virtual_list) source: usize,
    pub(in crate::devtools::widgets::virtual_list) destination: Option<usize>,
}

pub(in crate::devtools::widgets::virtual_list) struct ReorderPin {
    active: RefCell<Option<PinnedRow>>,
    index_of: ItemIndexResolver,
    pub(in crate::devtools::widgets::virtual_list) motion_active: StateCell<bool>,
    #[cfg(test)]
    redraw: Rc<Cell<bool>>,
}

impl ReorderPin {
    #[cfg(test)]
    pub(in crate::devtools::widgets::virtual_list) fn new(
        index_of: impl Fn(&ReorderId) -> Option<usize> + 'static,
        #[cfg(test)] redraw: Rc<Cell<bool>>,
    ) -> Self {
        Self {
            active: RefCell::new(None),
            index_of: Rc::new(index_of),
            motion_active: StateCell::new(false),
            redraw,
        }
    }

    #[cfg(test)]
    pub(in crate::devtools::widgets::virtual_list) fn begin(
        &self,
        element: ElementId,
        item: ReorderId,
        index: Option<usize>,
    ) {
        let active = index.map(|index| PinnedRow {
            element,
            item,
            index: Some(index),
            projecting: true,
            destination: None,
        });
        self.motion_active.set(active.is_some());
        *self.active.borrow_mut() = active;
        if self.motion_active.get_val() {
            self.redraw.set(true);
        }
    }

    #[cfg(test)]
    pub(in crate::devtools::widgets::virtual_list) fn set_destination(
        &self,
        destination: Option<usize>,
    ) {
        let mut active = self.active.borrow_mut();
        let Some(row) = active.as_mut() else {
            return;
        };
        if row.destination != destination {
            row.destination = destination;
            self.redraw.set(true);
        }
    }

    #[cfg(test)]
    pub(in crate::devtools::widgets::virtual_list) fn source_index(&self) -> Option<usize> {
        self.active
            .borrow()
            .as_ref()
            .filter(|row| row.projecting)
            .and_then(|row| row.index)
    }

    pub(in crate::devtools::widgets::virtual_list) fn projection(
        row: &PinnedRow,
    ) -> Option<ReorderProjection> {
        row.projecting.then_some(ReorderProjection {
            source: row.index?,
            destination: row.destination,
        })
    }

    pub(in crate::devtools::widgets::virtual_list) fn current(
        &self,
        preview: Option<ElementId>,
        source_changed: bool,
    ) -> Option<PinnedRow> {
        let mut active = self.active.borrow_mut();
        let row = active.as_mut()?;
        if preview != Some(row.element) {
            active.take();
            self.motion_active.set(false);
            return None;
        }
        if source_changed {
            // Keep the physical preview row alive even if its logical item disappeared, but do
            // not let the pool rebind that element to the replacement at its former index.
            let index = (self.index_of)(&row.item);
            // Any external source transaction can invalidate a target's final index even when the
            // dragged source itself stayed in place. Clear the preview until pointer routing
            // resolves a live target again rather than committing stale projected geometry.
            if row.projecting {
                row.destination = None;
            }
            row.index = index;
        }
        Some(row.clone())
    }
}

#[cfg(test)]
pub(in crate::devtools::widgets::virtual_list) fn projected_destination(
    source: usize,
    target: usize,
    placement: ReorderPlacement,
) -> usize {
    ReorderOperation::relative_destination(source, target, placement).unwrap_or(source)
}

pub(in crate::devtools::widgets::virtual_list) fn projected_top(
    index: usize,
    top: f32,
    source: usize,
    source_height: f32,
    destination: Option<usize>,
) -> f32 {
    if index == source {
        return top;
    }
    let rank_without_source = index - usize::from(index > source);
    let top_without_source = top - if index > source { source_height } else { 0.0 };
    top_without_source
        + if destination.is_some_and(|destination| rank_without_source >= destination) {
            source_height
        } else {
            0.0
        }
}

pub(in crate::devtools::widgets::virtual_list) fn projected_placeholder_top(
    extents: &VirtualExtentIndex,
    projection: ReorderProjection,
) -> Option<f32> {
    let destination = projection.destination?;
    let source_height = extents.item(projection.source)?.1;
    if destination <= projection.source {
        extents.offset_of(destination)
    } else if destination + 1 < extents.count() {
        extents
            .offset_of(destination + 1)
            .map(|top| top - source_height)
    } else {
        Some(extents.total() - source_height)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn id(value: &str) -> ReorderId {
        ReorderId::new(value).unwrap()
    }

    #[test]
    fn pinned_identity_tracks_a_source_reorder_until_the_preview_ends() {
        let indices = Rc::new(RefCell::new(HashMap::from([(id("a"), 0), (id("b"), 1)])));
        let pin = ReorderPin::new(
            {
                let indices = Rc::clone(&indices);
                move |item| indices.borrow().get(item).copied()
            },
            Rc::new(Cell::new(false)),
        );
        let element = ElementId::new(7);
        pin.begin(element, id("a"), Some(0));

        assert_eq!(pin.current(Some(element), false).unwrap().index, Some(0));
        indices.borrow_mut().insert(id("a"), 1);
        assert_eq!(pin.current(Some(element), true).unwrap().index, Some(1));
        assert!(pin.current(None, false).is_none());
        assert!(pin.active.borrow().is_none());
    }

    // Regression: deleting the logical source during capture must not leave its old index live.
    // Otherwise the virtual pool rebinds the preview element to the replacement row at that index.
    #[test]
    fn removed_source_stays_detached_until_its_preview_ends() {
        let indices = Rc::new(RefCell::new(HashMap::from([(id("a"), 0)])));
        let pin = ReorderPin::new(
            {
                let indices = Rc::clone(&indices);
                move |item| indices.borrow().get(item).copied()
            },
            Rc::new(Cell::new(false)),
        );
        let element = ElementId::new(7);
        pin.begin(element, id("a"), Some(0));

        indices.borrow_mut().remove(&id("a"));

        assert_eq!(pin.current(Some(element), true).unwrap().index, None);
        assert!(pin.current(Some(element), false).is_some());
        assert!(pin.current(None, false).is_none());
    }

    #[test]
    fn missing_started_index_does_not_leave_projection_motion_enabled() {
        let pin = ReorderPin::new(|_| None, Rc::new(Cell::new(false)));

        pin.begin(ElementId::new(7), id("a"), None);

        assert!(pin.active.borrow().is_none());
        assert!(!pin.motion_active.get_val());
    }

    #[test]
    fn external_source_change_discards_a_potentially_stale_destination() {
        let pin = ReorderPin::new(|_| Some(1), Rc::new(Cell::new(false)));
        let element = ElementId::new(7);
        pin.begin(element, id("a"), Some(1));
        pin.set_destination(Some(3));

        let row = pin.current(Some(element), true).unwrap();

        assert_eq!(row.destination, None);
        assert!(row.projecting);
    }

    #[test]
    fn source_index_uses_the_pinned_drag_state_without_resolving_the_collection() {
        let resolutions = Rc::new(Cell::new(0));
        let pin = ReorderPin::new(
            {
                let resolutions = Rc::clone(&resolutions);
                move |_| {
                    resolutions.set(resolutions.get() + 1);
                    Some(9)
                }
            },
            Rc::new(Cell::new(false)),
        );
        pin.begin(ElementId::new(7), id("a"), Some(3));

        for _ in 0..1_000 {
            assert_eq!(pin.source_index(), Some(3));
        }

        // Regression: pointer-frequency projection used ReorderController::index_of, which scans
        // and validates all 20k DataGrid rows. The resolver is reserved for source mutations.
        assert_eq!(resolutions.get(), 0);
    }

    #[test]
    fn projected_order_extracts_the_source_and_reserves_the_destination() {
        let heights = [10.0, 20.0, 30.0, 40.0];
        let tops = [0.0, 10.0, 30.0, 60.0];
        let projected: Vec<_> = (0..4)
            .map(|index| projected_top(index, tops[index], 1, heights[1], Some(3)))
            .collect();

        assert_eq!(projected, [0.0, 10.0, 10.0, 40.0]);
    }

    #[test]
    fn extracted_order_closes_the_source_gap_before_a_target_exists() {
        assert_eq!(projected_top(0, 0.0, 1, 20.0, None), 0.0);
        assert_eq!(projected_top(2, 30.0, 1, 20.0, None), 10.0);
        assert_eq!(projected_top(3, 60.0, 1, 20.0, None), 40.0);
    }

    #[test]
    fn target_placement_resolves_the_final_index_after_source_removal() {
        assert_eq!(projected_destination(1, 3, ReorderPlacement::After), 3);
        assert_eq!(projected_destination(3, 1, ReorderPlacement::Before), 1);
        assert_eq!(projected_destination(1, 2, ReorderPlacement::Before), 1);
    }

    #[test]
    fn placeholder_geometry_supports_backward_and_end_insertions() {
        let extents = VirtualExtentIndex::new(20.0);
        extents
            .rebuild_precomputed(4, |index| Ok([10.0, 20.0, 30.0, 40.0][index]))
            .unwrap();

        assert_eq!(
            projected_placeholder_top(
                &extents,
                ReorderProjection {
                    source: 3,
                    destination: Some(1),
                },
            ),
            Some(10.0)
        );
        assert_eq!(
            projected_placeholder_top(
                &extents,
                ReorderProjection {
                    source: 1,
                    destination: Some(3),
                },
            ),
            Some(80.0)
        );
        assert_eq!(
            projected_placeholder_top(
                &extents,
                ReorderProjection {
                    source: 1,
                    destination: None,
                },
            ),
            None
        );
    }
}
