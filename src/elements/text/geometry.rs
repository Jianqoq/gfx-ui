//! The resolved Taffy content box is authoritative for every text-local coordinate.
use super::{KurboRect, Text};
use crate::{
    build::Widget,
    rendering::backend::kurbo::{Affine, Point},
};

/// Read-only snapshot of prepared source fragments in content-local coordinates and their
/// complete content-to-window affine. Later source/layout changes require a new snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRangeGeometry {
    pub transform: Affine,
    pub rects: Vec<(f32, f32, f32, f32)>,
}
impl TextRangeGeometry {
    /// Test actual transformed fragments, excluding gaps and rotated bounding-box corners.
    pub fn contains_point(&self, (x, y): (f32, f32)) -> bool {
        let Some(inverse) = crate::utils::transform::try_inverse(self.transform) else {
            return false;
        };
        let point = inverse * Point::new(f64::from(x), f64::from(y));
        self.rects.iter().any(|&(x, y, w, h)| {
            (f64::from(x)..f64::from(x + w)).contains(&point.x)
                && (f64::from(y)..f64::from(y + h)).contains(&point.y)
        })
    }
    /// Convert this snapshot into window-space axis-aligned boxes, reusing its allocation.
    pub fn into_window_rects(mut self) -> Vec<(f32, f32, f32, f32)> {
        for rect in &mut self.rects {
            *rect = transform_rect(self.transform, *rect);
        }
        self.rects
    }
}

pub(super) fn transform_rect(
    transform: Affine,
    (x, y, width, height): (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let rect = transform.transform_rect_bbox(KurboRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
    ));
    (
        rect.x0 as f32,
        rect.y0 as f32,
        rect.width() as f32,
        rect.height() as f32,
    )
}
impl Text {
    pub(super) fn content_transform(&self) -> Affine {
        self.props.base.world_transform() * Affine::translate(self.content_box.origin().to_vec2())
    }
    pub(super) fn inverse_content_transform(&self) -> Option<Affine> {
        if !self.props.base.has_presentation_area(self.id()).ok()? {
            return None;
        }
        crate::utils::transform::try_inverse(self.content_transform())
    }
    pub(super) fn sync_selection_presentation(&self) {
        if let Some(selection) = &self.selection {
            let inverse = self
                .get_base()
                .is_paint_visible()
                .then(|| self.inverse_content_transform())
                .flatten();
            selection
                .handle
                .set_presentation(self.content_transform(), inverse);
        }
    }
    pub(super) fn sync_content_geometry(&mut self, layout: &taffy::Layout) {
        let x = layout.border.left + layout.padding.left;
        let y = layout.border.top + layout.padding.top;
        let width = (layout.size.width - x - layout.border.right - layout.padding.right).max(0.);
        let height =
            (layout.size.height - y - layout.border.bottom - layout.padding.bottom).max(0.);
        let content = KurboRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
        );
        // Cached glyphs live in content-local coordinates. Moving an inset changes the
        // instance transform, not shaping or retained glyph data.
        if content.size() != self.content_box.size() {
            self.props.base.add_common_dirty(Self::SIZE_DIRTY);
            if content.width() != self.content_box.width() {
                self.flow.borrow_mut().invalidate();
            }
        }
        self.content_box = content;
    }
}

pub(super) fn sync_buffer_size_to_bounds(text: &mut Text) {
    // Some(0) is a bounded, empty content area; None would incorrectly remove the limit.
    text.display_buffer().borrow_mut().set_size(
        Some(text.content_box.width() as f32),
        if text.props.attr.ellipsize.get().line_limit().is_some() {
            None
        } else {
            Some(text.content_box.height() as f32)
        },
    );
}
