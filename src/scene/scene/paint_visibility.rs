//! Resolve an independent paint policy in native layout order.
use super::Scene;
use crate::{
    ids::ElementId,
    layout::{LayoutTree, PaintVisibility},
};

impl Scene {
    pub(crate) fn is_paint_visible(&self, id: ElementId) -> bool {
        !self.paint_hidden.contains(&id)
    }

    pub(crate) fn resolve_paint_visibility(
        &mut self,
        tree: &LayoutTree,
        id: ElementId,
        authored: PaintVisibility,
    ) -> anyhow::Result<bool> {
        let hidden = match authored {
            PaintVisibility::Hidden => true,
            PaintVisibility::Visible => false,
            PaintVisibility::Inherit => {
                // A separately laid out window surface has physical visibility ancestry.
                // Ordinary visible scenes do not need to look up any parent.
                !self.paint_hidden.is_empty()
                    && !tree.is_window_layout_root(id)
                    && tree
                        .parent(id)?
                        .is_some_and(|parent| self.paint_hidden.contains(&parent))
            }
        };
        let changed = if hidden {
            self.paint_hidden.insert(id)
        } else {
            self.paint_hidden.remove(&id)
        };
        if changed {
            self.request_pointer_boundary_refresh();
        }
        Ok(hidden)
    }
}
