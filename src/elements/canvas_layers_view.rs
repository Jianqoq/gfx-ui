use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    num::NonZeroU32,
    rc::Rc,
};

use crate::{
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::{
        CanvasMetrics, CanvasScene, base::ElementBase,
        retained_layer_revision::RetainedLayerRevision, scene_cache::CachedScene,
    },
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    rendering::backend::{
        Radius, RetainedLayerDescriptor, Sdf, SdfRect, TextContext, TextFontSystem,
        kurbo::{Affine, Point, Rect},
    },
    scene::scene_ctx::SceneCtx,
    utils::{flags::flag::Flag, scene::update_scene, state::handle_arg},
    var::{VarArg, Variable},
};

/// Stable identity for one retained layer inside a [`CanvasLayersView`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CanvasLayerId(NonZeroU32);

impl CanvasLayerId {
    pub const fn new(value: u32) -> Option<Self> {
        match NonZeroU32::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// One independently cached Canvas scene and its retained transform.
#[derive(Clone)]
pub struct CanvasLayer {
    id: CanvasLayerId,
    scene: CanvasScene,
    transform: Affine,
    damage_bounds: Option<Rect>,
    clip: Option<CanvasLayerClip>,
}

impl CanvasLayer {
    pub fn new(id: CanvasLayerId, scene: CanvasScene) -> Self {
        Self {
            id,
            scene,
            transform: Affine::IDENTITY,
            damage_bounds: None,
            clip: None,
        }
    }

    pub fn transform(mut self, transform: Affine) -> Self {
        self.transform = transform;
        self
    }

    /// Constrain retained damage to a fixed local region without introducing a clip layer.
    ///
    /// The recorded scene must already avoid visible overdraw outside this region.
    pub fn damage_bounds(mut self, bounds: Rect) -> Self {
        self.damage_bounds = Some(bounds);
        self
    }

    /// Clip this layer together with adjacent layers that use the same clip identity.
    pub fn clip(mut self, clip: CanvasLayerClip) -> Self {
        self.clip = Some(clip);
        self
    }
}

/// Stable rectangular clip shared by one contiguous run of Canvas layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasLayerClip {
    id: CanvasLayerId,
    bounds: Rect,
}

impl CanvasLayerClip {
    pub const fn new(id: CanvasLayerId, bounds: Rect) -> Self {
        Self { id, bounds }
    }
}

/// Ordered retained layers consumed by [`CanvasLayersView`].
#[derive(Clone, Default)]
pub struct CanvasLayersScene {
    layers: Rc<[CanvasLayer]>,
}

impl CanvasLayersScene {
    pub fn try_new(
        layers: impl IntoIterator<Item = CanvasLayer>,
    ) -> Result<Self, CanvasLayersSceneError> {
        let layers = layers.into_iter().collect::<Vec<_>>();
        let mut ids = HashSet::with_capacity(layers.len());
        if let Some(id) = layers
            .iter()
            .map(|layer| layer.id)
            .find(|id| !ids.insert(*id))
        {
            return Err(CanvasLayersSceneError::DuplicateLayerId(id));
        }
        let mut clip_bounds = HashMap::<CanvasLayerId, Rect>::new();
        let mut closed = HashSet::new();
        let mut active = None;
        for layer in &layers {
            if layer.clip.map(|clip| clip.id) != active {
                if let Some(active) = active {
                    closed.insert(active);
                }
                active = layer.clip.map(|clip| clip.id);
            }
            let Some(clip) = layer.clip else {
                continue;
            };
            if ids.contains(&clip.id) {
                return Err(CanvasLayersSceneError::ClipIdConflictsWithLayer(clip.id));
            }
            if closed.contains(&clip.id) {
                return Err(CanvasLayersSceneError::DiscontiguousClip(clip.id));
            }
            if clip_bounds
                .insert(clip.id, clip.bounds)
                .is_some_and(|bounds| bounds != clip.bounds)
            {
                return Err(CanvasLayersSceneError::InconsistentClipBounds(clip.id));
            }
        }
        Ok(Self {
            layers: layers.into(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CanvasLayersSceneError {
    DuplicateLayerId(CanvasLayerId),
    ClipIdConflictsWithLayer(CanvasLayerId),
    DiscontiguousClip(CanvasLayerId),
    InconsistentClipBounds(CanvasLayerId),
}

impl fmt::Display for CanvasLayersSceneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (message, id) = match self {
            Self::DuplicateLayerId(id) => ("layer id appears more than once", id),
            Self::ClipIdConflictsWithLayer(id) => ("clip id conflicts with a layer id", id),
            Self::DiscontiguousClip(id) => ("clip layers are not contiguous", id),
            Self::InconsistentClipBounds(id) => ("clip id uses inconsistent bounds", id),
        };
        write!(formatter, "canvas {}: {}", id.get(), message)
    }
}

impl Error for CanvasLayersSceneError {}

struct LayerCache {
    source: CanvasScene,
    scene: CachedScene,
}

fn rebuild_layer_cache(
    cache: &mut LayerCache,
    source: &CanvasScene,
    width: f32,
    height: f32,
    scale_factor: f32,
    fonts: &mut TextFontSystem,
    text: &mut TextContext,
) -> crate::errors::Result<()> {
    let candidate = source.clone();
    cache
        .scene
        .rebuild_with_size(width, height, scale_factor, |canvas| {
            candidate.paint(
                canvas,
                CanvasMetrics {
                    width,
                    height,
                    scale_factor,
                },
                fonts,
                text,
            )
        })?;
    // Install painter identity only after its Canvas records successfully. Otherwise a retry
    // could mistake the preserved old leaf for the failed candidate and never rebuild it again.
    cache.source = candidate;
    Ok(())
}

struct CanvasLayersViewProps {
    scene: Variable<CanvasLayersScene>,
    base: ElementBase,
}

impl Default for CanvasLayersViewProps {
    fn default() -> Self {
        Self {
            scene: CanvasLayersScene::default().into(),
            base: ElementBase::default(),
        }
    }
}

/// A retained Canvas leaf whose ordered sub-scenes can update transforms independently.
#[derive(macros::WidgetTrace)]
pub struct CanvasLayersView {
    id: ElementId,
    style: Style,
    props: CanvasLayersViewProps,
    layers: HashMap<CanvasLayerId, LayerCache>,
    clip_revisions: HashMap<CanvasLayerId, RetainedLayerRevision<10>>,
}

impl CanvasLayersView {
    const SCENE_DIRTY: Flag = Flag::new(0);

    pub fn scene<'a>(&mut self, scene: impl Into<VarArg<'a, CanvasLayersScene>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.scene,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SCENE_DIRTY,
            scene,
        );
        self
    }
}

impl StyleExt for CanvasLayersView {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for CanvasLayersView {
    fn root(&self) -> &impl Widget {
        self
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self
    }

