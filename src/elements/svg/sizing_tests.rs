use super::*;
use crate::{
    elements::Rect as Surface,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
use taffy::Dimension;

#[macros::component(hierarchy:root {wrapper {icon}})]
struct Scene {
    #[child]
    root: Surface,
    #[child]
    wrapper: Surface,
    #[child]
    icon: Svg,
}

#[test]
fn subtree_svg_defaults_follow_nested_owners_and_preserve_authored_dimensions() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene
            .root
            .width(px(100.))
            .height(px(60.))
            .align_items(align_start());
        scene.wrapper.align_items(align_start());
        let outer = scene.id();
        let inner = scene.wrapper.id();
        let icon = scene.icon.id();
        ctx.provide_svg_descendant_size(outer, Some([12., 12.]))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (12., 12.));
        ctx.provide_svg_descendant_size(inner, Some([20., 10.]))
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (20., 10.));

        let width = StateCell::new(Dimension::length(28.));
        scene.icon.width(&width);
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (28., 10.));
        width.set(Dimension::length(0.));
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (0., 10.));
        width.set(Dimension::auto());
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (20., 10.));

        for size in [[f32::NAN, 1.], [1., f32::INFINITY], [-1., 1.]] {
            assert!(ctx.provide_svg_descendant_size(inner, Some(size)).is_err());
        }
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (20., 10.));
        ctx.provide_svg_descendant_size(inner, None).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (12., 12.));

        ctx.provide_svg_child_placement(
            inner,
            SvgChildPlacement {
                fallback_size: Some([8., 9.]),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (8., 9.));
        ctx.provide_svg_descendant_style(
            inner,
            SvgDescendantStyle {
                direct_size: Some([6., 7.]),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (6., 7.));
        width.set(Dimension::length(32.));
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(icon).unwrap().size.width,
            Dimension::length(6.)
        );

        let outside = Surface::build(ctx).unwrap();
        ctx.tree.add_child(outside.id(), icon).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let actual = ctx.tree.taffy_style(icon).unwrap().size;
        assert_eq!(actual.width, Dimension::length(32.));
        assert_eq!(actual.height, Dimension::auto());
        ctx.tree.add_child(inner, icon).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(icon).unwrap().size.width,
            Dimension::length(6.)
        );
        ctx.tree.add_child(outside.id(), icon).unwrap();
        scene.root.drop_widget(ctx).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(icon).unwrap().size.width,
            Dimension::length(32.)
        );
    });
}
