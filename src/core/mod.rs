pub mod event;
pub mod id;

use std::{cell::Cell, rc::Rc};

use crate::rendering::image_registry::ImageRegistry;
use crate::rendering::recording::{Recording, RecordingResultExt};

/// Rendering accumulates into the Tileink scene owned by the current frame.
pub struct RenderCtx<'a> {
    pub(crate) pixel_snap_allowed: bool,
    pub window: &'a crate::window::platform_window::PlatformWindow,
    pub font_system: &'a mut cosmic_text::FontSystem,
    pub swash_cache: &'a mut cosmic_text::SwashCache,
    pub text_context: &'a mut crate::rendering::backend::TextContext,
    pub show_caret: bool,
    pub window_size: (f32, f32),
    /// Immediate commands are recorded here. In retained windows they are flushed into stable
    /// synthetic leaves around cached widget leaves, preserving painter order.
    pub target_canvas: &'a mut crate::rendering::backend::Canvas,
    pub renderer: &'a mut (dyn ImageRegistry + 'a),
    /// This recording target owns no resources from the live renderer.
    ///
    /// Cached widget scenes may still reference stable ImageKeys, so image-backed paints must
    /// republish their decoded resources before appending those scenes to this target.
    pub(crate) fresh_renderer_resources: bool,
    pub(crate) redraw_signal: &'a Cell<bool>,
    pub(crate) retained_frame:
        Option<&'a mut crate::rendering::retained_frame::RetainedFrameRecorder>,
    pub(crate) drag_preview_source: Option<crate::ids::ElementId>,
    pub(crate) portal_owners_present: bool,
    pub(crate) rendering_drag_preview: bool,
    pub(crate) drag_preview_companion_transform: crate::rendering::backend::kurbo::Affine,
}

impl<'a> RenderCtx<'a> {
    /// Current inherited permission for physical-pixel fitting; data geometry stays opted out.
    pub fn pixel_snap_allowed(&self) -> bool {
        self.pixel_snap_allowed
    }

    /// Record one presentation scope without leaking its policy to siblings, even on errors.
    pub fn with_pixel_snap_scope<T>(
        &mut self,
        allowed: bool,
        render: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.pixel_snap_allowed;
        self.pixel_snap_allowed &= allowed;
        let result = render(self);
        self.pixel_snap_allowed = previous;
        result
    }

    pub(crate) fn renderer_resources_are_fresh(&self) -> bool {
        self.fresh_renderer_resources
    }

    pub fn request_redraw(&mut self) {
        self.redraw_signal.set(true);
        self.window.request_redraw();
    }

    /// Append a reusable canvas under a stable retained identity. Retained
    /// windows can then update only its transform while the `Rc` is unchanged.
    pub fn append_cached_scene(
        &mut self,
        id: tileink::RetainedNodeId,
        canvas: &Rc<tileink::Canvas>,
        transform: crate::rendering::backend::kurbo::Affine,
    ) -> crate::errors::Result<()> {
        let transform = self.drag_preview_companion_transform * transform;
        if let Some(frame) = self.retained_frame.as_deref_mut() {
            frame.append_cached(self.target_canvas, id, canvas, transform)
        } else {
            self.target_canvas.append_transformed(canvas, transform);
            Ok(())
        }
    }

    /// Appends a cached scene whose translated output is constrained to a fixed output region.
    ///
    /// Retained windows keep damage fixed to `damage_bounds` while `canvas` is unchanged. Use
    /// this for buffered scrolling content that is already clipped to `damage_bounds`; this method
    /// does not add a clip. Content/style/scale changes must replace the canvas.
    pub fn append_cached_scene_bounded(
        &mut self,
        id: tileink::RetainedNodeId,
        canvas: &Rc<tileink::Canvas>,
        transform: crate::rendering::backend::kurbo::Affine,
        damage_bounds: crate::rendering::backend::kurbo::Rect,
    ) -> crate::errors::Result<()> {
        let companion = self.drag_preview_companion_transform;
        let transform = companion * transform;
        let damage_bounds = companion.transform_rect_bbox(damage_bounds);
        if let Some(frame) = self.retained_frame.as_deref_mut() {
            frame.append_cached_bounded(self.target_canvas, id, canvas, transform, damage_bounds)
        } else {
            self.target_canvas.append_transformed(canvas, transform);
            Ok(())
        }
    }

    pub(crate) fn invalidate_rect(&mut self, rect: crate::rendering::backend::kurbo::Rect) {
        if let Some(frame) = self.retained_frame.as_deref_mut() {
            frame.invalidate_rect(rect);
        }
    }

    pub fn begin_retained_layer(
        &mut self,
        id: tileink::RetainedNodeId,
        revision: u64,
        descriptor: tileink::RetainedLayerDescriptor,
    ) -> crate::errors::Result<bool> {
        let Some(frame) = self.retained_frame.as_deref_mut() else {
            return Ok(false);
        };
        frame.begin_layer(self.target_canvas, id, revision, descriptor)?;
        Ok(true)
    }

    pub fn end_retained_layer(
        &mut self,
        id: tileink::RetainedNodeId,
    ) -> crate::errors::Result<bool> {
        let Some(frame) = self.retained_frame.as_deref_mut() else {
            return Ok(false);
        };
        frame.end_layer(self.target_canvas, id)?;
        Ok(true)
    }

