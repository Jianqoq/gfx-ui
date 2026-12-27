#[cfg(test)]
mod defaults_tests;
#[cfg(test)]
mod intrinsic_tests;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod sizing_tests;
mod style;

use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::{rc::Rc, sync::Arc};
pub(crate) use style::SvgStyleRegistry;
pub use style::{SvgChildPlacement, SvgDescendantDefaults, SvgDescendantStyle};

use crate::errors::AppError;
use crate::interaction::{PointerEvents, spatial_index::ClipRegion};

use crate::rendering::backend::{
    SvgOptions,
    kurbo::{Affine, Rect},
};
use crate::var::{VarCellArg, VariableCell};
use crate::{
    Color,
    build::SceneInfo,
    core::RenderCtx,
    elements::{
        base::ElementBase,
        build::{BuildContext, Widget},
        scene_cache::CachedScene,
    },
    ids::ElementId,
    layout::{
        layout::StyleExt,
        layout_style::Style,
        measure::{MeasureContext, project_natural_aspect},
    },
    scene::scene_ctx::SceneCtx,
    utils::{
        flags::{common::CommonFlag, flag::Flag},
        scene::update_scene_with_offset,
        state::handle_cell_arg,
    },
};

// Quarter-pixel flattening can remove visible area from a subpixel stroke and its round caps.
const SVG_CURVE_TOLERANCE: f64 = 0.05;

/// A validated, shareable SVG document. Parse all candidate assets before committing a reconfiguration.
#[derive(Clone)]
pub struct SvgDocument {
    source: Arc<str>,
    tree: Arc<usvg::Tree>,
    current_color: Color,
}
impl SvgDocument {
    pub fn parse(source: &str, current_color: Color) -> crate::errors::Result<Self> {
        Ok(Self {
            source: Arc::from(source),
            tree: Arc::new(parse_svg(source, current_color)?),
            current_color,
        })
    }
}

/// Scalable vector graphic rendered from SVG source.
/// Pixel snapping aligns its viewport origin without changing authored paths or stroke widths.
#[derive(macros::WidgetTrace)]
pub struct Svg {
    id: ElementId,
    props: SvgProps,
    source: Option<Arc<str>>,
    current_color: VariableCell<Color>,
    color_reading: Option<crate::text::TextColorReading>,
    color_mode: ColorMode,
    scope: style::Scope,
    tree: Option<Arc<usvg::Tree>>,
    cached_scene: CachedScene,
    style: Style,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorMode {
    Scoped,
    Inherited,
    Explicit,
}

pub(crate) struct SvgProps {
    pub(crate) base: ElementBase,
    pub(crate) view_box: Option<VariableCell<Rect>>,
}
impl Svg {
    /// Withdraw the authored flex-shrink declaration and resume containing SVG defaults.
    /// The replaced reactive source is retired; leaving the scope restores native shrink=1.
    pub fn inherit_flex_shrink(&mut self) -> &mut Self {
        if self.style.flex_shrink_declared {
            self.style.flex_shrink_declared = false;
            self.style.flex_shrink.set_value(1.0);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
            self.props.base.request_redraw();
        }
        self
    }

    /// Complete SVG document source.
    pub fn data(&mut self, data: &str) -> crate::errors::Result<()> {
        self.document(SvgDocument::parse(data, self.current_color.get())?);
        Ok(())
    }

    /// Commit a previously validated document without replacing the currentColor binding.
    pub fn document(&mut self, document: SvgDocument) -> &mut Self {
        let intrinsic_changed =
            self.tree.as_ref().map(|tree| tree.size()) != Some(document.tree.size());
        let width = document.tree.size().width() as f64;
        let height = document.tree.size().height() as f64;
        self.props.view_box = Some(Rect::new(0.0, 0.0, width, height).into());
        self.source = Some(document.source);
        self.tree = Some(document.tree);
        if document.current_color == self.current_color.get() {
            self.props.base.remove_dirty(Svg::COLOR_DIRTY);
        } else {
            self.props.base.add_dirty(Svg::COLOR_DIRTY);
        }
        if intrinsic_changed {
            self.props.base.add_dirty(Self::INTRINSIC_DIRTY);
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        }
        self.props.base.add_dirty(Svg::DATA_DIRTY);
        // Dirty paint alone does not wake an otherwise idle native window.
        self.props.base.request_redraw();
        self
    }

