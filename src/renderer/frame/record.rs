use super::RendererFrame;
use crate::{
    build::{Recording, RecordingResultExt, Widget},
    core::RenderCtx,
    renderer::{
        Renderer,
        resources::{RenderingMode, RetainedSource},
    },
    rendering::{
        backend, profile_overlay, profile_overlay_paint, retained_frame::RetainedFrameRecorder,
    },
};

pub(crate) struct RecordedFrame {
    pub(super) overlay_bounds: Option<backend::kurbo::Rect>,
    pub(super) foregrounds: Option<std::rc::Rc<crate::core::foreground::ForegroundHits>>,
}

struct RecordingTarget<'a> {
    canvas: &'a mut backend::Canvas,
    retained_frame: Option<&'a mut RetainedFrameRecorder>,
    resources: RecordingResources<'a>,
}

struct RecordingOverlays<'a> {
    font_family: crate::text_sys::family::Family,
    profile: &'a profile_overlay::ProfileOverlayState,
    previous_bounds: Option<backend::kurbo::Rect>,
}

pub(in crate::renderer) struct RecordingResources<'a> {
    swash_cache: &'a mut cosmic_text::SwashCache,
    text_context: &'a mut backend::TextContext,
    renderer: &'a mut (dyn crate::rendering::image_registry::ImageRegistry + 'a),
    fresh_renderer_resources: bool,
}

impl<'a> RecordingResources<'a> {
    pub(in crate::renderer) fn new(
        swash_cache: &'a mut cosmic_text::SwashCache,
        text_context: &'a mut backend::TextContext,
        renderer: &'a mut (dyn crate::rendering::image_registry::ImageRegistry + 'a),
        fresh_renderer_resources: bool,
    ) -> Self {
        Self {
            swash_cache,
            text_context,
            renderer,
            fresh_renderer_resources,
        }
    }
}

impl Renderer {
    pub(in crate::renderer) fn record_scene<W: Widget>(
        &mut self,
        root: &mut W,
        frame: &mut RendererFrame<'_>,
    ) -> Recording<RecordedFrame> {
        let viewport_changed = self.viewport_changed_since_present();
        let surface = self.surface;
        let overlays = RecordingOverlays {
            font_family: self.default_font,
            profile: &self.profile_overlay,
            previous_bounds: self.last_overlay_bounds,
        };
        match &mut self.resources.mode {
            RenderingMode::Immediate { canvas } => {
                canvas.reset_to_surface(surface);
                record_widgets(
                    root,
                    frame,
                    RecordingTarget {
                        canvas,
                        retained_frame: None,
                        resources: RecordingResources::new(
                            &mut self.swash_cache,
                            &mut self.resources.main.text,
                            &mut self.resources.main.renderer,
                            false,
                        ),
                    },
                    Some(overlays),
                )
            }
            RenderingMode::Retained(state) => {
                // Size-stable paints inside a native resize still belong to the transition.
                // The first ordinary frame reconciles the authoritative retained widget tree.
                let source = RetainedSource::recording(
                    viewport_changed,
                    frame.window.is_native_size_move(),
                    state.submitted,
                );
                // Cached widget paint becomes clean in either mode. Keep both image tables
                // current so switching renderers cannot reuse an unregistered or stale key.
                let mut images = crate::rendering::image_registry::WindowImages {
                    stable: &mut self.resources.main.renderer,
                    transition: &mut state.transition.renderer,
                };
                let recorded = match source {
                    RetainedSource::Stable => {
                        let mut canvas = backend::Canvas::with_surface(surface);
                        let mut retained_frame = state.scene.begin_frame(surface);
                        let recorded = record_widgets(
                            root,
                            frame,
                            RecordingTarget {
                                canvas: &mut canvas,
                                retained_frame: Some(&mut retained_frame),
                                resources: RecordingResources::new(
                                    &mut self.swash_cache,
                                    &mut self.resources.main.text,
                                    &mut images,
                                    false,
                                ),
                            },
                            Some(overlays),
                        )?;
                        let update = retained_frame.finish(canvas).recording()?;
                        state.scene.apply(update).recording()?;
                        recorded
                    }
                    RetainedSource::Transition => {
                        state.canvas.reset_to_surface(surface);
                        record_widgets(
                            root,
                            frame,
                            RecordingTarget {
                                canvas: &mut state.canvas,
                                retained_frame: None,
                                resources: RecordingResources::new(
                                    &mut self.swash_cache,
                                    &mut state.transition.text,
                                    &mut images,
                                    false,
                                ),
                            },
                            Some(overlays),
                        )?
                    }
                };
                state.recorded = source;
                Recording::Continue(recorded)
            }
        }
    }
}

