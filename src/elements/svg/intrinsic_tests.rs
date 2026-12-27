use super::*;
use crate::{
    elements::Rect as Surface,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};

const WIDE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12" viewBox="0 0 24 12"><rect width="24" height="12"/></svg>"#;
const TALL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10.5" height="21" viewBox="0 0 10.5 21"><rect width="10.5" height="21"/></svg>"#;

#[macros::component(hierarchy:root {icon})]
struct Scene {
    #[child]
    root: Surface,
    #[child]
    icon: Svg,
}
fn scene(ctx: &mut BuildContext) -> Box<Scene> {
    let mut scene = Scene::build(ctx).unwrap();
    scene
        .root
        .width(px(320.))
        .height(px(200.))
        .flex_direction(flex_column())
        .align_items(align_start());
    scene.icon.flex_shrink(0.);
    scene
}
fn size(scene: &mut Scene, ctx: &mut BuildContext) -> (f32, f32) {
    settled_semantic_snapshot(scene, ctx, (320., 200.)).unwrap();
    ctx.tree.size(scene.icon.id()).unwrap()
}

#[test]
fn parsed_documents_supply_intrinsic_size_and_replacement_updates_the_same_leaf() {
    with_build_context(|ctx| {
        let mut scene = scene(ctx);
        let id = scene.icon.id();
        assert_eq!(size(&mut scene, ctx), (0., 0.));
        scene.icon.data(WIDE).unwrap();
        assert_eq!(size(&mut scene, ctx), (24., 12.));
        scene.icon.data(TALL).unwrap();
        assert_eq!(size(&mut scene, ctx), (10.5, 21.));
        assert_eq!(scene.icon.id(), id);
        assert!(scene.icon.data("<svg").is_err());
        assert_eq!(size(&mut scene, ctx), (10.5, 21.));
    });
}

#[test]
fn authored_axes_and_scoped_fallbacks_take_priority_and_withdraw_to_intrinsic_size() {
    with_build_context(|ctx| {
        let mut scene = scene(ctx);
        scene.icon.data(WIDE).unwrap();
        let owner = scene.root.id();
        ctx.provide_svg_descendant_size(owner, Some([16., 16.]))
            .unwrap();
        assert_eq!(size(&mut scene, ctx), (16., 16.));
        ctx.provide_svg_descendant_size(owner, None).unwrap();
        assert_eq!(size(&mut scene, ctx), (24., 12.));
        scene.icon.height(taffy::Dimension::auto());
        let width = StateCell::new(taffy::Dimension::length(48.));
        scene.icon.width(&width);
        assert_eq!(size(&mut scene, ctx), (48., 24.));
        scene.icon.height(px(15.));
        assert_eq!(size(&mut scene, ctx), (48., 15.));
        scene.icon.height(taffy::Dimension::auto());
        width.set(taffy::Dimension::auto());
        assert_eq!(size(&mut scene, ctx), (24., 12.));
        scene.icon.data(TALL).unwrap();
        width.set(taffy::Dimension::length(20.));
        assert_eq!(size(&mut scene, ctx), (20., 40.));
    });
}

#[test]
fn stable_frames_and_equal_size_document_updates_do_not_invalidate_layout() {
    with_build_context(|ctx| {
        let mut scene = scene(ctx);
        scene.icon.data(WIDE).unwrap();
        assert_eq!(size(&mut scene, ctx), (24., 12.));
        let id = scene.icon.id();
        assert!(!ctx.tree.is_dirty(id).unwrap());
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert!(!ctx.tree.is_dirty(id).unwrap());
        scene
            .icon
            .data(&WIDE.replace("<rect", "<rect fill=\"red\""))
            .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert!(
            !ctx.tree.is_dirty(id).unwrap(),
            "paint-only source changes must not republish the intrinsic measurement"
        );
    });
}

#[test]
fn committing_a_document_wakes_paint_but_rejected_source_does_not() {
    with_build_context(|ctx| {
        let mut icon = Svg::build(ctx).unwrap();
        let redraw = icon.get_base().get_redraw_signal();
        redraw.set(false);
        icon.data(WIDE).unwrap();
        assert!(
            redraw.get(),
            "a committed SVG change must wake an otherwise idle window"
        );
        redraw.set(false);
        assert!(icon.data("<svg").is_err());
        assert!(!redraw.get(), "rejected source must not request a frame");
    });
}

#[test]
fn automatic_axes_respect_source_aspect_under_min_max_and_zero_constraints() {
    with_build_context(|ctx| {
        let mut scene = scene(ctx);
        scene.icon.data(WIDE).unwrap();
        scene
            .icon
            .width(taffy::Dimension::auto())
            .height(taffy::Dimension::auto());
        scene.icon.max_width(px(16.));
        assert_eq!(size(&mut scene, ctx), (16., 8.));
        scene
            .icon
            .max_width(taffy::LengthPercentageAuto::auto())
            .min_width(px(40.));
        assert_eq!(size(&mut scene, ctx), (40., 20.));
        scene
            .icon
            .min_width(taffy::LengthPercentageAuto::auto())
            .width(px(0.));
        assert_eq!(size(&mut scene, ctx), (0., 0.));
        scene.icon.width(taffy::Dimension::auto()).height(px(30.));
        assert_eq!(size(&mut scene, ctx), (60., 30.));
    });
}

#[test]
fn extreme_finite_viewports_never_project_nonfinite_or_zero_aspect_ratios() {
    with_build_context(|ctx| {
        for (width, height) in [("1e30", "1e-30"), ("1e-30", "1e30")] {
            let mut icon = Svg::build(ctx).unwrap();
            icon.data(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 1 1"><rect width="1" height="1"/></svg>"#
            )).unwrap();
            icon.before_compute_layout(ctx, true).unwrap();
            assert!(
                ctx.tree
                    .taffy_style(icon.id())
                    .unwrap()
                    .aspect_ratio
                    .is_none(),
                "unrepresentable natural aspect must not enter the layout engine"
            );
        }
    });
}