    /// Resolve SVG currentColor from the owner's native text-color declarations.
    /// An explicit current_color call ends inheritance; opting in again retires its old binding.
    /// No declaration (or a native non-solid brush, which is not a CSS color) uses SVG's black default.
    pub fn inherit_current_color(
        &mut self,
        ctx: &mut BuildContext,
    ) -> crate::errors::Result<&mut Self> {
        self.read_inherited_color(ctx)?;
        self.color_mode = ColorMode::Inherited;
        Ok(self)
    }

    fn inherits_color(&self) -> bool {
        match self.color_mode {
            ColorMode::Scoped => self.scope.style.inherit_current_color,
            ColorMode::Inherited => true,
            ColorMode::Explicit => false,
        }
    }

    fn read_inherited_color(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        let id = self.id();
        let reading = match &mut self.color_reading {
            Some(reading) => {
                reading.prepare(ctx)?;
                reading
            }
            slot @ None => slot
                .insert(ctx.text_color_reader(id, crate::text::TextColorScope::SelfAndAncestors)?),
        };
        let color = match reading.source().get_ref().as_ref() {
            Some(crate::Brush::Solid(color)) => *color,
            _ => Color::BLACK,
        };
        let changed = self.current_color.get() != color;
        if self.color_mode == ColorMode::Explicit {
            self.current_color.set_value(color);
        } else if changed {
            self.current_color.replace_local(color);
        }
        if changed {
            self.props.base.add_dirty(Self::COLOR_DIRTY);
        }
        Ok(())
    }

    /// Sets the explicit SVG `currentColor` value.
    ///
    /// SVG assets that use `fill="currentColor"` or `stroke="currentColor"` can bind this to a
    /// semantic theme token. The parsed tree is rebuilt only when that token changes; layout and
    /// the source document remain unchanged.
    pub fn current_color<'a>(&mut self, color: impl Into<VarCellArg<'a, Color>>) -> &mut Self {
        self.color_reading.take();
        self.color_mode = ColorMode::Explicit;
        handle_cell_arg(
            self.id(),
            &mut self.current_color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Svg::COLOR_DIRTY,
            color,
        );
        self
    }
}

impl Svg {
    pub(crate) const DATA_DIRTY: Flag = Flag::new(3);
    pub(crate) const COLOR_DIRTY: Flag = Flag::new(4);
    const INTRINSIC_DIRTY: Flag = Flag::new(5);

    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.props
            .base
            .set_transform(self.id(), Svg::POSITION_DIRTY, transform);
        self
    }
}