    fn id(&self) -> ElementId {
        self.id
    }

    fn get_base(&self) -> &ElementBase {
        &self.props.base
    }

    fn get_base_mut(&mut self) -> &mut ElementBase {
        &mut self.props.base
    }

    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut props = CanvasLayersViewProps::default();
            props.base.set_redraw_signal(Rc::clone(ctx.redraw_signal));
            props.base.add_common_dirty(Self::UNINITIALIZED);
            let style = Style::default();
            let id = ctx.tree.new_leaf(style.clone())?;
            Ok(Box::new(Self {
                id,
                style,
                props,
                layers: HashMap::new(),
                clip_revisions: HashMap::new(),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            ctx.tree.set_widget_style(self.id(), &self.style)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        update_scene(ctx, self)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let clips = self.get_base().positioning_clips.clone();
        ctx.with_positioning_clips(clips.as_deref(), |ctx| {
            if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY) {
                return Recording::Break(RecordingStop::Retry(
                    crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                        widget: "CanvasLayersView",
                        id: self.id(),
                    },
                ));
            }
            if !self.is_visible()
                || !self.get_base().is_paint_visible()
                || !self
                    .get_base()
                    .has_presentation_area(self.id())
                    .recording()?
            {
                return Recording::Continue(());
            }

            let scale_factor = ctx.target_canvas.scale_factor();
            let (width, height) = self.props.base.get_size();
            let size_dirty = self
                .props
                .base
                .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            let layers = self.props.scene.get().clone();
            let active = layers
                .layers
                .iter()
                .map(|layer| layer.id)
                .collect::<HashSet<_>>();
            self.layers.retain(|id, _| active.contains(id));
            let active_clips = layers
                .layers
                .iter()
                .filter_map(|layer| layer.clip.map(|clip| clip.id))
                .collect::<HashSet<_>>();
            self.clip_revisions
                .retain(|id, _| active_clips.contains(id));
            for layer in layers.layers.iter() {
                let cache = self.layers.entry(layer.id).or_insert_with(|| LayerCache {
                    source: layer.scene.clone(),
                    scene: CachedScene::new(scale_factor),
                });
                let source_changed = !cache.source.same_painter(&layer.scene);
                let rebuild =
                    size_dirty || source_changed || !cache.scene.is_ready_for(scale_factor);
                if rebuild || ctx.renderer_resources_are_fresh() {
                    layer.scene.sync_images(ctx.renderer).recording()?;
                }
                if rebuild {
                    rebuild_layer_cache(
                        cache,
                        &layer.scene,
                        width,
                        height,
                        scale_factor,
                        ctx.font_system,
                        ctx.text_context,
                    )
                    .recording()?;
                }
            }

            let world = self
                .props
                .base
                .paint_transform_in_scope(self.id(), ctx)
                .recording()?;
            let mut active_clip = None;
            for layer in layers.layers.iter() {
                if layer.clip != active_clip {
                    if let Some(clip) = active_clip {
                        self.end_clip(ctx, clip).recording()?;
                    }
                    if let Some(clip) = layer.clip {
                        self.begin_clip(ctx, clip, world).recording()?;
                    }
                    active_clip = layer.clip;
                }
                let cache = self
                    .layers
                    .get(&layer.id)
                    .expect("active Canvas layer cache was prepared above");
                let prepared = cache.scene.prepared(scale_factor).recording()?;
                let transform = world * layer.transform;
                if let Some(bounds) = layer.damage_bounds {
                    prepared
                        .append_to_transform_slot_bounded(
                            ctx,
                            self.id(),
                            layer.id.get(),
                            transform,
                            world.transform_rect_bbox(bounds),
                        )
                        .recording()?;
                } else {
                    prepared
                        .append_to_transform_slot(ctx, self.id(), layer.id.get(), transform)
                        .recording()?;
                }
            }
            if let Some(clip) = active_clip {
                self.end_clip(ctx, clip).recording()?;
            }

            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props.base.remove_dirty(Self::SCENE_DIRTY);
            Recording::Continue(())
        })
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove(self.id())?;
        Ok(())
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove_events(self.id())?;
        Ok(())
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove_animations(self.id())?;
        Ok(())
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        super::geometry::contains_box(self, pos, super::geometry::BoxEdges::HalfOpen)
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        super::geometry::hit_test_leaf(self, result, pos, clip_region)
    }
}

impl CanvasLayersView {
    fn begin_clip(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        clip: CanvasLayerClip,
        world: Affine,
    ) -> crate::errors::Result<()> {
        let transform = ctx.transform_drag_preview_affine(world);
        let [a, b, c, d, e, f] = transform.as_coeffs();
        let revision = self
            .clip_revisions
            .entry(clip.id)
            .or_insert_with(RetainedLayerRevision::new)
            .update([
                (clip.bounds.x0 as f32).to_bits(),
                (clip.bounds.y0 as f32).to_bits(),
                (clip.bounds.x1 as f32).to_bits(),
                (clip.bounds.y1 as f32).to_bits(),
                (a as f32).to_bits(),
                (b as f32).to_bits(),
                (c as f32).to_bits(),
                (d as f32).to_bits(),
                (e as f32).to_bits(),
                (f as f32).to_bits(),
            ]);
        let sdf = Sdf::Rect(SdfRect {
            start: Point::new(clip.bounds.x0, clip.bounds.y0),
            end: Point::new(clip.bounds.x1, clip.bounds.y1),
            radius: Radius::ZERO,
        });
        let id = self.id().retained(clip.id.get());
        if !ctx.begin_retained_layer(
            id,
            revision,
            RetainedLayerDescriptor::ClipSdf { sdf, transform },
        )? && !ctx
            .target_canvas
            .push_clip_sdf_layer_transformed(sdf, transform)
        {
            return Err(crate::errors::AppError::InvalidTransform { id: self.id() });
        }
        Ok(())
    }

