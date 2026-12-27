use std::{cell::Cell, rc::Rc};

use fxhash::FxHashMap;

use super::{BuildContext, SceneInfo, Widget};
use crate::{
    core::{RenderCtx, id::ElementId},
    elements::{Empty, Rect},
    hit_test::result::BoxHitTestResult,
    interaction::spatial_index::ClipRegion,
    layout::{LayoutTree, StyleExt},
    macros::component,
    motion::binding::manager::MotionManager,
    prelude::{absolute, px},
    scene::{event_hooks::EventHooks, scene::Scene, scene_ctx::SceneCtx},
    text_sys::family::Family,
    var::StateCell,
};
use peniko::kurbo::{Affine, Point, Vec2};

#[derive(macros::WidgetTrace)]
struct PortalPassProbe<const CAPABLE: bool, const DIRECT_OWNER: bool = false> {
    inner: Box<Empty>,
    portal_hit_calls: Rc<Cell<usize>>,
}

impl<const CAPABLE: bool, const DIRECT_OWNER: bool> PortalPassProbe<CAPABLE, DIRECT_OWNER> {
    fn portal_hit_calls(&self) -> usize {
        self.portal_hit_calls.get()
    }
}

impl<const CAPABLE: bool, const DIRECT_OWNER: bool> StyleExt
    for PortalPassProbe<CAPABLE, DIRECT_OWNER>
{
    fn style_mut(&mut self) -> &mut crate::layout::Style {
        self.inner.style_mut()
    }

    fn style(&self) -> &crate::layout::Style {
        self.inner.style()
    }
}

impl<const CAPABLE: bool, const DIRECT_OWNER: bool> Widget
    for PortalPassProbe<CAPABLE, DIRECT_OWNER>
{
    const HAS_PORTALS: bool = CAPABLE;

    fn root(&self) -> &impl Widget {
        self.inner.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.inner.as_mut()
    }

    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        let inner = Empty::build(ctx)?;
        if DIRECT_OWNER {
            ctx.register_portal_owner(inner.id())?;
        }
        Ok(Box::new(Self {
            inner,
            portal_hit_calls: Rc::new(Cell::new(0)),
        }))
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.inner.before_compute_layout(ctx, parent_visible)
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.inner.after_compute_layout(ctx)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.inner.render(ctx)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.inner.drop_widget(ctx)
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.inner.drop_events(ctx)
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.inner.drop_animations(ctx)
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.inner.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.inner.hit_test(result, pos, clip_region)
    }

    fn hit_test_portals(
        &self,
        _result: &mut BoxHitTestResult,
        _pos: (f32, f32),
    ) -> crate::errors::Result<bool> {
        self.portal_hit_calls.set(self.portal_hit_calls.get() + 1);
        Ok(false)
    }
}

#[component(hierarchy: root { capable cold })]
struct RuntimePortalCapabilityTree {
    #[child]
    root: Rect,
    #[child]
    capable: PortalPassProbe<true>,
    #[child]
    cold: PortalPassProbe<false>,
}

#[component(hierarchy: root { capable cold panel })]
struct SparsePortalBranchTree {
    #[child]
    root: Rect,
    #[child]
    capable: PortalPassProbe<true>,
    #[child]
    cold: PortalPassProbe<false>,
    #[child]
    #[portal]
    panel: Rect,
}

#[component(
    hierarchy: root {
        clipped {
            portal_low
            portal_high {
                nested
            }
        }
        cover
    }
)]
struct PortalHitTree {
    #[child]
    root: Rect,
    #[child]
    #[clip]
    clipped: Rect,
    #[child]
    #[portal]
    portal_low: Rect,
    #[child]
    #[portal(1)]
    portal_high: Rect,
    #[child]
    #[portal]
    nested: Rect,
    #[child]
    cover: Rect,
}

fn hit(root: &PortalHitTree, portals: bool, position: (f32, f32)) -> Vec<ElementId> {
    let mut result = BoxHitTestResult::new();
    if portals {
        root.hit_test_tree(&mut result, position, None).unwrap();
    } else {
        root.hit_test(&mut result, position, None).unwrap();
    }
    result.entries().iter().map(|entry| entry.target).collect()
}

fn hit_ignoring(root: &PortalHitTree, ignored: ElementId, position: (f32, f32)) -> Vec<ElementId> {
    let mut result = BoxHitTestResult::ignoring_subtree(ignored);
    root.hit_test_tree(&mut result, position, None).unwrap();
    result.entries().iter().map(|entry| entry.target).collect()
}