impl StyleExt for Svg {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Svg {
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
    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id)?;
        Ok(())
    }
    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_events(self.id())?;
        Ok(())
    }
    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_animations(self.id())?;
        Ok(())
    }

    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let style = Style::default();
            let id = build_context.tree.new_svg_leaf(style.clone())?;
            let mut base = ElementBase::default();
            base.set_redraw_signal(Rc::clone(build_context.redraw_signal));
            base.pixel_snap =
                super::pixel_snap::PixelSnapPolicy::Static(build_context.scene.pixel_align);
            let props = SvgProps {
                base,
                view_box: None,
            };
            Ok(Box::new(Svg {
                props,
                id,
                style,
                source: None,
                current_color: Color::BLACK.into(),
                color_reading: None,
                color_mode: ColorMode::Scoped,
                scope: style::Scope::default(),
                tree: None,
                cached_scene: CachedScene::new(build_context.scale_factor),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        let old = self.scope.style;
        let previous_placement = self.scope.placement;
        let previous_defaults = self.scope.descendants;
        let previous_pointer = self.pointer_events();
        let inherited_color = self.inherits_color();
        self.scope.prepare(build_context, self.id)?;
        self.parent_visible(parent_visible && !self.scope.hidden);
        let style = self.scope.style;
        let placement = self.scope.placement;
        let defaults = self.scope.descendants;
        if old.direct_size != style.direct_size
            || defaults.layout_changed(previous_defaults)
            || placement.layout_changed(previous_placement)
        {
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        }
        if previous_pointer != self.pointer_events() {
            self.props.base.add_common_dirty(CommonFlag::POINTER_DIRTY);
            self.props.base.request_redraw();
        }
        if self.inherits_color() {
            self.read_inherited_color(build_context)?;
        } else if inherited_color {
            if let Some(reading) = &self.color_reading {
                reading.suspend();
            }
            if self.current_color.get() != Color::BLACK {
                self.current_color.replace_local(Color::BLACK);
                self.props.base.add_dirty(Self::COLOR_DIRTY);
            }
        }
        if self.props.base.is_dirty(Self::INTRINSIC_DIRTY) {
            let size = self
                .tree
                .as_ref()
                .ok_or(AppError::SvgViewBoxNotSet { id: self.id() })?
                .size();
            // Root fix: parsed SVGs previously had no measurement context and collapsed to zero.
            build_context.tree.set_node_context(
                self.id(),
                Some(MeasureContext::Replaced(taffy::Size {
                    width: size.width(),
                    height: size.height(),
                })),
            )?;
            self.props.base.remove_dirty(Self::INTRINSIC_DIRTY);
        }
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            build_context
                .tree
                .set_projected_widget_style(self.id(), &self.style, |layout| {
                    placement.project(layout);
                    defaults.project(layout, self.style.flex_shrink_declared);
                    if let Some([width, height]) = style.direct_size {
                        layout.size = taffy::Size {
                            width: taffy::Dimension::length(width),
                            height: taffy::Dimension::length(height),
                        };
                    }
                    if let Some(tree) = &self.tree {
                        let size = tree.size();
                        project_natural_aspect(
                            layout,
                            taffy::Size {
                                width: size.width(),
                                height: size.height(),
                            },
                        );
                    }
                })?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        let offset = self.scope.placement.paint_offset;
        update_scene_with_offset(ctx, self, offset)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let clips = self.get_base().positioning_clips.clone();
        ctx.with_positioning_clips(clips.as_deref(), |ctx| {
            if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY)
                || (self.inherits_color()
                    && self
                        .color_reading
                        .as_ref()
                        .is_some_and(crate::text::TextColorReading::is_pending))
            {
                return Recording::Break(RecordingStop::Retry(
                    crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                        widget: "Svg",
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
            let Some(options) = local_svg_options(self.id(), &self.props).recording()? else {
                return Recording::Continue(());
            };
            if self.props.base.is_dirty(Self::COLOR_DIRTY)
                && let Some(source) = self.source.as_deref()
            {
                self.tree = Some(Arc::new(
                    parse_svg(source, self.current_color.get()).recording()?,
                ));
            }
            let base = &self.props.base;
            let plan = if self.scope.layout_pixel_grid {
                base.layout_pixel_plan(self.id(), ctx.pixel_snap_allowed())
            } else {
                base.paint_plan_for_context(self.id(), ctx)
            }
            .recording()?;
            // Fit placement, not document geometry: a 2-unit stroke scaled from 24 to 16
            // must remain 4/3 pixels, rather than being rewritten to a 1-pixel UI glyph.
            // The local scene is independent of origin fitting and ancestor zoom.
            let needs_rebuild = !self
                .cached_scene
                .is_ready_for(ctx.target_canvas.scale_factor())
                || self
                    .props
                    .base
                    .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
                || self
                    .props
                    .base
                    .is_dirty(Self::DATA_DIRTY | Self::COLOR_DIRTY);

            if needs_rebuild {
                let tree = self
                    .tree
                    .as_ref()
                    .ok_or(AppError::SvgViewBoxNotSet { id: self.id() })
                    .recording()?;
                let (w, h) = self.props.base.get_size();
                self.cached_scene
                    .rebuild_with_size(w, h, ctx.target_canvas.scale_factor(), |scene| {
                        scene.push_svg_with_options(tree, options)?;
                        Ok(())
                    })
                    .recording()?;
                self.props
                    .base
                    .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
                self.props
                    .base
                    .remove_dirty(Self::DATA_DIRTY | Self::COLOR_DIRTY);
            }
            self.cached_scene
                .prepared(ctx.target_canvas.scale_factor())
                .recording()?
                .append_to_transform(ctx, self.id(), plan.transform)
                .recording()?;
            Recording::Continue(())
        })
    }
    fn pointer_events(&self) -> PointerEvents {
        let authored = self.get_base().pointer_events();
        if authored == PointerEvents::Inherit {
            self.scope
                .style
                .direct_pointer_events
                .or(self.scope.descendants.pointer_events)
                .unwrap_or(authored)
        } else {
            authored
        }
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.box_hit_test(pos)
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

fn parse_svg(data: &str, current_color: Color) -> crate::errors::Result<usvg::Tree> {
    let options = usvg::Options {
        style_sheet: Some(format!(
            "svg {{ color: rgba({}, {}, {}, {}); }}",
            current_color.r,
            current_color.g,
            current_color.b,
            f32::from(current_color.a) / 255.0
        )),
        ..Default::default()
    };
    Ok(usvg::Tree::from_str(
        data,
        &options,
        &usvg::Resolvers::default(),
    )?)
}

fn local_svg_options(id: ElementId, props: &SvgProps) -> crate::errors::Result<Option<SvgOptions>> {
    // Root fix: display:none descendants have zero layout bounds. Identity scaling would
    // paint their intrinsic SVG at the parent's origin, stacking hidden category icons.
    if props.base.width <= 0.0 || props.base.height <= 0.0 {
        return Ok(None);
    }
    if let Some(view_box) = props.view_box.as_ref().map(VariableCell::get) {
        let svg_w = view_box.width();
        let svg_h = view_box.height();
        let s_w = (props.base.width as f64) / svg_w;
        let s_h = (props.base.height as f64) / svg_h;
        let scale = s_w.min(s_h);
        let scaled_w = svg_w * scale;
        let scaled_h = svg_h * scale;
        let offset_x = (props.base.width as f64 - scaled_w) / 2.0;
        let offset_y = (props.base.height as f64 - scaled_h) / 2.0;
        let transform = Affine::translate((offset_x, offset_y))
            * Affine::scale(scale)
            * Affine::translate((-view_box.x0, -view_box.y0));
        Ok(Some(SvgOptions {
            tolerance: SVG_CURVE_TOLERANCE,
            transform,
            pixel_grid: None,
        }))
    } else {
        Err(AppError::SvgViewBoxNotSet { id })
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn pixel_snap_policy_change_invalidates_paint_and_requests_one_redraw() {
        crate::testing::with_build_context(|ctx| {
            let mut icon = Svg::build(ctx).unwrap();
            assert!(!icon.get_base().pixel_snap_enabled());
            icon.props.base.remove_common_dirty(Svg::POSITION_DIRTY);
            icon.props.base.get_redraw_signal().set(false);
            icon.pixel_snap(true);
            assert!(icon.props.base.is_common_dirty(Svg::POSITION_DIRTY));
            assert!(icon.props.base.get_redraw_signal().get());
            icon.props.base.remove_common_dirty(Svg::POSITION_DIRTY);
            icon.props.base.get_redraw_signal().set(false);
            icon.pixel_snap(true);
            assert!(!icon.props.base.is_common_dirty(Svg::POSITION_DIRTY));
            assert!(!icon.props.base.get_redraw_signal().get());
        });
    }
    use crate::{build::Widget, testing::with_build_context, var::StateCell};

    use super::*;

    const CURRENT_COLOR_ICON: &str = r#"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg"><path d="M2 2h16v16H2z" fill="currentColor"/></svg>"#;

    #[test]
    fn zero_area_svg_has_no_render_options_instead_of_painting_its_intrinsic_size() {
        with_build_context(|ctx| {
            let mut svg = Svg::build(ctx).unwrap();
            svg.data(CURRENT_COLOR_ICON).unwrap();
            for (width, height) in [(0.0, 20.0), (20.0, 0.0), (0.0, 0.0)] {
                svg.props.base.width = width;
                svg.props.base.height = height;
                assert!(local_svg_options(svg.id(), &svg.props).unwrap().is_none());
            }
            svg.props.base.width = 20.0;
            svg.props.base.height = 20.0;
            assert!(local_svg_options(svg.id(), &svg.props).unwrap().is_some());
        });
    }

    #[test]
    fn preparsed_documents_commit_without_losing_live_color_bindings() {
        with_build_context(|ctx| {
            let mut svg = Svg::build(ctx).unwrap();
            let color = StateCell::new(Color::BLACK);
            svg.current_color(&color);
            let document = SvgDocument::parse(CURRENT_COLOR_ICON, color.get_val()).unwrap();
            svg.document(document);
            assert!(!svg.props.base.is_dirty(Svg::COLOR_DIRTY));
            let source = svg.source.clone();
            assert!(SvgDocument::parse("not an svg", Color::WHITE).is_err());
            assert_eq!(svg.source, source);
            color.set(Color::WHITE);
            assert!(svg.props.base.is_dirty(Svg::COLOR_DIRTY));
            let document = SvgDocument::parse(CURRENT_COLOR_ICON, Color::WHITE).unwrap();
            svg.document(document);
            assert!(!svg.props.base.is_dirty(Svg::COLOR_DIRTY));
        });
    }

    #[test]
    fn scoped_svg_layout_and_hit_defaults_follow_the_direct_parent() {
        use crate::elements::Rect;
        use taffy::Dimension;
        let px = Dimension::length;
        with_build_context(|ctx| {
            let parent = Rect::build(ctx).unwrap();
            let wrapper = Rect::build(ctx).unwrap();
            let mut svg = Svg::build(ctx).unwrap();
            ctx.tree.add_child(parent.id(), wrapper.id()).unwrap();
            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            let authored_width = StateCell::new(px(24.0));
            svg.width(&authored_width).height(px(16.0));
            let rule = SvgDescendantStyle {
                direct_size: Some([12.0, 12.0]),
                direct_pointer_events: Some(PointerEvents::None),
                ..Default::default()
            };
            ctx.provide_svg_descendant_style(parent.id(), rule).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            let size = |ctx: &BuildContext, id| ctx.tree.node(id).unwrap().style().size;
            assert_eq!(size(ctx, svg.id()).width, px(12.0));
            assert_eq!(size(ctx, svg.id()).height, px(12.0));
            assert_eq!(svg.pointer_events(), PointerEvents::None);
            assert_eq!(
                svg.interaction_handle().pointer_events(),
                PointerEvents::Inherit
            );

            assert!(
                ctx.provide_svg_descendant_style(
                    parent.id(),
                    SvgDescendantStyle {
                        direct_size: Some([f32::NAN, 4.0]),
                        ..rule
                    },
                )
                .is_err()
            );
            authored_width.set(px(26.0));
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(size(ctx, svg.id()).width, px(12.0));
            svg.interaction_handle()
                .set_pointer_events(PointerEvents::Auto);
            assert_eq!(svg.pointer_events(), PointerEvents::Auto);

            ctx.tree.add_child(wrapper.id(), svg.id()).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(size(ctx, svg.id()).width, px(26.0));
            assert_eq!(size(ctx, svg.id()).height, px(16.0));
            assert_eq!(svg.pointer_events(), PointerEvents::Auto);
            svg.interaction_handle()
                .set_pointer_events(PointerEvents::Inherit);
            assert_eq!(svg.pointer_events(), PointerEvents::Inherit);

            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(size(ctx, svg.id()).width, px(12.0));
            ctx.provide_svg_descendant_style(parent.id(), SvgDescendantStyle::default())
                .unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(size(ctx, svg.id()).width, px(26.0));
            assert_eq!(svg.pointer_events(), PointerEvents::Inherit);
        });
    }

    #[test]
    fn direct_svg_display_rule_retires_on_reparent_without_overwriting_authored_visibility() {
        use crate::elements::Rect;
        use taffy::Display;
        with_build_context(|ctx| {
            let parent = Rect::build(ctx).unwrap();
            let wrapper = Rect::build(ctx).unwrap();
            let mut svg = Svg::build(ctx).unwrap();
            svg.data(CURRENT_COLOR_ICON).unwrap();
            ctx.tree.add_child(parent.id(), wrapper.id()).unwrap();
            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            let id = svg.id();
            let display = |ctx: &BuildContext| ctx.tree.node(id).unwrap().style().display;
            assert!(svg.before_compute_layout(ctx, true).unwrap());
            let ordinary_display = display(ctx);
            ctx.provide_svg_direct_children_hidden(parent.id(), true)
                .unwrap();
            assert!(!svg.before_compute_layout(ctx, true).unwrap());
            assert_eq!(display(ctx), Display::None);

            ctx.tree.add_child(wrapper.id(), svg.id()).unwrap();
            assert!(svg.before_compute_layout(ctx, true).unwrap());
            assert_eq!(display(ctx), ordinary_display);

            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            assert!(!svg.before_compute_layout(ctx, true).unwrap());
            svg.visible(false);
            ctx.provide_svg_direct_children_hidden(parent.id(), false)
                .unwrap();
            assert!(!svg.before_compute_layout(ctx, true).unwrap());
            svg.visible(true);
            assert!(svg.before_compute_layout(ctx, true).unwrap());
            assert_eq!(display(ctx), ordinary_display);
        });
    }

    #[test]
    fn scoped_svg_color_follows_the_nearest_text_style_and_retires_on_exit() {
        use crate::{Brush, elements::Rect, text::TextStyle, var::State};
        with_build_context(|ctx| {
            let parent = Rect::build(ctx).unwrap();
            let wrapper = Rect::build(ctx).unwrap();
            let outside = Rect::build(ctx).unwrap();
            let mut svg = Svg::build(ctx).unwrap();
            ctx.tree.add_child(parent.id(), wrapper.id()).unwrap();
            ctx.tree.add_child(wrapper.id(), svg.id()).unwrap();
            let decl = |color| TextStyle {
                color: Some(Brush::Solid(color)),
                ..Default::default()
            };
            ctx.provide_text_style(parent.id(), decl(Color::WHITE))
                .unwrap();
            let near = State::new(decl(Color::rgb(9, 25, 170)));
            ctx.provide_text_style(wrapper.id(), &near).unwrap();
            ctx.provide_svg_descendant_style(
                parent.id(),
                SvgDescendantStyle {
                    inherit_current_color: true,
                    ..Default::default()
                },
            )
            .unwrap();
            svg.data(CURRENT_COLOR_ICON).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::rgb(9, 25, 170));

            svg.props.base.remove_dirty(Svg::COLOR_DIRTY);
            near.set(decl(Color::rgb(41, 80, 22)));
            svg.before_compute_layout(ctx, true).unwrap();
            assert!(svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            assert!(!svg.get_base().is_common_dirty(Svg::LAYOUT_DIRTY));

            ctx.tree.add_child(outside.id(), svg.id()).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::BLACK);
            ctx.redraw_signal.set(false);
            near.set(decl(Color::rgb(131, 51, 12)));
            assert!(!ctx.redraw_signal.get());

            ctx.tree.add_child(wrapper.id(), svg.id()).unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::rgb(131, 51, 12));
            svg.current_color(Color::WHITE);
            near.set(decl(Color::BLACK));
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::WHITE);
        });
    }

    #[test]
    fn current_color_is_resolved_during_svg_parsing() {
        let tree = parse_svg(CURRENT_COLOR_ICON, Color::rgb(220, 228, 239)).unwrap();
        let usvg::Node::Path(path) = &tree.root().children()[0] else {
            panic!("expected one path")
        };
        assert_eq!(
            path.fill().map(usvg::Fill::paint),
            Some(&usvg::Paint::Color(usvg::Color::new_rgb(220, 228, 239)))
        );
    }

    #[test]
    fn current_color_preserves_authored_alpha() {
        let tree = parse_svg(CURRENT_COLOR_ICON, Color::rgba(220, 228, 239, 0.5)).unwrap();
        let usvg::Node::Path(path) = &tree.root().children()[0] else {
            panic!("expected one path")
        };
        assert!((path.fill().unwrap().opacity().get() - 0.5).abs() < 0.01);
    }

    #[test]
    fn authored_non_current_colors_are_not_overridden() {
        let tree = parse_svg(
            r##"<svg width="20" height="20" xmlns="http://www.w3.org/2000/svg"><path d="M0 0h20v20H0z" fill="#2568F5"/></svg>"##,
            Color::WHITE,
        )
        .unwrap();
        let usvg::Node::Path(path) = &tree.root().children()[0] else {
            panic!("expected one path")
        };
        assert_eq!(
            path.fill().map(usvg::Fill::paint),
            Some(&usvg::Paint::Color(usvg::Color::new_rgb(37, 104, 245)))
        );
    }

    #[test]
    fn reactive_current_color_marks_only_the_svg_paint_cache_dirty() {
        with_build_context(|ctx| {
            let color = StateCell::new(Color::rgb(26, 32, 42));
            let mut svg = Svg::build(ctx).unwrap();
            svg.current_color(&color);
            svg.data(CURRENT_COLOR_ICON).unwrap();
            assert!(!svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            let layout_was_dirty = svg.get_base().is_common_dirty(Svg::LAYOUT_DIRTY);

            color.set(Color::rgb(236, 241, 248));
            assert!(svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            assert_eq!(
                svg.get_base().is_common_dirty(Svg::LAYOUT_DIRTY),
                layout_was_dirty
            );
        });
    }
    #[test]
    fn current_color_can_follow_native_ancestors_without_layout_invalidation() {
        use crate::{Brush, elements::Rect, text::TextStyle, var::State};
        with_build_context(|ctx| {
            let parent = Rect::build(ctx).unwrap();
            let mut svg = Svg::build(ctx).unwrap();
            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            let color = State::new(TextStyle {
                color: Some(Brush::Solid(Color::rgb(180, 30, 40))),
                ..Default::default()
            });
            ctx.provide_text_style(parent.id(), &color).unwrap();
            svg.data(CURRENT_COLOR_ICON).unwrap();
            svg.inherit_current_color(ctx).unwrap();
            assert_eq!(svg.current_color.get(), Color::rgb(180, 30, 40));
            svg.before_compute_layout(ctx, true).unwrap();
            svg.props.base.remove_dirty(Svg::COLOR_DIRTY);
            let layout = svg.get_base().is_common_dirty(Svg::LAYOUT_DIRTY);
            color.update(|s| s.color = Some(Brush::Solid(Color::rgb(10, 100, 200))));
            assert!(svg.color_reading.as_ref().unwrap().is_pending());
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::rgb(10, 100, 200));
            assert!(svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            assert_eq!(svg.get_base().is_common_dirty(Svg::LAYOUT_DIRTY), layout);
            ctx.provide_text_style(
                svg.id(),
                TextStyle {
                    color: Some(Brush::Solid(Color::WHITE)),
                    ..Default::default()
                },
            )
            .unwrap();
            svg.before_compute_layout(ctx, true).unwrap();
            assert_eq!(svg.current_color.get(), Color::WHITE);
        });
    }
    #[test]
    fn explicit_and_inherited_svg_color_modes_retire_each_others_subscriptions() {
        use crate::{Brush, elements::Rect, text::TextStyle, var::State};
        with_build_context(|ctx| {
            let parent = Rect::build(ctx).unwrap();
            let mut svg = Svg::build(ctx).unwrap();
            ctx.tree.add_child(parent.id(), svg.id()).unwrap();
            let inherited = State::new(TextStyle {
                color: Some(Brush::Solid(Color::WHITE)),
                ..Default::default()
            });
            ctx.provide_text_style(parent.id(), &inherited).unwrap();
            svg.inherit_current_color(ctx).unwrap();
            let explicit = StateCell::new(Color::rgb(20, 40, 60));
            svg.current_color(&explicit);
            assert!(svg.color_reading.is_none());
            svg.props.base.remove_dirty(Svg::COLOR_DIRTY);
            ctx.redraw_signal.set(false);
            inherited.update(|s| s.color = Some(Brush::Solid(Color::BLACK)));
            assert!(!ctx.redraw_signal.get());
            svg.inherit_current_color(ctx).unwrap();
            assert_eq!(svg.current_color.get(), Color::BLACK);
            svg.props.base.remove_dirty(Svg::COLOR_DIRTY);
            ctx.redraw_signal.set(false);
            explicit.set(Color::WHITE);
            assert!(!svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            assert!(!ctx.redraw_signal.get());
        });
    }
    #[test]
    fn returning_to_inherited_default_invalidates_the_previously_parsed_explicit_color() {
        with_build_context(|ctx| {
            let mut svg = Svg::build(ctx).unwrap();
            svg.current_color(Color::WHITE);
            svg.data(CURRENT_COLOR_ICON).unwrap();
            assert!(!svg.get_base().is_dirty(Svg::COLOR_DIRTY));
            svg.inherit_current_color(ctx).unwrap();
            assert_eq!(svg.current_color.get(), Color::BLACK);
            assert!(
                svg.get_base().is_dirty(Svg::COLOR_DIRTY),
                "inheritance kept the parsed explicit-color tree"
            );
        });
    }
}
