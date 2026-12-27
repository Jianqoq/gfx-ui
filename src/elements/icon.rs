use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::rc::Rc;

mod paint;
pub use paint::brush_to_icon_brush;
#[cfg(test)]
use paint::{draw_icon_draw_list, view_box_paint_extent};
use paint::{draw_icon_draw_list_with_brushes, runtime_brush};

use crate::{
    Color,
    build::{BuildContext, Widget},
    elements::{base::ElementBase, scene_cache::CachedScene, svg::SvgProps},
    errors::AppError,
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{layout::StyleExt, layout_style::Style},
    rendering::backend::{Canvas, kurbo::Rect},
    utils::{
        brush::{Brush, sync_image_brush},
        flags::flag::Flag,
        scene::update_scene,
        state::{handle_arg, handle_cell_arg},
    },
    var::{VarArg, VarCellArg, Variable},
};

use super::icon_model::{IconBrush, IconDrawList};

/// Cached vector icon rendered from a portable, reactive Canvas draw list.
#[derive(macros::WidgetTrace)]
pub struct Icon {
    id: ElementId,
    props: SvgProps,
    draws: Variable<IconDrawList>,
    layout: Style,
    cached_scene: CachedScene,
    runtime_brushes: Vec<Brush>,
}
impl Icon {
    const DRAW_LIST_DIRTY: Flag = Flag::new(0);
    /// Ordered portable Canvas operations rendered by this icon.
    pub fn draws<'a>(&mut self, draws: impl Into<VarArg<'a, IconDrawList>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.draws,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::DRAW_LIST_DIRTY,
            draws,
        );
        self
    }
    /// Set or reactively bind the local coordinate extent mapped into this icon's layout box.
    pub fn view_box<'a>(&mut self, view_box: impl Into<VarCellArg<'a, Rect>>) -> &mut Self {
        let dirty = self.props.base.get_common_dirty();
        let redraw = self.props.base.get_redraw_signal();
        handle_cell_arg(
            self.id(),
            self.props.view_box.get_or_insert_with(|| Rect::ZERO.into()),
            dirty,
            redraw,
            Self::SIZE_DIRTY,
            view_box,
        );
        self
    }
}

impl StyleExt for Icon {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.layout
    }

    fn style(&self) -> &Style {
        &self.layout
    }
}

