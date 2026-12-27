use super::Source;
use crate::{
    elements::{GeometryHandle, geometry_reader::LayoutReader, scroll_bar::ScrollAxis},
    layout::LayoutTree,
};
use std::rc::Rc;

/// A target measured in the unscrolled layout coordinates of its content root.
/// Neither reference retains a widget. Presentation transforms never feed back into progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollTarget {
    pub content: GeometryHandle,
    pub element: GeometryHandle,
}
impl ScrollTarget {
    pub fn new(content: GeometryHandle, element: GeometryHandle) -> Self {
        Self { content, element }
    }
    pub(super) fn measure(&self, tree: &LayoutTree) -> anyhow::Result<TargetMeasurement> {
        Ok(TargetMeasurement {
            content: self.content.layout_reader(tree)?,
            element: self.element.layout_reader(tree)?,
        })
    }
}
#[derive(Clone)]
pub(super) struct TargetMeasurement {
    content: LayoutReader,
    element: LayoutReader,
}
impl TargetMeasurement {
    pub fn dimensions<D: ScrollAxis>(&self) -> anyhow::Result<Option<(f64, f64)>> {
        let (Some(content), Some(element)) = (self.content.get(), self.element.get()) else {
            return Ok(None);
        };
        anyhow::ensure!(
            content.root == element.root,
            "scroll target and content must share a native layout root"
        );
        let offset = (
            element.bounds.x0 - content.bounds.x0,
            element.bounds.y0 - content.bounds.y0,
        );
        let size = (element.bounds.width(), element.bounds.height());
        Ok(Some(if D::viewport((1.0, 0.0)) != 0.0 {
            (offset.0, size.0)
        } else {
            (offset.1, size.1)
        }))
    }
    pub fn observe(&self, source: &Rc<Source>) {
        for reader in [&self.content, &self.element] {
            let observed = Rc::downgrade(source);
            source.retain(reader.watch(move |alive| {
                if let Some(source) = observed.upgrade() {
                    if alive {
                        source.dirty();
                    } else {
                        source.retire();
                    }
                }
            }));
        }
    }
}
