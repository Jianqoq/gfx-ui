use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::rc::Rc;

use crate::{
    Brush,
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::{base::ElementBase, scene_cache::CachedScene},
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{Style, StyleExt},
    rendering::{
        backend::{Canvas, TextContext, TextFontSystem},
        image_registry::ImageRegistry,
    },
    scene::scene_ctx::SceneCtx,
    utils::{brush::sync_image_brush, flags::flag::Flag, scene::update_scene, state::handle_arg},
    var::{VarArg, Variable},
};

/// Logical extent and renderer scale supplied to a [`CanvasScene`] build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasMetrics {
    pub width: f32,
    pub height: f32,
    pub scale_factor: f32,
}

type CanvasPainter = dyn Fn(
    &mut Canvas,
    CanvasMetrics,
    &mut TextFontSystem,
    &mut TextContext,
) -> crate::errors::Result<()>;

/// Resource-independent retained Canvas recording used by [`CanvasView`].
///
/// The callback runs only when the scene binding, committed extent, or renderer scale changes.
/// Applications publish a new value through `State<CanvasScene>` when model-dependent draws need
/// rebuilding. Large dynamic visualizations should split stable content into multiple CanvasViews
/// so position-only motion remains a retained-node transform rather than a scene rebuild.
#[derive(Clone)]
pub struct CanvasScene {
    painter: Rc<CanvasPainter>,
    images: Rc<[Brush]>,
}

impl CanvasScene {
    pub fn new(
        painter: impl Fn(&mut Canvas, CanvasMetrics) -> crate::errors::Result<()> + 'static,
    ) -> Self {
        Self::with_text(move |canvas, metrics, _, _| painter(canvas, metrics))
    }

    /// Records with the current window's font system and rendering glyph cache.
    /// Use these borrowed resources for DPI-aware text measurement and layout so measurement
    /// and later atlas preparation reuse the same glyph pixels. Do not retain either borrow.
    pub fn with_text(
        painter: impl Fn(
            &mut Canvas,
            CanvasMetrics,
            &mut TextFontSystem,
            &mut TextContext,
        ) -> crate::errors::Result<()>
        + 'static,
    ) -> Self {
        Self {
            painter: Rc::new(painter),
            images: Rc::from([]),
        }
    }

    /// Retain the image brushes referenced by this scene and prepare their resources before
    /// appending the recording. Cached recordings also register these images on a fresh renderer.
    pub fn with_image_brushes(mut self, brushes: impl IntoIterator<Item = Brush>) -> Self {
        self.images = brushes
            .into_iter()
            .filter(|brush| matches!(brush, Brush::Image(_)))
            .collect();
        self
    }

    pub(super) fn sync_images(
        &self,
        renderer: &mut dyn ImageRegistry,
    ) -> crate::errors::Result<()> {
        for image in &*self.images {
            sync_image_brush(renderer, image)?;
        }
        Ok(())
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas,
        metrics: CanvasMetrics,
        fonts: &mut TextFontSystem,
        text: &mut TextContext,
    ) -> crate::errors::Result<()> {
        (self.painter)(canvas, metrics, fonts, text)
    }

    pub(super) fn same_painter(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.painter, &other.painter)
            && (Rc::ptr_eq(&self.images, &other.images) || self.images == other.images)
    }
}

impl Default for CanvasScene {
    fn default() -> Self {
        Self::new(|_, _| Ok(()))
    }
}

struct CanvasViewProps {
    scene: Variable<CanvasScene>,
    base: ElementBase,
}

impl Default for CanvasViewProps {
    fn default() -> Self {
        Self {
            scene: CanvasScene::default().into(),
            base: ElementBase::default(),
        }
    }
}

/// A retained Tileink Canvas leaf for application-defined vector scenes.
///
/// `CanvasView` owns sizing, DPI rebuilds, retained-scene replacement, and hit testing. The scene
/// callback owns only ordered Canvas draws and must not mutate widget state.
#[derive(macros::WidgetTrace)]
pub struct CanvasView {
    id: ElementId,
    style: Style,
    props: CanvasViewProps,
    cached_scene: CachedScene,
}

impl CanvasView {
    const SCENE_DIRTY: Flag = Flag::new(0);