impl Widget for Icon {
    fn root(&self) -> &impl Widget {
        self
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self
    }
    fn id(&self) -> crate::ids::ElementId {
        self.id
    }
    fn get_base(&self) -> &ElementBase {
        &self.props.base
    }
    fn get_base_mut(&mut self) -> &mut ElementBase {
        &mut self.props.base
    }
    fn build(build_context: &mut super::build::BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let layout = Style::default();
            let id = build_context.tree.new_leaf(layout.clone())?;
            let mut base = ElementBase::default();
            base.set_redraw_signal(Rc::clone(build_context.redraw_signal));
            base.set_pixel_snap(id, true);
            Ok(Box::new(Icon {
                props: SvgProps {
                    base,
                    view_box: None,
                },
                id,
                draws: Variable::default(),
                layout,
                cached_scene: CachedScene::new(build_context.scale_factor),
                runtime_brushes: Vec::new(),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut super::build::BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            build_context
                .tree
                .set_widget_style(self.id(), &self.layout)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(
        &mut self,
        ctx: &mut crate::app::SceneCtx<'_>,
    ) -> crate::errors::Result<super::build::SceneInfo> {
        update_scene(ctx, self)
    }

    fn render(&mut self, ctx: &mut crate::core::RenderCtx<'_>) -> Recording {
        if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY) {
            return Recording::Break(RecordingStop::Retry(
                crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                    widget: "SceneView",
                    id: self.id(),
                },
            ));
        }
        if !self.is_visible()
            || !self
                .get_base()
                .has_presentation_area(self.id())
                .recording()?
        {
            return Recording::Continue(());
        }
        let brushes_changed = self.props.base.is_common_dirty(Self::UNINITIALIZED)
            || self.props.base.is_dirty(Self::DRAW_LIST_DIRTY);
        let changed_draws = brushes_changed.then(|| self.draws.get());
        if let Some(draws) = &changed_draws {
            self.runtime_brushes = draws
                .commands()
                .iter()
                .map(|command| runtime_brush(command.brush()))
                .collect();
        }
        if icon_brushes_need_sync(brushes_changed, ctx.renderer_resources_are_fresh()) {
            for brush in &self.runtime_brushes {
                sync_image_brush(ctx.renderer, brush).recording()?;
            }
        }
        let plan = self
            .props
            .base
            .paint_plan_in_scope(
                self.id(),
                ctx.target_canvas.scale_factor(),
                ctx.pixel_snap_allowed(),
            )
            .recording()?;
        self.cached_scene
            .set_pixel_geometry(plan.grid, self.props.base.get_size());
        let needs_rebuild = !self
            .cached_scene
            .is_ready_for(ctx.target_canvas.scale_factor())
            || self
                .props
                .base
                .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
            || self.props.base.is_dirty(Self::DRAW_LIST_DIRTY);

        if needs_rebuild {
            let view_box = self
                .props
                .view_box
                .as_ref()
                .map(|view_box| view_box.get())
                .ok_or(AppError::SvgViewBoxNotSet { id: self.id() })
                .recording()?;
            let (w, h) = self.props.base.get_size();
            let draws = changed_draws.unwrap_or_else(|| self.draws.get());
            self.cached_scene
                .rebuild_with_size(w, h, ctx.target_canvas.scale_factor(), |scene| {
                    draw_icon_draw_list_with_brushes(
                        scene,
                        view_box,
                        (w, h),
                        &draws,
                        &self.runtime_brushes,
                        plan.grid,
                    )
                })
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props.base.remove_dirty(Self::DRAW_LIST_DIRTY);
        }
        // Root fix: the complete world transform includes ancestor zoom and interaction motion.
        self.cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?
            .append_to_transform(ctx, self.id(), plan.transform)
            .recording()?;
        Recording::Continue(())
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id())?;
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
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.box_hit_test(pos)
    }
    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if !self.can_target_pointer(result) {
            return Ok(false);
        }
        if !self.contains_point(pos)?
            || clip_region.is_some_and(|clip| !clip.region.contains_point(pos.0, pos.1))
        {
            return Ok(false);
        }
        result.add_for_input(
            crate::hit_test::result::HitTestEntry {
                target: self.id(),
                position: pos,
                cursor: self.get_base().get_cursor(),
            },
            self.get_base().is_enabled(),
        );
        Ok(true)
    }
}

fn icon_brushes_need_sync(brushes_changed: bool, fresh_renderer_resources: bool) -> bool {
    brushes_changed || fresh_renderer_resources
}

#[cfg(test)]
mod tests {

    #[test]
    fn pixel_snap_policy_change_invalidates_paint_and_requests_one_redraw() {
        crate::testing::with_build_context(|ctx| {
            let mut icon = Icon::build(ctx).unwrap();
            assert!(icon.get_base().pixel_snap_enabled());
            icon.props.base.remove_common_dirty(Icon::POSITION_DIRTY);
            icon.props.base.get_redraw_signal().set(false);
            icon.pixel_snap(false);
            assert!(icon.props.base.is_common_dirty(Icon::POSITION_DIRTY));
            assert!(icon.props.base.get_redraw_signal().get());
            icon.props.base.remove_common_dirty(Icon::POSITION_DIRTY);
            icon.props.base.get_redraw_signal().set(false);
            icon.pixel_snap(false);
            assert!(!icon.props.base.is_common_dirty(Icon::POSITION_DIRTY));
            assert!(!icon.props.base.get_redraw_signal().get());
        });
    }
    use super::*;
    use crate::elements::{
        IconDrawCommand, IconFillRule, IconLineCap, IconLineJoin, IconPath, IconPathCommand,
    };
    use crate::{
        Brush, Color,
        elements::{IconBrush, IconGradientStop},
        var::{State, StateCell},
    };

    fn sample_draws() -> IconDrawList {
        IconDrawList::new(vec![IconDrawCommand::StrokePath {
            path: IconPath::new(vec![
                IconPathCommand::MoveTo { x: 4.0, y: 6.0 },
                IconPathCommand::LineTo { x: 8.0, y: 10.0 },
                IconPathCommand::LineTo { x: 12.0, y: 6.0 },
            ]),
            width: 1.5,
            line_cap: IconLineCap::Round,
            line_join: IconLineJoin::Round,
            brush: IconBrush::default(),
        }])
    }

