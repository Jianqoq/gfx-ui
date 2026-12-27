#[cfg(test)]
use crate::devtools::widgets::geometry::reveal_offset;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gfx_ui::{
    elements::{ScrollControllerX, ScrollControllerY},
    ids::ElementId,
    var::StateCell,
};

use super::anchor::AnchorState;

/// Scroll-anchoring policy for a [`ScrollArea`](super::ScrollArea).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollAnchor {
    /// Preserve the first stable content node crossing each viewport's leading edge.
    #[default]
    Automatic,
    /// Preserve one explicit content descendant while its layout node remains alive.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "The tested anchor resolver supports native element and viewport coordinates."
        )
    )]
    Element(ElementId),
    /// Keep the numerical offset unchanged when content layout changes.
    Disabled,
}

/// Logical window-space bounds of a ScrollArea's effective content viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ScrollViewport {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Cloneable, area-level control surface for deterministic two-axis scrolling.
///
/// Positive offsets and deltas move the viewport right/down. Wheel and Automation semantic input
/// reach the same underlying axis controllers through the ScrollArea viewport handlers.
#[derive(Clone)]
pub struct ScrollAreaController {
    pub(super) horizontal: ScrollControllerX,
    pub(super) vertical: ScrollControllerY,
    pub(super) content_id: ElementId,
    pub(super) viewport: StateCell<Option<ScrollViewport>>,
    pub(super) anchors: Rc<RefCell<AnchorState>>,
    pub(super) redraw_signal: Rc<Cell<bool>>,
    pending_vertical_offset: Rc<Cell<Option<f32>>>,
}

impl ScrollAreaController {
    pub(super) fn new(
        horizontal: ScrollControllerX,
        vertical: ScrollControllerY,
        content_id: ElementId,
        anchors: Rc<RefCell<AnchorState>>,
        redraw_signal: Rc<Cell<bool>>,
    ) -> Self {
        Self {
            horizontal,
            vertical,
            content_id,
            viewport: StateCell::new(None),
            anchors,
            redraw_signal,
            pending_vertical_offset: Rc::new(Cell::new(None)),
        }
    }

