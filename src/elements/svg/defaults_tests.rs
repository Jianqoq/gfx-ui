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
fn svg_layout_pixel_grid_tracks_nearest_owner_without_resizing_the_viewport() {
    with_build_context(|ctx| {
        ctx.set_pixel_align(true);
        let mut scene = Scene::build(ctx).unwrap();
        scene.root.width(px(120.)).height(px(240.));
        scene.wrapper.position(absolute()).inset_top(px(141.28125));
        scene.icon.width(px(16.)).height(px(16.));
        let id = scene.icon.id();
        ctx.provide_svg_descendant_layout_pixel_grid(scene.root.id(), Some(true))
            .unwrap();
        for (declaration, logical) in [(None, true), (Some(false), false), (None, true)] {
            ctx.provide_svg_descendant_layout_pixel_grid(scene.wrapper.id(), declaration)
                .unwrap();
            settled_semantic_snapshot(scene.as_mut(), ctx, (120., 240.)).unwrap();
            assert_eq!(scene.icon.scope.layout_pixel_grid, logical);
            let base = scene.icon.get_base();
            let plan = if logical {
                base.layout_pixel_plan(id, true)
            } else {
                base.paint_plan(id, 2.)
            }
            .unwrap();
            assert_eq!(
                plan.transform.as_coeffs()[5] * 2.,
                if logical { 282. } else { 283. }
            );
            assert_eq!(base.get_global_pos().1, 141.28125);
            assert_eq!(base.get_size(), (16., 16.));
        }
    });
}

#[test]
fn nested_defaults_preserve_explicit_dimensions_shrink_and_pointer_policy() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene.root.width(px(100.)).height(px(60.));
        scene.wrapper.width(px(8.)).align_items(align_start());
        ctx.provide_svg_descendant_defaults(
            scene.id(),
            SvgDescendantDefaults {
                size: Some([16., 16.]),
                flex_shrink: Some(0.),
                pointer_events: Some(PointerEvents::None),
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (100., 60.)).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::length(16.));
        assert_eq!(projected.flex_shrink, 0.);
        assert_eq!(scene.icon.get_base().get_size(), (16., 16.));
        assert_eq!(scene.icon.pointer_events(), PointerEvents::None);

        // An explicitly authored 1.0 is distinct from the native default 1.0.
        let shrink = StateCell::new(1.);
        let width = StateCell::new(Dimension::length(6.));
        scene.icon.width(&width).flex_shrink(&shrink);
        scene
            .icon
            .interaction_handle()
            .set_pointer_events(PointerEvents::Auto);
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::length(6.));
        assert_eq!(projected.flex_shrink, 1.);
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Auto);
        shrink.set(0.5);
        width.set(Dimension::length(0.));
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::length(0.));
        assert_eq!(projected.flex_shrink, 0.5);

        scene.icon.inherit_flex_shrink();
        assert_eq!(
            shrink.get_val(),
            0.5,
            "inheritance mutated the caller's source"
        );
        scene.icon.width(Dimension::auto());
        scene
            .icon
            .interaction_handle()
            .set_pointer_events(PointerEvents::Inherit);
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(scene.icon.id()).unwrap().flex_shrink,
            0.
        );
        assert_eq!(scene.icon.pointer_events(), PointerEvents::None);
        // Releasing an explicit shrink declaration also retires its old reactive source.
        let redraw = scene.icon.get_base().get_redraw_signal();
        redraw.set(false);
        shrink.set(0.75);
        assert!(!redraw.get());
    });
}