    // `draws` is the Icon's only source. Replacing a reactive binding with a plain value must
    // detach the old source so a stale theme/model cannot invalidate or repaint the Icon.
    #[test]
    fn draw_list_binding_invalidates_and_static_replacement_unsubscribes() {
        let mut base = ElementBase::default();
        base.set_redraw_signal(Rc::new(std::cell::Cell::new(false)));
        let mut icon = Icon {
            id: ElementId::new(1),
            props: SvgProps {
                base,
                view_box: Some(Rect::new(0.0, 0.0, 16.0, 16.0).into()),
            },
            draws: Variable::default(),
            layout: Style::default(),
            cached_scene: CachedScene::new(1.0),
            runtime_brushes: Vec::new(),
        };
        let source = State::new(sample_draws());

        icon.draws(&source);
        icon.props.base.remove_dirty(Icon::DRAW_LIST_DIRTY);
        icon.props.base.get_redraw_signal().set(false);
        source.set(IconDrawList::default());
        assert!(icon.props.base.is_dirty(Icon::DRAW_LIST_DIRTY));
        assert!(icon.props.base.get_redraw_signal().get());

        icon.draws(sample_draws());
        icon.props.base.remove_dirty(Icon::DRAW_LIST_DIRTY);
        icon.props.base.get_redraw_signal().set(false);
        source.set(sample_draws());
        assert!(!icon.props.base.is_dirty(Icon::DRAW_LIST_DIRTY));
        assert!(!icon.props.base.get_redraw_signal().get());
    }

    #[test]
    fn view_box_binding_invalidates_size_and_static_replacement_unsubscribes() {
        let mut base = ElementBase::default();
        base.set_redraw_signal(Rc::new(std::cell::Cell::new(false)));
        let mut icon = Icon {
            id: ElementId::new(1),
            props: SvgProps {
                base,
                view_box: None,
            },
            draws: Variable::default(),
            layout: Style::default(),
            cached_scene: CachedScene::new(1.0),
            runtime_brushes: Vec::new(),
        };
        let source = StateCell::new(Rect::new(0.0, 0.0, 16.0, 16.0));

        icon.view_box(&source);
        icon.props.base.remove_common_dirty(Icon::SIZE_DIRTY);
        icon.props.base.get_redraw_signal().set(false);
        source.set(Rect::new(0.0, 0.0, 32.0, 16.0));
        assert!(icon.props.base.is_common_dirty(Icon::SIZE_DIRTY));
        assert!(icon.props.base.get_redraw_signal().get());

        icon.view_box(Rect::new(0.0, 0.0, 24.0, 24.0));
        icon.props.base.remove_common_dirty(Icon::SIZE_DIRTY);
        icon.props.base.get_redraw_signal().set(false);
        source.set(Rect::new(0.0, 0.0, 48.0, 24.0));
        assert!(!icon.props.base.is_common_dirty(Icon::SIZE_DIRTY));
        assert!(!icon.props.base.get_redraw_signal().get());
    }

