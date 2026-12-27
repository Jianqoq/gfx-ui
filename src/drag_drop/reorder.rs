use std::{fmt, rc::Rc};

use anyhow::{Result, bail, ensure};
use rustc_hash::FxHashSet;

use crate::{
    drag_drop::{DragDropPhase, DragSource, DropTarget},
    var::ListModel,
};

type ReorderCallback<T> = Rc<dyn Fn(&T, &T, ReorderPlacement) -> Result<bool>>;

/// Stable application identity carried by a reorder drag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReorderId(Rc<str>);

impl ReorderId {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        ensure!(!value.trim().is_empty(), "reorder id cannot be empty");
        Ok(Self(Rc::from(value)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReorderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Placement of a dragged item relative to a target item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReorderPlacement {
    Before,
    After,
}

/// One resolved move in a one-dimensional order model.
///
/// The destination is the final index after removing the source. Keeping this index adjustment in
/// one type prevents list, grid-row, and grid-column adapters from developing subtly different
/// forward-move behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReorderOperation {
    source: usize,
    destination: usize,
}

impl ReorderOperation {
    /// Resolve the final insertion index even when that insertion leaves the order unchanged.
    ///
    /// Reorder previews need this value for adjacent no-op targets: the placeholder remains useful
    /// pointer feedback even though committing it does not mutate the collection.
    pub fn relative_destination(
        source: usize,
        target: usize,
        placement: ReorderPlacement,
    ) -> Option<usize> {
        if source == target {
            return None;
        }
        target
            .checked_add(usize::from(placement == ReorderPlacement::After))
            .map(|destination| destination - usize::from(source < destination))
    }

    /// Resolve a source/target/placement triple into a final move, or `None` for a no-op.
    pub fn relative(source: usize, target: usize, placement: ReorderPlacement) -> Option<Self> {
        let destination = Self::relative_destination(source, target, placement)?;
        (destination != source).then_some(Self {
            source,
            destination,
        })
    }

    pub const fn source(self) -> usize {
        self.source
    }

    pub const fn destination(self) -> usize {
        self.destination
    }

    /// Apply the operation without cloning the moved item.
    pub fn apply<T>(self, items: &mut Vec<T>) -> Result<bool> {
        ensure!(
            self.source < items.len(),
            "reorder source index {} is out of bounds",
            self.source
        );
        ensure!(
            self.destination < items.len(),
            "reorder destination index {} is out of bounds",
            self.destination
        );
        if self.source == self.destination {
            return Ok(false);
        }
        let item = items.remove(self.source);
        items.insert(self.destination, item);
        Ok(true)
    }
}

/// One-dimensional order axis used to resolve a target midpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReorderAxis {
    Horizontal,
    Vertical,
}

impl ReorderAxis {
    /// Resolve whether a pointer lies before or after a target's midpoint on this axis.
    pub fn placement(
        self,
        position: Option<(f32, f32)>,
        size: Option<(f32, f32)>,
    ) -> ReorderPlacement {
        let (position, size) = match (position, size) {
            (Some(position), Some(size)) => (position, size),
            _ => return ReorderPlacement::After,
        };
        let before = match self {
            Self::Horizontal => position.0 < size.0 * 0.5,
            Self::Vertical => position.1 < size.1 * 0.5,
        };
        if before {
            ReorderPlacement::Before
        } else {
            ReorderPlacement::After
        }
    }
}

/// Drag/drop bindings for any stable-ID one-dimensional order model.
///
/// [`ReorderController`] uses this adapter for `State<Vec<T>>` and `KeyedList<K, T>`; components with a specialized
/// storage model, such as a virtualized DataGrid column window, can use the same source, target,
/// midpoint, and commit semantics without mirroring the event plumbing.
pub struct ReorderInteraction<T> {
    move_relative: ReorderCallback<T>,
}

impl<T> Clone for ReorderInteraction<T> {
    fn clone(&self) -> Self {
        Self {
            move_relative: Rc::clone(&self.move_relative),
        }
    }
}

impl<T: PartialEq + 'static> ReorderInteraction<T> {
    pub fn new(move_relative: impl Fn(&T, &T, ReorderPlacement) -> Result<bool> + 'static) -> Self {
        Self {
            move_relative: Rc::new(move_relative),
        }
    }