/// A capture records into its own canvas and caches without changing live window mode or overlays.
pub(in crate::renderer) fn record_capture_scene<'a, W: Widget>(
    root: &mut W,
    frame: &mut RendererFrame<'_>,
    canvas: &'a mut backend::Canvas,
    resources: RecordingResources<'a>,
) -> Recording {
    record_widgets(
        root,
        frame,
        RecordingTarget {
            canvas,
            retained_frame: None,
            resources,
        },
        None,
    )?;
    Recording::Continue(())
}

fn record_widgets<W: Widget>(
    root: &mut W,
    frame: &mut RendererFrame<'_>,
    target: RecordingTarget<'_>,
    overlays: Option<RecordingOverlays<'_>>,
) -> Recording<RecordedFrame> {
    let RecordingTarget {
        canvas,
        retained_frame,
        resources,
    } = target;
    let logical = canvas.logical_size();
    let RecordingResources {
        swash_cache,
        text_context,
        renderer,
        fresh_renderer_resources,
    } = resources;
    let mut overlay_bounds: Option<backend::kurbo::Rect> = None;
    let foreground_frame = frame
        .scene
        .foreground_owners
        .plan(frame.tree)
        .map(crate::core::foreground::ForegroundFrame::new);
    let drag_preview_source = frame.scene.drag_preview_source();
    let portal_owners_present = frame.scene.has_portal_owners();
    frame.scene.fractional_layout_batch.begin_frame();
    let mut ctx = RenderCtx {
        declared_clip_anchor: None,
        text_glyph_fill: None,
        pixel_snap_allowed: true,
        pixel_snap_reference: None,
        target_canvas: canvas,
        window_size: (logical.0 as f32, logical.1 as f32),
        font_system: frame.font_system,
        swash_cache,
        text_context,
        renderer,
        fresh_renderer_resources,
        show_caret: frame.show_caret,
        window_focused: frame.scene.window_focused,
        window: frame.window,
        redraw_signal: frame.redraw_signal,
        retained_frame,
        deferred_layout: None,
        layout_paint_context: Some(crate::core::layout_paint::LayoutPaintContext {
            batch: &mut frame.scene.fractional_layout_batch,
            tree: frame.tree,
            flags: &frame.scene.flags,
        }),
        foreground: None,
        foreground_frame,
        drag_preview_source,
        portal_owners_present,
        rendering_drag_preview: false,
        drag_preview_companion_transform: backend::kurbo::Affine::IDENTITY,
    };
    let root_paint = ctx.render_widget_tree(root);
    let root_paint = ctx.finish_layout_paint(root_paint);
    if let Some(scope) = ctx.layout_paint_context.as_mut() {
        scope.batch.end_frame(root_paint.is_continue());
    }
    root_paint?;
    if let Some(bounds) = frame
        .devtools
        .as_deref()
        .and_then(|devtools| devtools.paint_overlay(&mut ctx))
    {
        overlay_bounds = Some(bounds);
    }
    if let Some(overlays) = overlays {
        let overlay_y = profile_overlay_paint::PAD;
        if let Some(snapshot) = overlays.profile.snapshot() {
            let height = profile_overlay_paint::paint_profile_overlay(
                &mut ctx,
                snapshot,
                overlay_y,
                overlays.font_family,
            );
            let bounds = backend::kurbo::Rect::new(
                0.0,
                overlay_y,
                profile_overlay_paint::PANEL_W + 16.0,
                overlay_y + height,
            );
            overlay_bounds = Some(overlay_bounds.map_or(bounds, |current| current.union(bounds)));
        }
        if let Some(bounds) = overlays.previous_bounds {
            ctx.invalidate_rect(bounds);
        }
    }
    if let Some(bounds) = overlay_bounds {
        ctx.invalidate_rect(bounds);
    }
    let foregrounds = ctx
        .foreground_frame
        .take()
        .map(crate::core::foreground::ForegroundFrame::into_hits)
        .filter(|hits| !hits.is_empty())
        .map(std::rc::Rc::new);
    Recording::Continue(RecordedFrame {
        overlay_bounds,
        foregrounds,
    })
}