    /// Renders a child widget in the current pass.
    ///
    /// A dragged source is omitted from the normal pass so its complete presentation can be
    /// replayed once in the frontmost preview pass. Manual composite widgets should use this
    /// entry point instead of invoking a child's `render` method directly.
    pub fn render_widget<W: crate::build::Widget + ?Sized>(&mut self, widget: &mut W) -> Recording {
        let defer = self.should_defer_drag_preview(widget.id())
            || !widget
                .get_base()
                .has_subtree_presentation_area(widget.id())
                .recording()?;
        render_unless_deferred(defer, || {
            self.with_pixel_snap_scope(widget.get_base().pixel_snap_scope_enabled(), |ctx| {
                widget.render(ctx)
            })
        })
    }

    /// Renders a child widget's portal presentation in the current pass.
    ///
    /// This is the portal counterpart of [`Self::render_widget`]; manual composites must use it
    /// so a dragged child is not painted once in the normal portal layer and again in its
    /// frontmost preview.
    pub fn render_widget_portals<W: crate::build::Widget + ?Sized>(
        &mut self,
        widget: &mut W,
    ) -> Recording {
        let defer = self.should_defer_drag_preview(widget.id());
        render_unless_deferred(defer, || widget.render_portals(self))
    }

    /// Render a complete window root, including its statically owned portal layer.
    pub fn render_widget_tree<W: crate::build::Widget + ?Sized>(
        &mut self,
        widget: &mut W,
    ) -> Recording {
        widget.render_tree(self)
    }

    #[doc(hidden)]
    pub fn should_defer_drag_preview(&self, id: crate::ids::ElementId) -> bool {
        should_defer_drag_preview(self.rendering_drag_preview, self.drag_preview_source, id)
    }

    pub(crate) fn begin_drag_preview(&mut self) {
        self.rendering_drag_preview = true;
    }

    pub(crate) fn portal_pass_enabled(&self, static_capability: bool) -> bool {
        portal_pass_enabled(self.portal_owners_present, static_capability)
    }

    #[doc(hidden)]
    pub fn drag_preview_source(&self) -> Option<crate::ids::ElementId> {
        self.drag_preview_source
    }

    /// Render companion content with the active drag source's presentation transform.
    ///
    /// This is infrastructure for composite previews whose visual content is distributed across
    /// separate widget subtrees, such as a virtualized DataGrid column.
    #[doc(hidden)]
    pub fn with_drag_preview_companion_transform<T>(
        &mut self,
        transform: crate::rendering::backend::kurbo::Affine,
        render: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.drag_preview_companion_transform;
        self.drag_preview_companion_transform = previous * transform;
        let result = render(self);
        self.drag_preview_companion_transform = previous;
        result
    }

    /// Apply the active companion transform to direct draw geometry.
    #[doc(hidden)]
    pub fn transform_drag_preview_rect(
        &self,
        rect: crate::rendering::backend::kurbo::Rect,
    ) -> crate::rendering::backend::kurbo::Rect {
        self.drag_preview_companion_transform
            .transform_rect_bbox(rect)
    }

    /// Compose the active companion transform with clip or other retained geometry.
    #[doc(hidden)]
    pub fn transform_drag_preview_affine(
        &self,
        transform: crate::rendering::backend::kurbo::Affine,
    ) -> crate::rendering::backend::kurbo::Affine {
        self.drag_preview_companion_transform * transform
    }
}

fn should_defer_drag_preview(
    rendering_preview: bool,
    source: Option<crate::ids::ElementId>,
    id: crate::ids::ElementId,
) -> bool {
    !rendering_preview && source == Some(id)
}

fn render_unless_deferred(defer: bool, render: impl FnOnce() -> Recording) -> Recording {
    if defer {
        Recording::Continue(())
    } else {
        render()
    }
}

fn portal_pass_enabled(portal_owners_present: bool, static_capability: bool) -> bool {
    portal_owners_present && static_capability
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression: a manually implemented root must defer its complete normal subtree, including
    // portals. The frontmost pass is the only place that should replay the source presentation.
    #[test]
    fn source_subtree_is_deferred_only_from_the_normal_pass() {
        let source = crate::ids::ElementId::new(7);

        assert!(should_defer_drag_preview(false, Some(source), source));
        assert!(!should_defer_drag_preview(true, Some(source), source));
        assert!(!should_defer_drag_preview(
            false,
            Some(source),
            crate::ids::ElementId::new(8)
        ));
    }

    // Regression: manual composites used to bypass preview deferral for ordinary children and
    // portals, painting the source at its layout slot as well as in the frontmost pass.
    #[test]
    fn deferred_child_render_callbacks_are_not_invoked() {
        let calls = Cell::new(0);
        let deferred = render_unless_deferred(true, || {
            calls.set(calls.get() + 1);
            Recording::Continue(())
        });
        assert!(matches!(deferred, Recording::Continue(())));
        assert_eq!(calls.get(), 0);

        let rendered = render_unless_deferred(false, || {
            calls.set(calls.get() + 1);
            Recording::Continue(())
        });
        assert!(matches!(rendered, Recording::Continue(())));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn runtime_portal_owner_gate_overrides_static_capability() {
        assert!(!portal_pass_enabled(false, true));
        assert!(!portal_pass_enabled(true, false));
        assert!(portal_pass_enabled(true, true));
    }
}
