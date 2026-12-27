use std::{cell::Cell, rc::Rc};

use std::time::Instant;

use peniko::kurbo::{Affine, Rect};
use rustc_hash::FxHashMap;

mod presentation;
pub use presentation::PresentationFrame;
use std::cell::RefCell;

use crate::{
    app::Scene, build::BuildContext, ids::ElementId, layout::LayoutTree,
    motion::binding::manager::MotionManager, scene::event_hooks::EventHooks,
    text_sys::family::Family,
};

pub struct SceneCtx<'a> {
    pub parent_pos: (f32, f32),
    pub(crate) ancestor_transform: Affine,
    pub(crate) ancestor_collapsed: bool,
    pub(crate) viewport_clip: Option<&'a ViewportClip<'a>>,
    pub(crate) positioning_clips: Option<Rc<super::positioning_clip::PositioningClips>>,
    // Only active layout projection needs an additional measurement basis. Authored transforms
    // still compose normally; ancestors' projection must not be applied twice to layout children.
    pub(crate) unprojected_transform: Option<Affine>,
    pub(crate) projection_scale: Option<(ElementId, [f64; 2])>,
    pub(crate) motion_root: Option<ElementId>,
    // One native root can be reached through aliases/Motion. Enter its physical domain once.
    pub(crate) physical_root: Option<ElementId>,
    pub(crate) presentation_capture:
        Option<&'a RefCell<FxHashMap<ElementId, crate::elements::ElementGeometry>>>,
    pub scene: &'a mut Scene,
    pub tree: &'a mut LayoutTree,
    pub(crate) global_pos: &'a mut FxHashMap<ElementId, (f32, f32)>,
    pub(crate) layout_global_pos: &'a mut FxHashMap<ElementId, (f32, f32)>,
    pub(crate) pos_updated_ids: &'a mut Vec<ElementId>,
    pub show_caret: bool,

    pub(crate) font_system: &'a mut cosmic_text::FontSystem,
    pub(crate) default_font: Family,
    pub(crate) event_hooks: &'a mut EventHooks,
    pub(crate) command_registry: &'a mut crate::command::CommandRegistry,
    pub(crate) motion_manager: &'a mut MotionManager,
    pub(crate) caret_blink_timer: &'a mut Option<Instant>,
    pub(crate) need_redraw: &'a mut bool,
    pub(crate) redraw_signal: &'a Rc<Cell<bool>>,
    pub(crate) scale_factor: f32,
}

pub(crate) struct ViewportClip<'a> {
    bounds: Rect,
    transform: Affine,
    parent: Option<&'a Self>,
}

fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let clipped = Rect::new(
        a.x0.max(b.x0),
        a.y0.max(b.y0),
        a.x1.min(b.x1),
        a.y1.min(b.y1),
    );
    (clipped.x0 <= clipped.x1 && clipped.y0 <= clipped.y1).then_some(clipped)
}

impl<'a> SceneCtx<'a> {
    /// Physical backing pixels per logical layout unit, unchanged by child transforms.
    /// External geometry adapters can fit an anchor to device pixels without quantizing layout.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Current ancestor affine from layout coordinates to window presentation coordinates.
    ///
    /// This includes inherited view/Motion presentation, independently of monitor DPI and the
    /// layout-only `parent_pos`. Manual view adapters can retain this accepted scene basis for
    /// paint-reference scopes without inferring it from a transformed/rounded widget origin.
    /// Reading it neither samples animation nor changes layout or presentation.
    pub fn presentation_transform(&self) -> Affine {
        self.ancestor_transform
    }