    pub fn scene<'a>(&mut self, scene: impl Into<VarArg<'a, CanvasScene>>) -> &mut Self {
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

impl StyleExt for CanvasView {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for CanvasView {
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
            let mut props = CanvasViewProps::default();
            props.base.set_redraw_signal(Rc::clone(ctx.redraw_signal));
            props.base.add_common_dirty(Self::UNINITIALIZED);
            let style = Style::default();
            let id = ctx.tree.new_leaf(style.clone())?;
            Ok(Box::new(Self {
                id,
                style,
                props,
                cached_scene: CachedScene::new(ctx.scale_factor),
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
                        widget: "CanvasView",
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
            let rebuild = !self.cached_scene.is_ready_for(scale_factor)
                || self
                    .props
                    .base
                    .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
                || self.props.base.is_dirty(Self::SCENE_DIRTY);
            if rebuild || ctx.renderer_resources_are_fresh() {
                self.props
                    .scene
                    .get()
                    .sync_images(ctx.renderer)
                    .recording()?;
            }
            if rebuild {
                let (width, height) = self.props.base.get_size();
                let metrics = CanvasMetrics {
                    width,
                    height,
                    scale_factor,
                };
                self.cached_scene
                    .rebuild_with_size(width, height, scale_factor, |canvas| {
                        self.props.scene.get().paint(
                            canvas,
                            metrics,
                            ctx.font_system,
                            ctx.text_context,
                        )
                    })
                    .recording()?;
                self.props
                    .base
                    .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
                self.props.base.remove_dirty(Self::SCENE_DIRTY);
            }

            self.cached_scene
                .prepared(ctx.target_canvas.scale_factor())
                .recording()?
                .append_to_transform(
                    ctx,
                    self.id(),
                    self.props
                        .base
                        .paint_transform_in_scope(self.id(), ctx)
                        .recording()?,
                )
                .recording()?;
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;
    use crate::rendering::backend::kurbo::Point;

    #[test]
    fn scene_receives_exact_committed_metrics() {
        let observed = Rc::new(Cell::new(None));
        let output = observed.clone();
        let scene = CanvasScene::new(move |_, metrics| {
            output.set(Some(metrics));
            Ok(())
        });
        let mut canvas = Canvas::new(320, 180, 2.0);
        let metrics = CanvasMetrics {
            width: 160.0,
            height: 90.0,
            scale_factor: 2.0,
        };

        scene
            .paint(
                &mut canvas,
                metrics,
                &mut TextFontSystem::new(),
                &mut TextContext::new(),
            )
            .unwrap();

        assert_eq!(observed.get(), Some(metrics));
    }

    #[test]
    fn text_scene_borrows_the_exact_rendering_resources() {
        let mut fonts = TextFontSystem::new();
        let mut text = TextContext::new();
        let font_address = std::ptr::from_ref(&fonts) as usize;
        let text_address = std::ptr::from_ref(&text) as usize;
        let scene = CanvasScene::with_text(move |canvas, metrics, fonts, text| {
            assert_eq!(std::ptr::from_ref(fonts) as usize, font_address);
            assert_eq!(std::ptr::from_ref(text) as usize, text_address);
            let layout = text.layout(
                fonts,
                crate::rendering::backend::TextLayoutOptions::new("B 1 @ 123.45", 12.0),
            );
            let bounds =
                text.ink_bounds_at_scale(fonts, &layout, Point::ZERO, metrics.scale_factor);
            assert!(bounds.is_some());
            canvas.push_text_layout(
                &layout,
                Point::ZERO,
                crate::rendering::backend::PaintColor::from_rgb8(0, 0, 0),
            );
            Ok(())
        });
        let mut canvas = Canvas::new(320, 180, 2.0);
        scene
            .paint(
                &mut canvas,
                CanvasMetrics {
                    width: 160.0,
                    height: 90.0,
                    scale_factor: 2.0,
                },
                &mut fonts,
                &mut text,
            )
            .unwrap();
        assert_eq!(canvas.draw_count(), 1);
    }

    #[test]
    fn canvas_image_brushes_publish_pixels_to_each_rendering_destination() {
        use crate::{
            lib::tileink::{Image, ImageKey},
            utils::brush::ImageBrush,
        };
        use std::collections::HashMap;

        #[derive(Default)]
        struct Registry(HashMap<ImageKey, Rc<Image>>);
        impl ImageRegistry for Registry {
            fn contains_image(&self, key: ImageKey) -> bool {
                self.0.contains_key(&key)
            }

            fn insert_image(&mut self, key: ImageKey, image: Rc<Image>) -> bool {
                self.0.insert(key, image).is_none()
            }
        }
        let image = ImageBrush::from_rgba8(1, 1, vec![40, 70, 90, 255]).unwrap();
        let source = CanvasScene::default();
        let scene = source.clone().with_image_brushes([
            Brush::Solid(crate::Color::TRANSPARENT),
            Brush::Image(image.clone()),
        ]);
        assert_eq!(scene.images.len(), 1);
        assert!(!source.same_painter(&scene));
        assert!(scene.same_painter(&scene.clone()));
        let mut window = Registry::default();
        scene.sync_images(&mut window).unwrap();
        let mut capture = Registry::default();
        scene.sync_images(&mut capture).unwrap();
        let key = image.key();
        assert!(Rc::ptr_eq(&window.0[&key], &capture.0[&key]));

        let replacement = image.replacing_rgba8(1, 1, vec![80, 70, 90, 255]).unwrap();
        let next = scene
            .clone()
            .with_image_brushes([Brush::Image(replacement)]);
        assert!(!next.same_painter(&scene));
        next.sync_images(&mut window).unwrap();
        assert!(!Rc::ptr_eq(&window.0[&key], &capture.0[&key]));
    }

    #[test]
    fn default_scene_is_a_valid_empty_recording() {
        let mut canvas = Canvas::new(32, 24, 1.0);
        CanvasScene::default()
            .paint(
                &mut canvas,
                CanvasMetrics {
                    width: 32.0,
                    height: 24.0,
                    scale_factor: 1.0,
                },
                &mut TextFontSystem::new(),
                &mut TextContext::new(),
            )
            .unwrap();
        assert_eq!(canvas.draw_count(), 0);
    }
}