    pub fn source(&self, id: T) -> DragSource<T>
    where
        T: Clone,
    {
        DragSource::new(move || id.clone())
    }

    pub fn source_by(&self, resolve: impl Fn() -> Option<T> + 'static) -> DragSource<T> {
        DragSource::try_new(move || Ok(resolve()))
    }

    pub fn target(&self, id: T, axis: ReorderAxis) -> DropTarget<T>
    where
        T: Clone,
    {
        self.target_by(move || Some(id.clone()), axis)
    }

    pub fn target_by(
        &self,
        resolve: impl Fn() -> Option<T> + 'static,
        axis: ReorderAxis,
    ) -> DropTarget<T> {
        self.target_by_with_feedback(resolve, axis, |_, _, _, _| Ok(()))
    }

    /// Build a dynamic target and observe its resolved placement before a drop is committed.
    ///
    /// Projection adapters use this to update presentation from the same target identity and
    /// midpoint decision that the authoritative commit will consume.
    pub fn target_by_with_feedback(
        &self,
        resolve: impl Fn() -> Option<T> + 'static,
        axis: ReorderAxis,
        feedback: impl Fn(DragDropPhase, &T, &T, ReorderPlacement) -> Result<()> + 'static,
    ) -> DropTarget<T> {
        let resolve = Rc::new(resolve);
        let acceptance = Rc::clone(&resolve);
        let move_relative = Rc::clone(&self.move_relative);
        DropTarget::new()
            .accepts(move |source, _| acceptance().is_some_and(|target| source != &target))
            .on_event(move |event| {
                let Some(target) = resolve() else {
                    ensure!(
                        event.phase != DragDropPhase::Dropped,
                        "reorder target is no longer bound"
                    );
                    return Ok(());
                };
                let placement = axis.placement(event.local_position, event.target_size);
                feedback(event.phase, &event.payload, &target, placement)?;
                if event.phase == DragDropPhase::Dropped {
                    move_relative(&event.payload, &target, placement)?;
                }
                Ok(())
            })
    }
}

/// Collection-backed reorder semantics shared by pointer input, automation, and programmatic actions.
pub struct ReorderController<T> {
    items: ListModel<T>,
    id_of: Rc<dyn Fn(&T) -> ReorderId>,
    on_moved: Option<Rc<dyn Fn(usize, usize)>>,
}

impl<T> Clone for ReorderController<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            id_of: Rc::clone(&self.id_of),
            on_moved: self.on_moved.clone(),
        }
    }
}