#[test]
fn nearest_defaults_merge_per_field_and_reject_invalid_replacement_atomically() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        let outer = scene.id();
        let inner = scene.wrapper.id();
        ctx.provide_svg_descendant_defaults(
            outer,
            SvgDescendantDefaults {
                size: Some([16., 16.]),
                flex_shrink: Some(0.),
                pointer_events: Some(PointerEvents::None),
            },
        )
        .unwrap();
        let inner_rule = SvgDescendantDefaults {
            flex_shrink: Some(0.25),
            pointer_events: Some(PointerEvents::Auto),
            ..Default::default()
        };
        ctx.provide_svg_descendant_defaults(inner, inner_rule)
            .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::length(16.));
        assert_eq!(projected.flex_shrink, 0.25);
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Auto);

        for value in [-1., f32::NAN, f32::INFINITY] {
            assert!(
                ctx.provide_svg_descendant_defaults(
                    inner,
                    SvgDescendantDefaults {
                        flex_shrink: Some(value),
                        ..inner_rule
                    },
                )
                .is_err()
            );
            assert!(
                ctx.provide_svg_descendant_defaults(
                    inner,
                    SvgDescendantDefaults {
                        size: Some([value, 4.]),
                        ..inner_rule
                    },
                )
                .is_err()
            );
        }
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(scene.icon.id()).unwrap().flex_shrink,
            0.25
        );
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Auto);

        ctx.provide_svg_descendant_style(
            inner,
            SvgDescendantStyle {
                direct_size: Some([6., 7.]),
                direct_pointer_events: Some(PointerEvents::None),
                ..Default::default()
            },
        )
        .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(scene.icon.id()).unwrap().size.width,
            Dimension::length(6.)
        );
        assert_eq!(scene.icon.pointer_events(), PointerEvents::None);
        ctx.provide_svg_descendant_style(inner, SvgDescendantStyle::default())
            .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Auto);

        // The existing size API updates only size, retaining the other declarations.
        ctx.provide_svg_descendant_size(inner, Some([10., 11.]))
            .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::length(10.));
        assert_eq!(projected.flex_shrink, 0.25);
        ctx.provide_svg_descendant_defaults(inner, SvgDescendantDefaults::default())
            .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(scene.icon.id()).unwrap().flex_shrink,
            0.
        );
        assert_eq!(scene.icon.pointer_events(), PointerEvents::None);
    });
}

#[test]
fn reparenting_and_owner_removal_withdraw_defaults_without_mutating_authored_style() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        let owner = scene.id();
        let nested = scene.wrapper.id();
        let outside = Surface::build(ctx).unwrap();
        ctx.provide_svg_descendant_defaults(
            owner,
            SvgDescendantDefaults {
                size: Some([16., 16.]),
                flex_shrink: Some(0.),
                pointer_events: Some(PointerEvents::None),
            },
        )
        .unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        ctx.tree.add_child(outside.id(), scene.icon.id()).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        let projected = ctx.tree.taffy_style(scene.icon.id()).unwrap();
        assert_eq!(projected.size.width, Dimension::auto());
        assert_eq!(projected.flex_shrink, 1.);
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Inherit);
        ctx.tree.add_child(nested, scene.icon.id()).unwrap();
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(scene.icon.pointer_events(), PointerEvents::None);
        let redraw = scene.icon.get_base().get_redraw_signal();
        redraw.set(false);
        ctx.provide_svg_descendant_defaults(
            owner,
            SvgDescendantDefaults {
                size: Some([16., 16.]),
                flex_shrink: Some(0.),
                pointer_events: Some(PointerEvents::None),
            },
        )
        .unwrap();
        assert!(!redraw.get(), "equal defaults invalidated a stable frame");
        with_build_context(|foreign| {
            assert!(
                foreign
                    .provide_svg_descendant_defaults(owner, SvgDescendantDefaults::default())
                    .is_err()
            );
        });
        ctx.tree.add_child(outside.id(), scene.icon.id()).unwrap();
        scene.root.drop_widget(ctx).unwrap();
        assert!(
            ctx.provide_svg_descendant_defaults(owner, SvgDescendantDefaults::default())
                .is_err()
        );
        scene.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(scene.icon.id()).unwrap().flex_shrink,
            1.
        );
        assert_eq!(scene.icon.pointer_events(), PointerEvents::Inherit);
    });
}

#[macros::component(hierarchy:icon)]
struct IconAlias {
    #[child]
    icon: Svg,
}

#[test]
fn component_root_aliases_preserve_explicit_shrink_declarations() {
    with_build_context(|ctx| {
        let parent = Surface::build(ctx).unwrap();
        let mut alias = IconAlias::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), alias.id()).unwrap();
        ctx.provide_svg_descendant_defaults(
            parent.id(),
            SvgDescendantDefaults {
                flex_shrink: Some(0.),
                ..Default::default()
            },
        )
        .unwrap();
        let source = StateCell::new(1.);
        alias.flex_shrink(&source);
        alias.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(ctx.tree.taffy_style(alias.id()).unwrap().flex_shrink, 1.);
        source.set(0.5);
        alias.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(ctx.tree.taffy_style(alias.id()).unwrap().flex_shrink, 0.5);
        alias.icon.inherit_flex_shrink();
        alias.icon.before_compute_layout(ctx, true).unwrap();
        assert_eq!(ctx.tree.taffy_style(alias.id()).unwrap().flex_shrink, 0.);
        assert_eq!(source.get_val(), 0.5);
    });
}