    #[test]
    fn portable_draw_list_compiles_each_canvas_operation_once() {
        let draws = IconDrawList::new(vec![
            IconDrawCommand::FillPath {
                path: IconPath::new(vec![
                    IconPathCommand::MoveTo { x: 1.0, y: 1.0 },
                    IconPathCommand::LineTo { x: 5.0, y: 1.0 },
                    IconPathCommand::LineTo { x: 3.0, y: 5.0 },
                    IconPathCommand::Close,
                ]),
                rule: IconFillRule::NonZero,
                brush: IconBrush::default(),
            },
            IconDrawCommand::StrokePath {
                path: IconPath::new(vec![
                    IconPathCommand::MoveTo { x: 1.0, y: 6.0 },
                    IconPathCommand::LineTo { x: 7.0, y: 6.0 },
                ]),
                width: 1.0,
                line_cap: IconLineCap::Round,
                line_join: IconLineJoin::Round,
                brush: IconBrush::default(),
            },
            IconDrawCommand::FillRect {
                x: 1.0,
                y: 8.0,
                width: 3.0,
                height: 2.0,
                radius: 0.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::StrokeRect {
                x: 5.0,
                y: 8.0,
                width: 3.0,
                height: 2.0,
                radius: 0.0,
                stroke_width: 1.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::FillCircle {
                cx: 10.0,
                cy: 2.0,
                radius: 1.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::StrokeCircle {
                cx: 13.0,
                cy: 2.0,
                radius: 1.0,
                stroke_width: 1.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::Line {
                x1: 10.0,
                y1: 5.0,
                x2: 14.0,
                y2: 5.0,
                width: 1.0,
                line_cap: IconLineCap::Butt,
                brush: IconBrush::default(),
            },
            IconDrawCommand::FillTriangle {
                x1: 10.0,
                y1: 8.0,
                x2: 14.0,
                y2: 8.0,
                x3: 12.0,
                y3: 11.0,
                radius: 0.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::FillStar {
                cx: 4.0,
                cy: 13.0,
                outer_radius: 2.0,
                inner_radius: 0.9,
                corner_radius: 0.2,
                rotation_radians: -std::f64::consts::FRAC_PI_2,
                brush: IconBrush::default(),
            },
            IconDrawCommand::StrokeStar {
                cx: 11.0,
                cy: 13.0,
                outer_radius: 2.0,
                inner_radius: 0.9,
                corner_radius: 0.2,
                rotation_radians: -std::f64::consts::FRAC_PI_2,
                stroke_width: 0.75,
                brush: IconBrush::default(),
            },
        ]);
        let mut canvas = Canvas::new(16, 16, 1.0);

        draw_icon_draw_list(
            &mut canvas,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            16.0,
            16.0,
            &draws,
        )
        .unwrap();

        assert_eq!(canvas.draw_count(), 10);
    }

    // Public schema errors must reach the frame boundary before emitting partial geometry.
    #[test]
    fn malformed_portable_draw_list_reports_error_without_partial_draws() {
        let draws = IconDrawList::new(vec![
            IconDrawCommand::FillTriangle {
                x1: 0.0,
                y1: 0.0,
                x2: 1.0,
                y2: 1.0,
                x3: 2.0,
                y3: 2.0,
                radius: 0.0,
                brush: IconBrush::default(),
            },
            IconDrawCommand::StrokeStar {
                cx: 8.0,
                cy: 8.0,
                outer_radius: 6.0,
                inner_radius: 7.0,
                corner_radius: 1.0,
                rotation_radians: 0.0,
                stroke_width: 1.0,
                brush: IconBrush::default(),
            },
        ]);
        let mut canvas = Canvas::new(16, 16, 1.0);
        assert!(
            draw_icon_draw_list(
                &mut canvas,
                Rect::new(0.0, 0.0, 16.0, 16.0),
                16.0,
                16.0,
                &draws
            )
            .is_err()
        );
        let valid = sample_draws();
        for (view_box, width, height) in [
            (Rect::new(0.0, 0.0, 0.0, 1.0), 16.0, 16.0),
            (Rect::new(0.0, 0.0, 16.0, 16.0), f32::NAN, 16.0),
            (Rect::new(0.0, 0.0, 16.0, 16.0), 16.0, -1.0),
        ] {
            assert!(draw_icon_draw_list(&mut canvas, view_box, width, height, &valid).is_err());
        }
        draw_icon_draw_list(
            &mut canvas,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            0.0,
            16.0,
            &valid,
        )
        .unwrap();
        draw_icon_draw_list(
            &mut canvas,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            16.0,
            16.0,
            &IconDrawList::default(),
        )
        .unwrap();
        assert_eq!(canvas.draw_count(), 0);
    }

    #[test]
    fn portable_triangles_validate_source_and_runtime_geometry_across_scales() {
        for size in [1.0e-20, 1.0e-10, 1.0e-6, 1.0, 1.0e20] {
            let draws = IconDrawList::new(vec![IconDrawCommand::FillTriangle {
                x1: 0.0,
                y1: 0.0,
                x2: size,
                y2: 0.0,
                x3: 0.0,
                y3: size,
                radius: 0.0,
                brush: IconBrush::default(),
            }]);
            assert!(draws.is_renderable(), "size {size}");
            if size <= 1.0 {
                let mut canvas = Canvas::new(16, 16, 1.0);
                draw_icon_draw_list(
                    &mut canvas,
                    Rect::new(0.0, 0.0, 1.0, 1.0),
                    16.0,
                    16.0,
                    &draws,
                )
                .unwrap();
                assert_eq!(canvas.draw_count(), 1);
            }
        }
        for [x1, y1, x2, y2, x3, y3] in [
            [0.0, 0.0, 1.0, 1.0 / 3.0, 3.0, 1.0],
            [1.0e8, 1.0e8, 1.0e8 + 1.0, 1.0e8, 1.0e8, 1.0e8 + 1.0],
        ] {
            let draws = IconDrawList::new(vec![IconDrawCommand::FillTriangle {
                x1,
                y1,
                x2,
                y2,
                x3,
                y3,
                radius: 0.0,
                brush: IconBrush::default(),
            }]);
            assert!(
                !draws.is_renderable(),
                "source and quantized geometry must both have area"
            );
            let mut canvas = Canvas::new(16, 16, 1.0);
            assert!(
                draw_icon_draw_list(
                    &mut canvas,
                    Rect::new(0.0, 0.0, 16.0, 16.0),
                    16.0,
                    16.0,
                    &draws
                )
                .is_err()
            );
            assert_eq!(canvas.draw_count(), 0);
        }
    }

    // Dynamic components can produce larger valid lists and must not disappear after a resize.
    #[test]
    fn runtime_draw_lists_allow_many_commands() {
        let command = IconDrawCommand::FillRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            radius: 0.0,
            brush: IconBrush::default(),
        };
        let command_count = 257;
        let draws = IconDrawList::new(vec![command; command_count]);
        let mut canvas = Canvas::new(16, 16, 1.0);

        draw_icon_draw_list(
            &mut canvas,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            16.0,
            16.0,
            &draws,
        )
        .unwrap();

        assert_eq!(canvas.draw_count(), command_count);
    }

    // A cached source canvas must use view-box coordinates. Sizing it from the final widget would
    // clip geometry before the retained transform when a large or offset view box is scaled down.
    #[test]
    fn icon_draws_normalize_an_offset_view_box_before_scaling() {
        let draws = IconDrawList::new(vec![IconDrawCommand::FillCircle {
            cx: 150.0,
            cy: 250.0,
            radius: 10.0,
            brush: IconBrush::default(),
        }]);
        let mut canvas = Canvas::new(24, 24, 1.0);

        draw_icon_draw_list(
            &mut canvas,
            Rect::new(100.0, 200.0, 200.0, 300.0),
            24.0,
            24.0,
            &draws,
        )
        .unwrap();

        assert_eq!(canvas.draw_count(), 1);
    }

    // Icon commands and their brushes share the local view-box coordinate system. Using the final
    // widget extent here makes a gradient scale once during construction and again when the local
    // Canvas is transformed into the widget.
    #[test]
    fn icon_brush_extent_uses_view_box_coordinates_before_widget_scaling() {
        assert_eq!(
            view_box_paint_extent(Rect::new(100.0, 200.0, 300.0, 500.0)),
            (200.0, 300.0)
        );
    }

    // Offscreen capture appends the cached Canvas into a brand-new renderer. Image resources must
    // be republished even when no Icon paint or geometry changed and the scene is not rebuilt.
    #[test]
    fn fresh_capture_renderer_resynchronizes_cached_icon_image_brushes() {
        assert!(icon_brushes_need_sync(false, true));
        assert!(!icon_brushes_need_sync(false, false));
    }

    // Finite f64 extents can overflow either native brush coordinates or Canvas dimensions.
    #[test]
    fn icon_draws_report_invalid_native_view_box_domains_before_emitting_geometry() {
        let draws = sample_draws();
        let mut canvas = Canvas::new(16, 16, 1.0);
        for extent in [f64::from(f32::MAX) * 2.0, f64::from(u32::MAX) + 1.0] {
            assert!(
                draw_icon_draw_list(
                    &mut canvas,
                    Rect::new(0.0, 0.0, extent, 16.0),
                    16.0,
                    16.0,
                    &draws
                )
                .is_err()
            );
        }
        assert_eq!(canvas.draw_count(), 0);
    }

    #[test]
    fn runtime_brush_conversion_preserves_gradient_geometry_and_stops() {
        let brush = runtime_brush(&IconBrush::Linear {
            stops: vec![
                IconGradientStop {
                    offset: 0.0,
                    color: [10, 20, 30, 255],
                },
                IconGradientStop {
                    offset: 1.0,
                    color: [40, 50, 60, 128],
                },
            ],
            p0: [0.1, 0.2],
            p1: [0.8, 0.9],
        });

        let Brush::Linear { stops, p0, p1 } = brush else {
            panic!("portable linear brush must remain linear");
        };
        assert_eq!(p0, [0.1, 0.2]);
        assert_eq!(p1, [0.8, 0.9]);
        assert_eq!(stops.stops.len(), 2);
        assert_eq!(stops.stops[1].color, Color::rgba(40, 50, 60, 128.0 / 255.0));
    }
}
