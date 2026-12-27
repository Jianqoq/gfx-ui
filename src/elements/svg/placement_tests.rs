use super::*;
use crate::{
    elements::Rect as Surface,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
use taffy::{GridPlacement, Line};

#[macros::component(hierarchy:root {icon})]
struct Scene {
    #[child]
    root: Surface,
    #[child]
    icon: Svg,
}

#[test]
fn svg_placement_projects_defaults_and_keeps_paint_separate_from_layout() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene
            .root
            .width(px(100.0))
            .height(px(60.0))
            .align_items(align_start());
        let owner = scene.id();
        let icon = scene.icon.id();
        assert!(ctx.tree.is_svg(icon));
        assert!(!ctx.tree.is_svg(owner));
        let placement = SvgChildPlacement {
            fallback_size: Some([16.0, 16.0]),
            grid_row_span: Some(2),
            paint_offset: [0.0, 2.0],
        };
        ctx.provide_svg_child_placement(owner, placement).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100.0, 60.0)).unwrap();
        let initial = *ctx.tree.layout(icon).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (16.0, 16.0));
        assert_eq!(initial.location.y, 0.0);
        assert_eq!(scene.icon.get_base().world_bounds().y0, 2.0);
        assert_eq!(
            ctx.tree.taffy_style(icon).unwrap().grid_row.start,
            GridPlacement::Span(2)
        );

        ctx.provide_svg_child_placement(
            owner,
            SvgChildPlacement {
                paint_offset: [0.0, 5.0],
                ..placement
            },
        )
        .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert!(!ctx.tree.is_dirty(icon).unwrap());
        settled_semantic_snapshot(scene.as_mut(), ctx, (100.0, 60.0)).unwrap();
        assert_eq!(*ctx.tree.layout(icon).unwrap(), initial);
        assert_eq!(scene.icon.get_base().world_bounds().y0, 5.0);

        let row = Line {
            start: GridPlacement::Line(1.into()),
            end: GridPlacement::Auto,
        };
        scene.icon.width(px(20.0)).grid_row(row.clone());
        scene.icon.translate(Affine::translate((0.0, 1.0)));
        settled_semantic_snapshot(scene.as_mut(), ctx, (100.0, 60.0)).unwrap();
        assert_eq!(ctx.tree.size(icon).unwrap(), (20.0, 16.0));
        assert_eq!(ctx.tree.taffy_style(icon).unwrap().grid_row, row);
        assert_eq!(scene.icon.get_base().world_bounds().y0, 6.0);

        assert!(
            ctx.provide_svg_child_placement(
                owner,
                SvgChildPlacement {
                    paint_offset: [f32::NAN, 0.0],
                    ..placement
                }
            )
            .is_err()
        );
        let outside = Surface::build(ctx).unwrap();
        ctx.tree.add_child(outside.id(), icon).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let authored = ctx.tree.taffy_style(icon).unwrap();
        assert_eq!(authored.size.width, taffy::Dimension::length(20.0));
        assert_eq!(authored.size.height, taffy::Dimension::auto());
        assert_eq!(authored.grid_row, row);
        assert_eq!(scene.icon.scope.placement.paint_offset, [0.0; 2]);
        assert!(ctx.tree.is_svg(icon));
        ctx.remove(icon).unwrap();
        assert!(!ctx.tree.is_svg(icon));
    });
}

#[test]
fn failed_svg_construction_retires_its_layout_kind() {
    with_build_context(|ctx| {
        let mut id = None;
        let rejected: crate::errors::Result<()> = ctx.construct(|ctx| {
            let svg = Svg::build(ctx)?;
            id = Some(svg.id());
            assert!(ctx.tree.is_svg(svg.id()));
            Err(anyhow::anyhow!("rejected SVG construction").into())
        });
        assert!(rejected.is_err());
        let id = id.unwrap();
        assert!(!ctx.tree.has_node(id));
        assert!(!ctx.tree.is_svg(id));
    });
}