impl<T: 'static> ReorderController<T> {
    pub fn new(
        items: impl Into<ListModel<T>>,
        id_of: impl Fn(&T) -> ReorderId + 'static,
    ) -> Result<Self> {
        let controller = Self {
            items: items.into(),
            id_of: Rc::new(id_of),
            on_moved: None,
        };
        controller.validate_unique()?;
        Ok(controller)
    }

    pub fn items(&self) -> &ListModel<T> {
        &self.items
    }

    /// Observe successful moves as `(previous_index, current_index)`.
    pub fn on_moved(mut self, callback: impl Fn(usize, usize) + 'static) -> Self {
        self.on_moved = Some(Rc::new(callback));
        self
    }

    pub fn move_before(&self, source: &ReorderId, target: &ReorderId) -> Result<bool> {
        self.move_relative(source, target, ReorderPlacement::Before)
    }

    pub fn move_after(&self, source: &ReorderId, target: &ReorderId) -> Result<bool> {
        self.move_relative(source, target, ReorderPlacement::After)
    }

    pub fn move_to_index(&self, source: &ReorderId, index: usize) -> Result<bool> {
        let items = self.items.get_ref();
        ensure!(
            index < items.len(),
            "reorder index {index} is out of bounds"
        );
        let (source_index, _) = self.validate_and_find(&items, source, None)?;
        drop(items);
        Ok(self.move_known_index(source_index, index))
    }

    pub fn move_by(&self, source: &ReorderId, offset: isize) -> Result<bool> {
        let items = self.items.get_ref();
        let (source_index, _) = self.validate_and_find(&items, source, None)?;
        let target = source_index
            .saturating_add_signed(offset)
            .min(items.len().saturating_sub(1));
        drop(items);
        Ok(self.move_known_index(source_index, target))
    }

    pub fn move_to_start(&self, source: &ReorderId) -> Result<bool> {
        self.move_to_index(source, 0)
    }

    pub fn move_to_end(&self, source: &ReorderId) -> Result<bool> {
        let len = self.items.get_ref().len();
        ensure!(len > 0, "cannot reorder an empty collection");
        self.move_to_index(source, len - 1)
    }

    pub fn source(&self, id: ReorderId) -> DragSource<ReorderId> {
        DragSource::new(move || id.clone())
    }

    /// Build a source whose stable item identity is resolved when a drag actually starts.
    ///
    /// This is the pooled-widget path: a virtual row keeps the same element while its logical
    /// item changes as the viewport scrolls.
    pub fn source_by(
        &self,
        resolve: impl Fn() -> Option<ReorderId> + 'static,
    ) -> DragSource<ReorderId> {
        DragSource::try_new(move || Ok(resolve()))
    }

    /// Build a midpoint-based target suitable for vertical or horizontal lists.
    pub fn target(&self, id: ReorderId, axis: ReorderAxis) -> DropTarget<ReorderId> {
        self.interaction().target(id, axis)
    }

    /// Build a target whose identity is read at event time for a recycled virtual row.
    pub fn target_by(
        &self,
        resolve: impl Fn() -> Option<ReorderId> + 'static,
        axis: ReorderAxis,
    ) -> DropTarget<ReorderId> {
        self.interaction().target_by(resolve, axis)
    }

    /// Resolve the stable ID currently stored at a logical index.
    pub fn id_at(&self, index: usize) -> Option<ReorderId> {
        self.items.get_ref().get(index).map(self.id_of.as_ref())
    }

    /// Resolve the current source index of a stable ID and validate collection identity.
    pub fn index_of(&self, id: &ReorderId) -> Result<usize> {
        let items = self.items.get_ref();
        self.validate_and_find(&items, id, None)
            .map(|(index, _)| index)
    }

    fn move_relative(
        &self,
        source: &ReorderId,
        target: &ReorderId,
        placement: ReorderPlacement,
    ) -> Result<bool> {
        if source == target {
            return Ok(false);
        }
        let items = self.items.get_ref();
        let (source_index, target_index) = self.validate_and_find(&items, source, Some(target))?;
        let target_index = target_index.expect("requested target is validated");
        let Some(operation) = ReorderOperation::relative(source_index, target_index, placement)
        else {
            return Ok(false);
        };
        drop(items);
        Ok(self.move_known_index(operation.source(), operation.destination()))
    }

    fn move_known_index(&self, source: usize, target: usize) -> bool {
        if source == target {
            return false;
        }
        self.items
            .move_item(source, target)
            .expect("controller validated the reorder operation");
        if let Some(callback) = &self.on_moved {
            callback(source, target);
        }
        true
    }

    fn interaction(&self) -> ReorderInteraction<ReorderId> {
        let controller = self.clone();
        ReorderInteraction::new(move |source, target, placement| {
            controller.move_relative(source, target, placement)
        })
    }

    fn validate_and_find(
        &self,
        items: &[T],
        source: &ReorderId,
        target: Option<&ReorderId>,
    ) -> Result<(usize, Option<usize>)> {
        let mut ids = FxHashSet::default();
        let mut source_index = None;
        let mut target_index = None;
        for (index, item) in items.iter().enumerate() {
            let id = (self.id_of)(item);
            if ids.contains(&id) {
                bail!("duplicate reorder id `{id}`");
            }
            if id == *source {
                source_index = Some(index);
            }
            if target == Some(&id) {
                target_index = Some(index);
            }
            ids.insert(id);
        }
        let source_index =
            source_index.ok_or_else(|| anyhow::anyhow!("reorder id `{source}` is not present"))?;
        if let Some(target) = target {
            ensure!(
                target_index.is_some(),
                "reorder id `{target}` is not present"
            );
        }
        Ok((source_index, target_index))
    }

    fn validate_unique(&self) -> Result<()> {
        let items = self.items.get_ref();
        self.validate_items_unique(&items)
    }

    fn validate_items_unique(&self, items: &[T]) -> Result<()> {
        let mut ids = FxHashSet::default();
        for item in items.iter() {
            let id = (self.id_of)(item);
            if ids.contains(&id) {
                bail!("duplicate reorder id `{id}`");
            }
            ids.insert(id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::var::State;
    use crate::{drag_drop::DragDropEvent, ids::ElementId};

    fn id(value: &str) -> ReorderId {
        ReorderId::new(value).unwrap()
    }

    fn controller(values: &[&str]) -> ReorderController<String> {
        let items = State::new(values.iter().map(|value| value.to_string()).collect());
        ReorderController::new(&items, |value| id(value)).unwrap()
    }

    fn values(controller: &ReorderController<String>) -> Vec<String> {
        controller.items().get_ref().clone()
    }

    #[test]
    fn resolved_operations_are_shared_by_forward_backward_and_noop_moves() {
        assert_eq!(
            ReorderOperation::relative_destination(1, 2, ReorderPlacement::Before),
            Some(1)
        );
        assert_eq!(
            ReorderOperation::relative(0, 2, ReorderPlacement::After),
            Some(ReorderOperation {
                source: 0,
                destination: 2,
            })
        );
        assert_eq!(
            ReorderOperation::relative(3, 1, ReorderPlacement::Before),
            Some(ReorderOperation {
                source: 3,
                destination: 1,
            })
        );
        assert_eq!(
            ReorderOperation::relative(1, 2, ReorderPlacement::Before),
            None
        );
        assert_eq!(
            ReorderOperation::relative(1, 1, ReorderPlacement::After),
            None
        );
    }

    #[test]
    fn resolved_operation_moves_non_clone_values_once() {
        struct NonClone(&'static str);
        let mut values = vec![NonClone("a"), NonClone("b"), NonClone("c")];

        ReorderOperation::relative(0, 2, ReorderPlacement::After)
            .unwrap()
            .apply(&mut values)
            .unwrap();

        assert_eq!(
            values.iter().map(|value| value.0).collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
    }

    #[test]
    fn callback_backed_interaction_uses_dynamic_target_and_axis_midpoint() {
        let moves = Rc::new(std::cell::RefCell::new(Vec::new()));
        let interaction = ReorderInteraction::new({
            let moves = Rc::clone(&moves);
            move |source, target, placement| {
                moves.borrow_mut().push((*source, *target, placement));
                Ok(true)
            }
        });
        let current_target = Rc::new(std::cell::Cell::new(Some(2usize)));
        let target = interaction.target_by(
            {
                let current_target = Rc::clone(&current_target);
                move || current_target.get()
            },
            ReorderAxis::Horizontal,
        );
        assert!((target.accepts)(&1, ElementId::new(8)));
        current_target.set(Some(1));
        assert!(!(target.accepts)(&1, ElementId::new(8)));
        current_target.set(Some(3));

        (target.callback.unwrap())(&DragDropEvent {
            phase: DragDropPhase::Dropped,
            payload: Rc::new(1),
            source: ElementId::new(7),
            target: Some(ElementId::new(8)),
            position: (90.0, 10.0),
            grab_offset: Some((10.0, 5.0)),
            local_position: Some((90.0, 10.0)),
            target_size: Some((100.0, 40.0)),
        })
        .unwrap();

        assert_eq!(*moves.borrow(), [(1, 3, ReorderPlacement::After)]);
    }

    #[test]
    fn moves_forward_and_backward_without_index_drift() {
        let controller = controller(&["a", "b", "c", "d"]);
        assert!(controller.move_after(&id("a"), &id("c")).unwrap());
        assert_eq!(values(&controller), ["b", "c", "a", "d"]);
        assert!(controller.move_before(&id("d"), &id("b")).unwrap());
        assert_eq!(values(&controller), ["d", "b", "c", "a"]);
    }

    #[test]
    fn adjacent_noop_does_not_notify_or_replace_state() {
        let controller = controller(&["a", "b", "c"]);
        assert!(!controller.move_before(&id("b"), &id("c")).unwrap());
        assert_eq!(values(&controller), ["a", "b", "c"]);
    }

    #[test]
    fn validates_ids_and_bounds() {
        assert!(ReorderId::new("  ").is_err());
        let duplicate = State::new(vec!["a".to_string(), "a".to_string()]);
        assert!(ReorderController::new(&duplicate, |value| id(value)).is_err());
        let controller = controller(&["a", "b"]);
        assert!(controller.move_to_index(&id("a"), 2).is_err());
        assert!(controller.move_before(&id("missing"), &id("a")).is_err());
        assert_eq!(controller.index_of(&id("b")).unwrap(), 1);
    }

    #[test]
    fn stable_id_clones_share_their_string_storage() {
        let original = id("portfolio/orders/12345");
        let clone = original.clone();

        assert!(Rc::ptr_eq(&original.0, &clone.0));
    }

    #[test]
    fn rejects_duplicates_introduced_after_controller_creation() {
        let items = State::new(vec!["a".to_string(), "b".to_string()]);
        let controller = ReorderController::new(&items, |item| id(item)).unwrap();
        items.set(vec!["a".to_string(), "a".to_string()]);

        assert!(controller.move_to_end(&id("a")).is_err());
    }

    #[test]
    fn placement_uses_the_selected_axis_midpoint() {
        assert_eq!(
            ReorderAxis::Horizontal.placement(Some((10.0, 90.0)), Some((100.0, 100.0))),
            ReorderPlacement::Before
        );
        assert_eq!(
            ReorderAxis::Vertical.placement(Some((10.0, 90.0)), Some((100.0, 100.0))),
            ReorderPlacement::After
        );
    }

    #[test]
    fn dynamic_source_reads_identity_when_each_drag_starts() {
        let controller = controller(&["a", "b"]);
        let current = Rc::new(std::cell::RefCell::new(Some(id("a"))));
        let source = controller.source_by({
            let current = Rc::clone(&current);
            move || current.borrow().clone()
        });

        assert_eq!((source.payload)().unwrap(), Some(id("a")));
        *current.borrow_mut() = Some(id("b"));
        assert_eq!((source.payload)().unwrap(), Some(id("b")));
        *current.borrow_mut() = None;
        assert_eq!((source.payload)().unwrap(), None);
    }

    #[test]
    fn moving_an_item_does_not_require_cloning_application_data() {
        struct NonClone(&'static str);

        let items = State::new(vec![NonClone("a"), NonClone("b"), NonClone("c")]);
        let controller = ReorderController::new(&items, |item| id(item.0)).unwrap();

        assert!(controller.move_to_end(&id("a")).unwrap());
        assert_eq!(
            items
                .get_ref()
                .iter()
                .map(|item| item.0)
                .collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
    }

    #[test]
    fn successful_moves_report_the_final_indices_once() {
        let moves = Rc::new(std::cell::RefCell::new(Vec::new()));
        let controller = controller(&["a", "b", "c", "d"]).on_moved({
            let moves = Rc::clone(&moves);
            move |from, to| moves.borrow_mut().push((from, to))
        });

        assert!(controller.move_after(&id("a"), &id("c")).unwrap());
        assert!(!controller.move_before(&id("a"), &id("d")).unwrap());
        assert_eq!(*moves.borrow(), [(0, 2)]);
    }
}
