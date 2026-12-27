use std::{cell::Cell, rc::Rc};

use gfx_ui::{elements::ScrollControllerY, ids::ElementId};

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

/// A virtual tree and its viewport share the same scrollbar and committed geometry.
#[derive(Clone)]
pub struct ScrollAreaController(Rc<ScrollState>);

struct ScrollState {
    vertical: ScrollControllerY,
    content_id: ElementId,
    viewport: Cell<Option<ScrollViewport>>,
    virtual_rows: Cell<bool>,
    pending_offset: Cell<Option<f32>>,
}

impl ScrollAreaController {
    pub(super) fn new(vertical: ScrollControllerY, content_id: ElementId) -> Self {
        Self(Rc::new(ScrollState {
            vertical,
            content_id,
            viewport: Cell::new(None),
            virtual_rows: Cell::new(false),
            pending_offset: Cell::new(None),
        }))
    }

    pub fn offset(&self) -> f32 {
        self.0.vertical.offset()
    }

    pub fn vertical_controller(&self) -> ScrollControllerY {
        self.0.vertical.clone()
    }

    /// A zero-sized viewport is a real measurement. None means layout has not run yet.
    pub fn viewport(&self) -> Option<ScrollViewport> {
        self.0.viewport.get()
    }

    pub(super) fn publish_viewport(&self, viewport: ScrollViewport) {
        self.0.viewport.set(Some(viewport));
    }

    pub(crate) fn attach_virtual_rows(&self, content: ElementId) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.0.content_id == content,
            "VirtualList must attach its owning ScrollArea"
        );
        // Recycled widget IDs change logical rows, so the list owns its scroll anchor.
        self.0.virtual_rows.set(true);
        Ok(())
    }

    pub(super) fn tracks_layout(&self) -> bool {
        !self.0.virtual_rows.get() && self.offset() > 0.0
    }

    pub(crate) fn request_layout_vertical_offset(&self, offset: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            offset.is_finite(),
            "ScrollArea offset must be finite, got {offset}"
        );
        self.0.pending_offset.set(Some(offset));
        Ok(())
    }

    /// Bounds are current here, but the child scene origin has not been calculated yet.
    pub(super) fn commit_layout_offset(&self) -> anyhow::Result<()> {
        if let Some(offset) = self.0.pending_offset.get() {
            self.0.vertical.set_offset(offset)?;
            self.0.pending_offset.set(None);
        }
        Ok(())
    }
}
