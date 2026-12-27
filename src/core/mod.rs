pub mod event;
pub(crate) mod foreground;
pub mod id;
pub(crate) mod layout_paint;

use std::{cell::Cell, rc::Rc};

use crate::rendering::image_registry::ImageRegistry;
use crate::rendering::recording::{Recording, RecordingResultExt, RecordingScopeExt};
use crate::scene::positioning_clip::PositioningClips;

/// Rendering accumulates into the Tileink scene owned by the current frame.
pub struct RenderCtx<'a> {
    pub(crate) declared_clip_anchor: Option<crate::ids::ElementId>,
    pub(crate) text_glyph_fill: Option<crate::text_sys::glyph_fill::PlacedGlyphFill>,
    pub(crate) pixel_snap_allowed: bool,
    pub(crate) pixel_snap_reference: Option<crate::elements::PixelSnapReference>,
    pub window: &'a crate::window::platform_window::PlatformWindow,
    pub font_system: &'a mut cosmic_text::FontSystem,
    pub swash_cache: &'a mut cosmic_text::SwashCache,
    pub text_context: &'a mut crate::rendering::backend::TextContext,
    pub show_caret: bool,
    pub(crate) window_focused: bool,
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
    pub(crate) deferred_layout: Option<layout_paint::DeferredLayoutPaint>,
    pub(crate) layout_paint_context: Option<layout_paint::LayoutPaintContext<'a>>,
    pub(crate) foreground: Option<foreground::ForegroundScope>,
    pub(crate) foreground_frame: Option<foreground::ForegroundFrame>,
    pub(crate) drag_preview_source: Option<crate::ids::ElementId>,
    pub(crate) portal_owners_present: bool,
    pub(crate) rendering_drag_preview: bool,
    pub(crate) drag_preview_companion_transform: crate::rendering::backend::kurbo::Affine,
}

impl<'a> RenderCtx<'a> {
    /// Key the attached child group's retained clip independently of the widget's own children.
    /// The physical root still supplies the clip shape and transform.
    #[doc(hidden)]
    pub fn with_declared_clip_anchor<T>(
        &mut self,
        anchor: crate::ids::ElementId,
        record: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.declared_clip_anchor.replace(anchor);
        let result = record(self);
        self.declared_clip_anchor = previous;
        result
    }

    pub(crate) fn declared_clip_layer_id(
        &self,
        surface: crate::ids::ElementId,
    ) -> tileink::RetainedNodeId {
        // Reserve a layer on the first non-portal child for the whole attached group.
        // That child can still use its own surface, effects and declared clip slots.
        const ATTACHED_DECLARED_CLIP_SLOT: u32 = u32::MAX - 1;
        self.declared_clip_anchor.map_or_else(
            || surface.retained(2),
            |anchor| anchor.retained(ATTACHED_DECLARED_CLIP_SLOT),
        )
    }

    pub(crate) fn with_positioning_clips(
        &mut self,
        clips: Option<&PositioningClips>,
        draw: impl FnOnce(&mut Self) -> Recording,
    ) -> Recording {
        let Some(clips) = clips else {
            return draw(self);
        };
        self.flush_deferred_layout().recording()?;
        let mut masks = smallvec::SmallVec::<[_; 4]>::new();
        for clip in std::iter::successors(Some(clips), |node| node.outer.as_deref()) {
            let paint = clip.mask.paint();
            if paint.descriptor.is_none() {
                return Recording::Continue(());
            }
            masks.push((clip.mask.owner, paint));
        }

        // Ordinary hard and opacity layers stay where authored. Select the positioning clips
        // around this surface's draws, including its own immediate draws and local effects.
        let mut opened = smallvec::SmallVec::<[_; 4]>::new();
        let mut result = (|| {
            for (owner, paint) in masks.into_iter().rev() {
                let descriptor = paint
                    .descriptor
                    .as_ref()
                    .expect("empty masks are skipped above");
                let id = if let Some(frame) = self.retained_frame.as_deref_mut() {
                    Some(
                        frame
                            .begin_overflow_layer(self.target_canvas, paint.revision, descriptor)
                            .recording()?,
                    )
                } else {
                    crate::elements::rect::clip::record_direct_clip(
                        self.target_canvas,
                        descriptor.clone(),
                        owner,
                    )
                    .recording()?;
                    None
                };
                opened.push(id);
            }
            draw(self)
        })();
        for id in opened.into_iter().rev() {
            result = result.finish_scope(|| {
                self.flush_deferred_layout()?;
                if let Some(id) = id {
                    self.end_retained_layer(id)?;
                } else {
                    self.target_canvas.pop_layer();
                }
                Ok(())
            });
        }
        result
    }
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