fn with_build_context(test: impl FnOnce(&mut BuildContext<'_>)) {
    let mut tree = LayoutTree::new();
    let mut font_system = cosmic_text::FontSystem::new();
    let redraw_signal = Rc::new(Cell::new(false));
    let mut event_hooks = EventHooks::default();
    let mut command_registry = crate::command::CommandRegistry::default();
    let mut motion_manager = MotionManager::default();
    let mut scene = Scene::default();
    let mut caret_blink_timer = None;
    test(&mut BuildContext {
        tree: &mut tree,
        font_system: &mut font_system,
        default_font: Family::SansSerif,
        redraw_signal: &redraw_signal,
        event_hooks: &mut event_hooks,
        command_registry: &mut command_registry,
        motion_manager: &mut motion_manager,
        scene: &mut scene,
        caret_blink_timer: &mut caret_blink_timer,
        scale_factor: 1.0,
    });
}

fn with_laid_out_tree(test: impl FnOnce(&mut PortalHitTree, &LayoutTree)) {
    let mut tree = LayoutTree::new();
    let mut font_system = cosmic_text::FontSystem::new();
    let redraw_signal = Rc::new(Cell::new(false));
    let mut event_hooks = EventHooks::default();
    let mut command_registry = crate::command::CommandRegistry::default();
    let mut motion_manager = MotionManager::default();
    let mut scene = Scene::default();
    let mut caret_blink_timer = None;

    let mut widget = {
        let mut context = BuildContext {
            tree: &mut tree,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            redraw_signal: &redraw_signal,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            scene: &mut scene,
            caret_blink_timer: &mut caret_blink_timer,
            scale_factor: 1.0,
        };
        let mut widget = PortalHitTree::build(&mut context).unwrap();
        widget.root.width(px(200.0)).height(px(120.0));
        widget
            .clipped
            .position(absolute())
            .width(px(40.0))
            .height(px(40.0));
        for portal in [&mut widget.portal_low, &mut widget.portal_high] {
            portal
                .position(absolute())
                .inset_left(px(80.0))
                .width(px(40.0))
                .height(px(40.0));
        }
        widget
            .nested
            .position(absolute())
            .width(px(40.0))
            .height(px(40.0));
        widget
            .cover
            .position(absolute())
            .inset_left(px(80.0))
            .width(px(40.0))
            .height(px(40.0));

        widget.before_compute_layout(&mut context, true).unwrap();
        context.compute_layout(widget.id(), (200.0, 120.0)).unwrap();
        widget
    };

    let mut global_pos = FxHashMap::default();
    let mut layout_global_pos = FxHashMap::default();
    let mut pos_updated_ids = Vec::new();
    let mut need_redraw = false;
    widget
        .after_compute_layout(&mut SceneCtx {
            parent_pos: (0.0, 0.0),
            ancestor_transform: peniko::kurbo::Affine::IDENTITY,
            ancestor_collapsed: false,
            viewport_clip: None,
            unprojected_transform: None,
            projection_scale: None,
            motion_root: None,
            scene: &mut scene,
            tree: &mut tree,
            global_pos: &mut global_pos,
            layout_global_pos: &mut layout_global_pos,
            pos_updated_ids: &mut pos_updated_ids,
            show_caret: false,
            font_system: &mut font_system,
            default_font: Family::SansSerif,
            event_hooks: &mut event_hooks,
            command_registry: &mut command_registry,
            motion_manager: &mut motion_manager,
            caret_blink_timer: &mut caret_blink_timer,
            need_redraw: &mut need_redraw,
            redraw_signal: &redraw_signal,
            scale_factor: 1.0,
        })
        .unwrap();

    test(&mut widget, &tree);
}

#[test]
fn portal_escapes_ancestor_clip_and_wins_over_later_normal_content() {
    with_laid_out_tree(|widget, _| {
        let normal_path = hit(widget, false, (85.0, 5.0));
        assert_eq!(normal_path.first(), Some(&widget.cover.id()));

        let portal_path = hit(widget, true, (85.0, 5.0));
        assert_eq!(portal_path.first(), Some(&widget.nested.id()));
        assert!(portal_path.contains(&widget.clipped.id()));
        assert!(portal_path.contains(&widget.root.id()));
    });
}

#[test]
fn ignored_drag_surface_exposes_the_painter_ordered_target_below_it() {
    with_laid_out_tree(|widget, _| {
        let path = hit_ignoring(widget, widget.portal_high.id(), (85.0, 5.0));

        assert_eq!(path.first(), Some(&widget.portal_low.id()));
        assert!(!path.contains(&widget.portal_high.id()));
        assert!(!path.contains(&widget.nested.id()));
    });
}

#[test]
fn generated_component_motion_moves_the_complete_concrete_subtree() {
    with_laid_out_tree(|widget, _| {
        let root_before = widget.root.get_base().world_transform() * Point::ORIGIN;
        let nested_before = widget.nested.get_base().world_transform() * Point::ORIGIN;
        let motion = StateCell::new(Affine::translate((17.0, -9.0)));

        widget.bind_interaction_transform(&motion);

        let root_after = widget.root.get_base().world_transform() * Point::ORIGIN;
        let nested_after = widget.nested.get_base().world_transform() * Point::ORIGIN;
        assert_eq!(root_after - root_before, Vec2::new(17.0, -9.0));
        assert_eq!(nested_after - nested_before, Vec2::new(17.0, -9.0));
    });
}

#[test]
fn hidden_nested_portal_falls_back_by_z_index_then_to_normal_content() {
    with_laid_out_tree(|widget, _| {
        widget.nested.visible(false);
        assert_eq!(
            hit(widget, true, (85.0, 5.0)).first(),
            Some(&widget.portal_high.id())
        );

        widget.portal_high.visible(false);
        assert_eq!(
            hit(widget, true, (85.0, 5.0)).first(),
            Some(&widget.portal_low.id())
        );

        widget.portal_low.visible(false);
        assert_eq!(
            hit(widget, true, (85.0, 5.0)).first(),
            Some(&widget.cover.id())
        );
    });
}

#[test]
fn portal_keeps_its_static_layout_parent() {
    const {
        assert!(PortalHitTree::HAS_PORTALS);
        assert!(!Rect::HAS_PORTALS);
    }
    with_laid_out_tree(|widget, tree| {
        assert_eq!(
            tree.parent(widget.portal_high.id()).unwrap(),
            Some(widget.clipped.id())
        );
        assert_eq!(
            tree.parent(widget.nested.id()).unwrap(),
            Some(widget.portal_high.id())
        );
    });
}

#[test]
fn runtime_portal_capability_does_not_start_a_hit_pass_without_an_owner() {
    const {
        assert!(RuntimePortalCapabilityTree::HAS_PORTALS);
    }
    with_build_context(|ctx| {
        let widget = RuntimePortalCapabilityTree::build(ctx).unwrap();
        assert!(!ctx.scene.has_portal_owners());

        let mut result = BoxHitTestResult::new();
        widget
            .hit_test_tree_with_portal_pass(
                &mut result,
                (0.0, 0.0),
                None,
                ctx.scene.has_portal_owners(),
            )
            .unwrap();

        assert_eq!(widget.capable.portal_hit_calls(), 0);
        assert_eq!(widget.cold.portal_hit_calls(), 0);
    });
}

#[test]
fn registered_portal_pass_skips_portal_free_siblings() {
    with_build_context(|ctx| {
        let mut widget = SparsePortalBranchTree::build(ctx).unwrap();
        assert!(ctx.scene.has_portal_owners());

        let mut result = BoxHitTestResult::new();
        widget
            .hit_test_tree_with_portal_pass(
                &mut result,
                (0.0, 0.0),
                None,
                ctx.scene.has_portal_owners(),
            )
            .unwrap();

        assert_eq!(widget.capable.portal_hit_calls(), 1);
        assert_eq!(widget.cold.portal_hit_calls(), 0);

        widget.drop_widget(ctx).unwrap();
        assert!(!ctx.scene.has_portal_owners());
    });
}

#[test]
fn manual_direct_owner_opens_and_closes_the_root_portal_gate() {
    with_build_context(|ctx| {
        let mut widget = PortalPassProbe::<true, true>::build(ctx).unwrap();
        assert!(ctx.scene.has_portal_owners());

        let mut result = BoxHitTestResult::new();
        widget
            .hit_test_tree_with_portal_pass(
                &mut result,
                (0.0, 0.0),
                None,
                ctx.scene.has_portal_owners(),
            )
            .unwrap();
        assert_eq!(widget.portal_hit_calls(), 1);

        widget.drop_widget(ctx).unwrap();
        assert!(!ctx.scene.has_portal_owners());
    });
}

#[test]
fn candidate_portal_registration_cannot_mutate_a_committed_owner() {
    with_build_context(|ctx| {
        let committed = Rect::build(ctx).unwrap();
        let transaction = ctx.begin_candidate_transaction().unwrap();

        let error = ctx.register_portal_owner(committed.id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("candidate construction cannot mutate a committed layout node")
        );

        let _candidate = SparsePortalBranchTree::build(ctx).unwrap();
        assert!(ctx.scene.has_portal_owners());
        ctx.rollback_candidate_transaction(transaction).unwrap();
        assert!(!ctx.scene.has_portal_owners());
    });
}
