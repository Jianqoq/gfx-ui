use std::rc::Rc;

use anyhow::Result;

use crate::{
    build::Widget, ids::ElementId, input::CursorIcon,
    interaction::edge_auto_scroll::EdgeScrollAxis, var::StateCell,
};

use super::{AcceptCallback, DragCallback, DragPreview};

/// A phase in a typed drag-and-drop transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DragDropPhase {
    Started,
    /// Pointer moved while the source owns capture. Delivered to the source.
    Moved,
    Entered,
    Over,
    Left,
    Dropped,
    Cancelled,
    Failed,
}

/// Event delivered by [`super::DragDropContext`].
#[derive(Debug, PartialEq)]
pub struct DragDropEvent<T> {
    pub phase: DragDropPhase,
    /// Shared transaction payload. Cloning an event never clones the application data itself.
    pub payload: Rc<T>,
    pub source: ElementId,
    pub target: Option<ElementId>,
    /// Pointer position in window coordinates.
    pub position: (f32, f32),
    /// Pointer offset from the source's layout origin when dragging started.
    ///
    /// Drop consumers subtract this from target-local pointer coordinates when the committed
    /// object should retain the same visual origin as its pointer-following preview.
    pub grab_offset: Option<(f32, f32)>,
    /// Pointer position relative to `target`, when a target exists and is laid out.
    pub local_position: Option<(f32, f32)>,
    /// Current target size, when a target exists and is laid out.
    pub target_size: Option<(f32, f32)>,
}

impl<T> Clone for DragDropEvent<T> {
    fn clone(&self) -> Self {
        Self {
            phase: self.phase,
            payload: self.payload.clone(),
            source: self.source,
            target: self.target,
            position: self.position,
            grab_offset: self.grab_offset,
            local_position: self.local_position,
            target_size: self.target_size,
        }
    }
}

/// Typed payload factory and source-side lifecycle observer.
pub struct DragSource<T> {
    pub(super) payload: Rc<dyn Fn() -> Result<Option<T>>>,
    pub(super) callback: Option<DragCallback<T>>,
    pub(super) cursor: CursorIcon,
    pub(super) preview: DragPreview,
}

impl<T> DragSource<T> {
    /// Create a source that always starts a transaction with the returned payload.
    pub fn new(payload: impl Fn() -> T + 'static) -> Self {
        Self::try_new(move || Ok(Some(payload())))
    }

    /// Create a source that may decline or fail to begin a transaction.
    pub fn try_new(payload: impl Fn() -> Result<Option<T>> + 'static) -> Self {
        Self {
            payload: Rc::new(payload),
            callback: None,
            cursor: CursorIcon::Grabbing,
            preview: DragPreview::default(),
        }
    }

    pub fn on_event(
        mut self,
        callback: impl Fn(&DragDropEvent<T>) -> Result<()> + 'static,
    ) -> Self {
        self.callback = Some(Rc::new(callback));
        self
    }

    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = cursor;
        self
    }

    /// Move the attached source as the transaction's pointer-following presentation.
    pub fn preview(mut self, preview: DragPreview) -> Self {
        self.preview = preview;
        self
    }
}

/// Axes along which edge auto-scroll may operate.
pub type DragAxis = EdgeScrollAxis;

/// Continuous edge auto-scroll owned by a drop target.
///
/// The callback receives a pixel delta on every animation frame while the pointer remains inside
/// an edge zone. Capture a scroll controller in the callback and apply the delta through its
/// normal `scroll_by` path.
#[derive(Clone)]
pub struct DragAutoScroll {
    pub(super) options: crate::interaction::edge_auto_scroll::EdgeAutoScrollOptions,
    pub(super) scroll_by: Rc<dyn Fn(f32, f32) -> anyhow::Result<()>>,
}

impl DragAutoScroll {
    pub fn new(scroll_by: impl Fn(f32, f32) -> anyhow::Result<()> + 'static) -> Self {
        Self {
            options: crate::interaction::edge_auto_scroll::EdgeAutoScrollOptions::default(),
            scroll_by: Rc::new(scroll_by),
        }
    }

    pub fn axis(mut self, axis: DragAxis) -> Self {
        self.options = self.options.axis(axis);
        self
    }

    /// Set a finite positive edge zone before attaching any target.
    ///
    /// # Errors
    /// Rejects nonfinite or nonpositive extent.
    pub fn edge_extent(mut self, pixels: f32) -> anyhow::Result<Self> {
        self.options = self.options.edge_extent(pixels)?;
        Ok(self)
    }

    /// Set a finite nonnegative speed; zero disables motion.
    ///
    /// # Errors
    /// Rejects nonfinite or negative speed.
    pub fn max_speed(mut self, pixels_per_second: f32) -> anyhow::Result<Self> {
        self.options = self.options.max_speed(pixels_per_second)?;
        Ok(self)
    }

    /// Measure edge proximity against this scroll viewport rather than the individual drop target.
    pub fn area(mut self, area: &impl Widget) -> Self {
        self.options = self.options.area(area);
        self
    }
}

/// Target acceptance, feedback, and drop behavior.
pub struct DropTarget<T> {
    pub(super) accepts: AcceptCallback<T>,
    pub(super) callback: Option<DragCallback<T>>,
    pub(super) active: Option<StateCell<bool>>,
    pub(super) priority: i32,
    pub(super) allow_self: bool,
    pub(super) auto_scroll: Option<DragAutoScroll>,
}

impl<T> Default for DropTarget<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> DropTarget<T> {
    pub fn new() -> Self {
        Self {
            accepts: Rc::new(|_, _| true),
            callback: None,
            active: None,
            priority: 0,
            allow_self: false,
            auto_scroll: None,
        }
    }

    pub fn accepts(mut self, accepts: impl Fn(&T, ElementId) -> bool + 'static) -> Self {
        self.accepts = Rc::new(accepts);
        self
    }

    pub fn on_event(
        mut self,
        callback: impl Fn(&DragDropEvent<T>) -> Result<()> + 'static,
    ) -> Self {
        self.callback = Some(Rc::new(callback));
        self
    }

    /// Bind a state used by the target's hover/drop affordance.
    pub fn active(mut self, active: &StateCell<bool>) -> Self {
        self.active = Some(active.clone());
        self
    }

    /// Prefer this target over overlapping lower-priority targets.
    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub fn allow_self(mut self, allow: bool) -> Self {
        self.allow_self = allow;
        self
    }

    pub fn auto_scroll(mut self, auto_scroll: DragAutoScroll) -> Self {
        self.auto_scroll = Some(auto_scroll);
        self
    }
}