    /// Fit opted-in primitives in their resting coordinate system before applying presentation.
    ///
    /// `presentation` maps resting window coordinates to current window coordinates and must
    /// already be included in descendant world transforms. It includes any transform origin.
    /// Keep this scope active through arrival, interruption and completion, including identity;
    /// fitting the animated coordinates or changing policy at rest causes whole-pixel jumps.
    /// Nested scopes supply an absolute replacement, not another relative composition. The
    /// previous basis is restored when recording returns, including a returned error.
    /// Layout, hit testing, text editing and semantics retain their exact presentation geometry.
    /// Finite collapsed presentations skip fitting; invalid or unrepresentable inverses fail
    /// before invoking `render`. Independent window-layer portals do not inherit this basis.
    pub fn with_pixel_snap_reference<T>(
        &mut self,
        presentation: crate::rendering::backend::kurbo::Affine,
        render: impl FnOnce(&mut Self) -> T,
    ) -> crate::errors::Result<T> {
        self.with_pixel_snap_reference_between(
            crate::rendering::backend::kurbo::Affine::IDENTITY,
            presentation,
            render,
        )
    }

    /// Fit in `resting` ancestor coordinates, then project them through `current`.
    ///
    /// Manual view adapters retain these exact bases from
    /// [`crate::scene::scene_ctx::SceneCtx::presentation_transform`] during scene finalization.
    /// Descendant layout origins stay fixed; only their inherited current basis changes.
    /// Supplying both frames avoids deriving resting half-pixel ties from an inverted/composed
    /// presentation, particularly under a translated/scaled parent. Keep the scope at rest with
    /// equal frames. Nested scopes replace both absolute frames and restore them on return.
    /// Finite collapsed frames skip fitting; invalid frames fail before invoking `render`.
    ///
    /// ```ignore
    /// ctx.with_pixel_snap_reference_between(resting_basis, current_basis, |ctx| {
    ///     ctx.render_widget(view)
    /// }).recording()?
    /// ```
    pub fn with_pixel_snap_reference_between<T>(
        &mut self,
        resting: crate::rendering::backend::kurbo::Affine,
        current: crate::rendering::backend::kurbo::Affine,
        render: impl FnOnce(&mut Self) -> T,
    ) -> crate::errors::Result<T> {
        let reference = crate::elements::PixelSnapReference::between(resting, current)?;
        let previous = self.pixel_snap_reference.replace(reference);
        let result = render(self);
        self.pixel_snap_reference = previous;
        Ok(result)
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
        if self.deferred_layout.is_some()
            && self.defer_layout_leaf(
                id,
                Some(canvas),
                transform,
                None,
                crate::rendering::FractionalPaintComposition::Join,
            )?
        {
            return Ok(());
        }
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
        self.flush_deferred_layout()?;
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
        self.flush_deferred_layout()?;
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
        self.flush_deferred_layout()?;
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
            self.with_foreground_widget(widget.id(), widget.get_base().scoped_foreground(), |ctx| {
                ctx.render_in_place(widget)
            })
        })
    }

    fn render_in_place<W: crate::build::Widget + ?Sized>(&mut self, widget: &mut W) -> Recording {
        self.with_pixel_snap_scope(widget.get_base().pixel_snap_scope_enabled(), |ctx| {
            if !widget.get_base().has_bound_subtree_opacity() {
                return widget.render(ctx);
            }
            if !widget.begin_subtree_presentation(ctx).recording()? {
                return Recording::Continue(());
            }
            let result =
                ctx.with_isolated_foreground(widget.id(), widget.isolates_foreground(), |ctx| {
                    widget.render(ctx)
                });
            result.finish_scope(|| widget.end_subtree_presentation(ctx))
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
        if self.portal_owners_present {
            self.flush_deferred_layout().recording()?;
        }
        let previous = self.pixel_snap_reference.take();
        let previous_fill = self.text_glyph_fill.take();
        let result = render_unless_deferred(defer, || widget.render_portals(self));
        self.text_glyph_fill = previous_fill;
        self.pixel_snap_reference = previous;
        result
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
