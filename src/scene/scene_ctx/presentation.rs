//! Capture the same element boxes and transforms consumed by native presentation.
use super::SceneCtx;
use crate::{
    elements::{ElementGeometry, base::ElementBase, geometry_reader::geometry_from_base},
    ids::ElementId,
    utils::transform::try_inverse,
};
use peniko::kurbo::{Affine, Rect, Vec2};
use rustc_hash::FxHashMap;
use std::cell::RefCell;

type Entries = FxHashMap<ElementId, ElementGeometry>;

/// Opt-in geometry from the last successful scene traversal of a requested physical subtree.
#[derive(Default)]
pub struct PresentationFrame {
    entries: RefCell<Entries>,
}

impl PresentationFrame {
    /// Border and padding boxes with their exact pre-clipping presentation matrix.
    pub fn geometry(&self, id: ElementId) -> Option<ElementGeometry> {
        self.entries.borrow().get(&id).copied()
    }

    /// Project the element's border box into another captured element's local coordinate space.
    pub fn border_bounds_in(&self, id: ElementId, reference: ElementId) -> Option<Rect> {
        self.projected_border_bounds_in(id, reference, Vec2::ZERO)
    }

    pub(crate) fn projected_border_bounds_in(
        &self,
        id: ElementId,
        reference: ElementId,
        window_displacement: Vec2,
    ) -> Option<Rect> {
        let entries = self.entries.borrow();
        let element = entries.get(&id)?;
        let inverse = try_inverse(entries.get(&reference)?.transform)?;
        let transform = Affine::translate(window_displacement) * element.transform;
        let bounds = (inverse * transform).transform_rect_bbox(element.border_box);
        [bounds.x0, bounds.x1, bounds.y0, bounds.y1]
            .iter()
            .all(|value| value.is_finite())
            .then_some(bounds)
    }

    pub(crate) fn vector_to_window(&self, reference: ElementId, local: Vec2) -> Option<Vec2> {
        let [a, b, c, d, ..] = self.geometry(reference)?.transform.as_coeffs();
        let delta = Vec2::new(a * local.x + c * local.y, b * local.x + d * local.y);
        (delta.x.is_finite() && delta.y.is_finite()).then_some(delta)
    }
}

impl SceneCtx<'_> {
    /// Record geometry during the ordinary scene traversal of this root and its children.
    ///
    /// The capture includes offscreen boxes before clipping. An independent window layout
    /// root needs its own capture. Nested captures in the same domain are also visible to the
    /// enclosing traversal. On error the output is empty. Reusing the frame retains capacity.
    pub fn capture_presentation<T>(
        &mut self,
        root: ElementId,
        frame: &mut PresentationFrame,
        run: impl FnOnce(&mut SceneCtx<'_>) -> crate::errors::Result<T>,
    ) -> crate::errors::Result<T> {
        frame.entries.get_mut().clear();
        let mut child = self.layout_child_ctx(root, self.parent_pos);
        let outer = child.presentation_capture;
        child.presentation_capture = Some(&frame.entries);
        match run(&mut child) {
            Ok(value) => {
                if let Some(outer) = outer {
                    outer.borrow_mut().extend(
                        frame
                            .entries
                            .borrow()
                            .iter()
                            .map(|(&id, &value)| (id, value)),
                    );
                }
                Ok(value)
            }
            Err(error) => {
                frame.entries.borrow_mut().clear();
                Err(error)
            }
        }
    }

    pub(crate) fn record_presentation(&self, id: ElementId, base: &ElementBase) {
        let Some(capture) = self.presentation_capture else {
            return;
        };
        let Ok(layout) = self.tree.layout(id) else {
            return;
        };
        if let Some(geometry) = geometry_from_base(base, layout.border) {
            capture.borrow_mut().insert(id, geometry);
        }
    }
}