    fn end_clip(
        &self,
        ctx: &mut RenderCtx<'_>,
        clip: CanvasLayerClip,
    ) -> crate::errors::Result<()> {
        if !ctx.end_retained_layer(self.id().retained(clip.id.get()))? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u32) -> CanvasLayerId {
        CanvasLayerId::new(value).unwrap()
    }

    #[test]
    fn zero_is_not_a_valid_retained_layer_slot() {
        assert_eq!(CanvasLayerId::new(0), None);
        assert_eq!(id(7).get(), 7);
    }

    #[test]
    fn a_layered_scene_rejects_duplicate_retained_identities() {
        let result = CanvasLayersScene::try_new([
            CanvasLayer::new(id(3), CanvasScene::default()),
            CanvasLayer::new(id(3), CanvasScene::default()),
        ]);
        assert_eq!(
            result.err().unwrap(),
            CanvasLayersSceneError::DuplicateLayerId(id(3))
        );
    }

    #[test]
    fn cloned_scenes_preserve_painter_identity_for_transform_only_updates() {
        let scene = CanvasScene::default();
        assert!(scene.same_painter(&scene.clone()));
        assert!(!scene.same_painter(&CanvasScene::default()));
    }

    #[test]
    fn shared_clips_must_be_contiguous_and_use_a_distinct_identity() {
        let clip = CanvasLayerClip::new(id(9), Rect::new(0.0, 0.0, 20.0, 20.0));
        let conflict = CanvasLayersScene::try_new([
            CanvasLayer::new(id(9), CanvasScene::default()),
            CanvasLayer::new(id(2), CanvasScene::default()).clip(clip),
        ]);
        assert_eq!(
            conflict.err().unwrap(),
            CanvasLayersSceneError::ClipIdConflictsWithLayer(id(9))
        );

        let discontiguous = CanvasLayersScene::try_new([
            CanvasLayer::new(id(1), CanvasScene::default()).clip(clip),
            CanvasLayer::new(id(2), CanvasScene::default()),
            CanvasLayer::new(id(3), CanvasScene::default()).clip(clip),
        ]);
        assert_eq!(
            discontiguous.err().unwrap(),
            CanvasLayersSceneError::DiscontiguousClip(id(9))
        );
    }

    #[test]
    fn failed_layer_recording_keeps_the_previous_painter_identity_for_retry() {
        let previous = CanvasScene::default();
        let mut cache = LayerCache {
            source: previous.clone(),
            scene: CachedScene::new(1.0),
        };
        let mut fonts = TextFontSystem::new();
        let mut text = TextContext::new();
        rebuild_layer_cache(
            &mut cache, &previous, 20.0, 10.0, 1.0, &mut fonts, &mut text,
        )
        .unwrap();
        let failing =
            CanvasScene::new(|_, _| Err(anyhow::anyhow!("layer recording rejected").into()));

        assert!(
            rebuild_layer_cache(&mut cache, &failing, 20.0, 10.0, 1.0, &mut fonts, &mut text)
                .is_err()
        );
        assert!(cache.source.same_painter(&previous));
        assert!(!cache.source.same_painter(&failing));
    }
}