    /// Virtual content resolves its anchor before layout; the owner applies it after refreshing
    /// scroll bounds and before deriving the child scene origin.
    pub(crate) fn request_layout_vertical_offset(&self, offset: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            offset.is_finite(),
            "ScrollArea offset must be finite, got {offset}"
        );
        self.pending_vertical_offset.set(Some(offset));
        Ok(())
    }

    pub(super) fn commit_layout_offset(&self) -> anyhow::Result<()> {
        if let Some(offset) = self.pending_vertical_offset.get() {
            self.vertical.set_offset(offset)?;
            self.pending_vertical_offset.set(None);
        }
        Ok(())
    }

    pub fn offset(&self) -> (f32, f32) {
        (self.horizontal.offset(), self.vertical.offset())
    }

    pub fn vertical_controller(&self) -> ScrollControllerY {
        self.vertical.clone()
    }

    #[cfg(test)]
    pub fn max_offset(&self) -> (f32, f32) {
        (self.horizontal.max_offset(), self.vertical.max_offset())
    }

    /// Current committed viewport, or `None` before its first layout. A zero-size viewport is
    /// published as `Some` and must not be replaced with an earlier or estimated positive size.
    pub fn viewport(&self) -> Option<ScrollViewport> {
        self.viewport.get_val()
    }

    pub(crate) fn owns_content(&self, content: ElementId) -> bool {
        self.content_id == content
    }

    pub fn scroll_to(&self, x: f32, y: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            x.is_finite() && y.is_finite(),
            "ScrollArea offsets must be finite, got ({x}, {y})"
        );
        self.pending_vertical_offset.set(None);
        self.horizontal.set_offset(x)?;
        self.vertical.set_offset(y)?;
        Ok(())
    }

    /// Move right/down by positive deltas and return the actual clamped movement.
    #[cfg(test)]
    pub fn scroll_by(&self, delta_x: f32, delta_y: f32) -> anyhow::Result<(f32, f32)> {
        anyhow::ensure!(
            delta_x.is_finite() && delta_y.is_finite(),
            "ScrollArea deltas must be finite, got ({delta_x}, {delta_y})"
        );
        self.pending_vertical_offset.set(None);
        Ok((
            self.horizontal.scroll_by(delta_x)?,
            self.vertical.scroll_by(delta_y)?,
        ))
    }

    pub fn set_anchor(&self, anchor: ScrollAnchor) {
        let mut anchors = self.anchors.borrow_mut();
        if anchors.mode() != anchor {
            anchors.set_mode(anchor);
            // The ScrollArea captures the last committed layout at the start of this frame, before
            // a coalesced content relayout can replace the geometry the new policy must preserve.
            self.redraw_signal.set(true);
        }
    }

    #[cfg(test)]
    fn apply_reveal(&self, x: Option<f64>, y: Option<f64>) -> anyhow::Result<bool> {
        let maximum = self.max_offset();
        let mut changed = false;
        if let Some(x) = x {
            changed |= self
                .horizontal
                .set_offset(x.clamp(0.0, f64::from(maximum.0)) as f32)?;
        }
        if let Some(y) = y {
            self.pending_vertical_offset.set(None);
            changed |= self
                .vertical
                .set_offset(y.clamp(0.0, f64::from(maximum.1)) as f32)?;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::reveal_offset;

    #[test]
    fn an_unneeded_reveal_preserves_pending_layout_scroll_and_other_axis_state() {
        use gfx_ui::{build::Widget, elements::Empty};
        gfx_ui::testing::with_build_context(|ctx| {
            let mut area =
                crate::devtools::widgets::scroll_area::ScrollArea::<Empty>::build(ctx).unwrap();
            area.horizontal
                .set_metrics((100.0, 100.0), (400.0, 400.0), None)
                .unwrap();
            area.vertical
                .set_metrics((100.0, 100.0), (400.0, 400.0), None)
                .unwrap();
            let controller = area.controller();
            controller.request_layout_vertical_offset(75.0).unwrap();
            assert!(!controller.apply_reveal(None, None).unwrap());
            assert!(controller.apply_reveal(Some(40.0), None).unwrap());
            controller.commit_layout_offset().unwrap();
            assert_eq!(controller.offset(), (40.0, 75.0));
        });
    }

    #[test]
    fn two_axis_commands_reject_the_entire_invalid_request_before_moving() {
        use gfx_ui::{build::Widget, elements::Empty};
        gfx_ui::testing::with_build_context(|ctx| {
            let mut area =
                crate::devtools::widgets::scroll_area::ScrollArea::<Empty>::build(ctx).unwrap();
            area.horizontal
                .set_metrics((100.0, 100.0), (400.0, 400.0), None)
                .unwrap();
            area.vertical
                .set_metrics((100.0, 100.0), (400.0, 400.0), None)
                .unwrap();
            let controller = area.controller();
            controller.scroll_to(30.0, 40.0).unwrap();
            for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert!(controller.scroll_to(90.0, invalid).is_err());
                assert!(controller.scroll_by(10.0, invalid).is_err());
                assert!(controller.scroll_to(invalid, 90.0).is_err());
                assert!(controller.scroll_by(invalid, 10.0).is_err());
                assert_eq!(controller.offset(), (30.0, 40.0));
            }
        });
    }

    #[test]
    fn ensure_visible_uses_the_minimum_offset_change() {
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 10.0, 20.0).unwrap(),
            Some(90.0)
        );
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 90.0, 30.0).unwrap(),
            Some(120.0)
        );
        assert_eq!(reveal_offset(100.0, 20.0, 80.0, 30.0, 20.0).unwrap(), None);
    }

    #[test]
    fn a_target_covering_the_viewport_does_not_jump_between_edges() {
        assert_eq!(reveal_offset(100.0, 20.0, 80.0, 0.0, 140.0).unwrap(), None);
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, 90.0, 140.0).unwrap(),
            Some(170.0)
        );
        assert_eq!(
            reveal_offset(100.0, 20.0, 80.0, -80.0, 120.0).unwrap(),
            Some(40.0)
        );
    }

    #[test]
    fn invalid_bounds_are_errors_and_finite_global_edges_do_not_overflow() {
        assert!(reveal_offset(42.0, 0.0, 100.0, f32::NAN, 20.0).is_err());
        assert!(reveal_offset(42.0, 0.0, -1.0, 0.0, 20.0).is_err());
        assert_eq!(reveal_offset(42.0, 0.0, 0.0, 200.0, 20.0).unwrap(), None);
        let offset = reveal_offset(42.0, f32::MAX, f32::MAX, 0.0, 20.0)
            .unwrap()
            .unwrap();
        assert!(offset.is_finite() && offset < 0.0);
    }
}