    pub fn build_context(&mut self) -> BuildContext<'_> {
        BuildContext {
            tree: self.tree,
            font_system: self.font_system,
            default_font: self.default_font,
            event_hooks: self.event_hooks,
            command_registry: self.command_registry,
            motion_manager: self.motion_manager,
            scene: self.scene,
            caret_blink_timer: self.caret_blink_timer,
            redraw_signal: self.redraw_signal,
            scale_factor: self.scale_factor,
        }
    }
    pub fn child_ctx(&mut self, parent_pos: (f32, f32)) -> SceneCtx<'_> {
        SceneCtx {
            parent_pos,
            ancestor_transform: self.ancestor_transform,
            ancestor_collapsed: self.ancestor_collapsed,
            viewport_clip: self.viewport_clip,
            positioning_clips: self.positioning_clips.clone(),
            unprojected_transform: self.unprojected_transform,
            projection_scale: self.projection_scale,
            motion_root: self.motion_root,
            physical_root: self.physical_root,
            presentation_capture: self.presentation_capture,
            scene: self.scene,
            tree: self.tree,
            global_pos: self.global_pos,
            layout_global_pos: self.layout_global_pos,
            pos_updated_ids: self.pos_updated_ids,
            need_redraw: self.need_redraw,
            redraw_signal: self.redraw_signal,
            show_caret: self.show_caret,

            font_system: self.font_system,
            default_font: self.default_font,
            event_hooks: self.event_hooks,
            command_registry: self.command_registry,
            motion_manager: self.motion_manager,
            caret_blink_timer: self.caret_blink_timer,
            scale_factor: self.scale_factor,
        }
    }

    /// Begin this widget's scene domain at its physical layout origin. Generated composites and
    /// manual adapters use this before applying the widget's own presentation. Logical event,
    /// visibility and lifetime ancestry remain unchanged.
    pub fn layout_child_ctx(&mut self, owner: ElementId, parent_pos: (f32, f32)) -> SceneCtx<'_> {
        let mut child = self.child_ctx(parent_pos);
        child.enter_layout_root(owner);
        child.positioning_clips = super::positioning_clip::PositioningClips::child(
            owner,
            child.positioning_clips.as_ref(),
            child.tree,
        );
        child
    }

    pub(crate) fn enter_layout_root(&mut self, owner: ElementId) {
        if self.physical_root == Some(owner) || !self.tree.is_window_layout_root(owner) {
            return;
        }
        self.parent_pos = (0., 0.);
        self.ancestor_transform = Affine::IDENTITY;
        self.ancestor_collapsed = false;
        self.viewport_clip = None;
        self.positioning_clips = None;
        self.unprojected_transform = None;
        self.projection_scale = None;
        self.motion_root = None;
        self.physical_root = Some(owner);
        self.presentation_capture = None;
    }

    /// Run ordinary child layout inside a clip used by this widget's paint and hit paths.
    #[doc(hidden)]
    pub fn with_child_clip<T>(
        &mut self,
        clip: Option<&crate::interaction::spatial_index::ClipRegion>,
        run: impl FnOnce(&mut SceneCtx<'_>) -> T,
    ) -> T {
        let Some(clip) = clip else { return run(self) };
        let region = &clip.region;
        let bounds = Rect::from_origin_size(
            (f64::from(region.x), f64::from(region.y)),
            (f64::from(region.width), f64::from(region.height)),
        );
        let clip = ViewportClip {
            bounds,
            transform: region.transform,
            parent: self.viewport_clip,
        };
        let mut child = self.child_ctx(self.parent_pos);
        child.viewport_clip = Some(&clip);
        run(&mut child)
    }

    /// Begin the independent paint domain of a portal while retaining its layout transform.
    pub fn reset_ancestor_clips(&mut self) {
        self.viewport_clip = None;
        self.positioning_clips = None;
    }

    /// Intersect a rectangle in logical window coordinates with the viewport and its
    /// effective ancestor clips. The result is in the same coordinate space.
    ///
    /// Touching an edge can produce a zero-area rectangle. Floating references can
    /// require positive area, while viewport entry also observes edge contact.
    pub fn clipped_window_bounds(&self, mut bounds: Rect) -> Option<Rect> {
        let (width, height) = self.scene.viewport_size?;
        if self.ancestor_collapsed || bounds.area() <= 0.0 {
            return None;
        }
        // Intersect in each clip's coordinate space. Its local inner rectangle can differ
        // from the layout box, and a rotated clip's window-space bounding box is too broad.
        let hard_clips = std::iter::successors(self.viewport_clip, |clip| clip.parent)
            .map(|clip| (clip.bounds, clip.transform));
        let positioning_clips = std::iter::successors(self.positioning_clips.as_deref(), |clip| {
            clip.outer.as_deref()
        });
        let mut transform = Affine::IDENTITY;
        for (clip, clip_transform) in positioning_clips
            .map(|clip| {
                let region = &clip.mask.region.region;
                let extent = if clip.mask.has_hit_area {
                    (f64::from(region.width), f64::from(region.height))
                } else {
                    (0.0, 0.0)
                };
                (
                    Rect::from_origin_size((f64::from(region.x), f64::from(region.y)), extent),
                    region.transform,
                )
            })
            .chain(hard_clips)
        {
            if clip.area() <= 0.0 {
                return None;
            }
            let inverse = crate::utils::transform::try_inverse(clip_transform)?;
            let mapped = (inverse * transform).transform_rect_bbox(bounds);
            bounds = intersection(mapped, clip)?;
            transform = clip_transform;
        }
        let viewport = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        intersection(transform.transform_rect_bbox(bounds), viewport)
    }

    pub(crate) fn intersects_viewport(&self, bounds: Rect) -> bool {
        self.clipped_window_bounds(bounds).is_some()
    }

    /// Create a child scene context inside an additional layout-space affine transform.
    ///
    /// Taffy continues to own untransformed geometry. Rendering, hit testing, pointer geometry,
    /// and semantics receive the composed transform through each descendant's `ElementBase`.
    pub fn transformed_child_ctx(
        &mut self,
        parent_pos: (f32, f32),
        transform: Affine,
    ) -> SceneCtx<'_> {
        let mut child = self.child_ctx(parent_pos);
        // Keep rank loss before composition: a rotated descendant can give a singular
        // product a tiny nonzero determinant through floating-point rounding.
        child.ancestor_collapsed |= crate::utils::transform::is_collapsed(transform);
        child.ancestor_transform *= transform;
        if let Some(baseline) = &mut child.unprojected_transform {
            *baseline *= transform;
        }
        child
    }
    /// Presentation context for a native root's ordinary hierarchy children. Authored local
    /// transforms remain opt-in; a Motion root always supplies its complete inherited basis.
    pub fn widget_child_ctx(
        &mut self,
        base: &crate::elements::base::ElementBase,
        parent_pos: (f32, f32),
        inherit_view_transform: bool,
    ) -> SceneCtx<'_> {
        let mut child = self.child_ctx(parent_pos);
        child.inherit_overflow_mask(base);
        // Root cause: macro-declared children are outside Motion<W>::view. Copy its full
        // accepted root basis, not just the parent's Taffy origin or a second local delta.
        if let Some(scope) = base.motion_scope() {
            child.ancestor_transform = scope.transform;
            child.ancestor_collapsed |= scope.collapsed;
            child.unprojected_transform = scope.unprojected;
        }
        child.motion_root = None;
        child.projection_scale = None;
        if inherit_view_transform {
            let transform = base.child_view_transform();
            child.ancestor_collapsed |= crate::utils::transform::is_collapsed(transform);
            child.ancestor_transform *= transform;
            if let Some(baseline) = &mut child.unprojected_transform {
                *baseline *= transform;
            }
        }
        child
    }
    pub(crate) fn inherit_overflow_mask(&mut self, base: &crate::elements::base::ElementBase) {
        self.positioning_clips = base
            .child_positioning_clips
            .as_ref()
            .or(base.positioning_clips.as_ref())
            .cloned();
    }

    pub(crate) fn layout_transform(&self) -> Affine {
        self.unprojected_transform
            .unwrap_or(self.ancestor_transform)
    }

    pub(crate) fn motion_child_ctx(
        &mut self,
        projection: Affine,
        visual: Affine,
        layout: bool,
    ) -> SceneCtx<'_> {
        let baseline = self.layout_transform() * visual;
        let mut child = self.child_ctx(self.parent_pos);
        child.ancestor_collapsed |= crate::utils::transform::is_collapsed(projection)
            || crate::utils::transform::is_collapsed(visual);
        child.ancestor_transform *= projection * visual;
        if layout || child.unprojected_transform.is_some() {
            child.unprojected_transform = Some(baseline);
        }
        child
    }

    /// Project owner-resolved content-local geometry through a complete window-space affine.
    /// Unlike `transformed_child_ctx`, this replaces the inherited matrix: the supplied matrix
    /// already contains every ancestor/presentation transform. Projected leaves keep an empty
    /// Taffy footprint and must not independently bind the source's interaction transform again.
    pub fn projected_child_ctx(&mut self, content_to_window: Affine) -> SceneCtx<'_> {
        let mut child = self.child_ctx((0., 0.));
        child.ancestor_transform = content_to_window;
        child.unprojected_transform = None;
        child.projection_scale = None;
        child.motion_root = None;
        child.ancestor_collapsed |= crate::utils::transform::is_collapsed(content_to_window);
        child
    }
    pub fn request_redraw(&mut self) {
        *self.need_redraw = true;
    }

    /// The committed focus owner, before pending requests are dispatched.
    /// Deferred layout adapters can abandon obsolete focus intents without stealing newer focus.
    pub fn focused_element(&self) -> Option<ElementId> {
        self.scene.focused_component
    }

    /// Whether an attached, visible descendant participates in sequential keyboard focus.
    ///
    /// Independent window layout roots, disabled descendants and programmatic-only focus
    /// targets are excluded. Widget authors can use this for a scroll viewport's fallback
    /// Tab stop after descendant layout has committed.
    pub fn has_sequential_focus_descendant(&self, root: ElementId) -> bool {
        self.scene.has_sequential_focus_descendant(self.tree, root)
    }

    /// Queue focus after the current layout/render transaction.
    ///
    /// This is primarily useful for virtualized components that must transfer focus from a
    /// recycled element slot to the new slot representing the same logical item. Pass through the
    /// existing input modality so recycling never manufactures or hides a keyboard focus ring. The
    /// target must already have completed scene layout so availability can be validated.
    pub fn request_focus(&mut self, id: ElementId, focus_visible: bool) -> bool {
        self.scene
            .request_focus_with_visibility(self.tree, id, focus_visible)
    }

    /// Queue a normal `Blurred` transition after the current layout/render transaction.
    pub fn request_clear_focus(&mut self) -> bool {
        self.scene.request_clear_focus()
    }
}

#[cfg(test)]
mod tests;
