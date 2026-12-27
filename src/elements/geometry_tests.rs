//! Geometry errors must reach frame preparation and direct interaction queries alike.
use crate::{
    build::{BuildContext, Clippable, Widget},
    elements::{
        Callout, CalloutSide, CalloutTail, CanvasLayersView, CanvasView, Checkerboard, Circle,
        Empty, Icon, Rect, Svg, Triangle,
    },
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    prelude::px,
    props::BorderRadius,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};

#[macros::component(hierarchy: surface { child })]
struct GeometryComposite {
    #[child]
    #[clip]
    surface: Rect,
    #[child]
    child: Rect,
}

#[test]
fn generated_components_propagate_shape_and_clip_errors() {
    with_build_context(|ctx| {
        let mut component = GeometryComposite::build(ctx).unwrap();
        component.surface.width(px(40.0)).height(px(30.0));
        component.child.width(px(20.0)).height(px(20.0));
        semantic_snapshot(component.as_mut(), ctx, (64.0, 48.0)).unwrap();
        component.surface.border_radius(BorderRadius::all(f32::NAN));
        assert!(component.contains_point((10.0, 10.0)).is_err());
        assert!(
            component
                .hit_test(&mut BoxHitTestResult::new(), (10.0, 10.0), None)
                .is_err()
        );
    });
}

#[test]
fn invalid_query_transforms_are_errors_instead_of_manufactured_misses() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.0)).height(px(30.0));
        semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).unwrap();
        rect.translate(crate::rendering::backend::kurbo::Affine::scale(f64::NAN));
        assert!(rect.contains_point((10.0, 10.0)).is_err());
        assert!(rect.box_hit_test((10.0, 10.0)).is_err());
        assert!(rect.get_clip_region().is_err());
    });
}

#[test]
fn finite_collapsed_primitives_have_no_pointer_interior_and_recover_without_relayout() {
    use crate::rendering::backend::kurbo::Affine;
    fn verify<W: Widget + StyleExt>(widget: &mut W, ctx: &mut BuildContext<'_>) {
        widget.width(px(40.0)).height(px(30.0));
        semantic_snapshot(widget, ctx, (64.0, 48.0)).unwrap();
        let id = widget.id();
        for transform in [
            Affine::scale(0.0),
            Affine::scale_non_uniform(0.0, 1.0),
            Affine::new([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]),
        ] {
            widget
                .get_base_mut()
                .set_transform(id, W::POSITION_DIRTY, transform);
            assert!(!widget.contains_point((20.0, 15.0)).unwrap());
            assert!(!widget.box_hit_test((20.0, 15.0)).unwrap());
        }
        widget
            .get_base_mut()
            .set_transform(id, W::POSITION_DIRTY, Affine::IDENTITY);
        assert!(widget.contains_point((20.0, 15.0)).unwrap());
        assert_eq!(ctx.tree.layout(id).unwrap().size.width, 40.0);
    }
    with_build_context(|ctx| {
        verify(Rect::build(ctx).unwrap().as_mut(), ctx);
        verify(Circle::build(ctx).unwrap().as_mut(), ctx);
        verify(Triangle::build(ctx).unwrap().as_mut(), ctx);
        verify(Callout::build(ctx).unwrap().as_mut(), ctx);
        verify(Empty::build(ctx).unwrap().as_mut(), ctx);
        verify(Checkerboard::build(ctx).unwrap().as_mut(), ctx);
        verify(CanvasView::build(ctx).unwrap().as_mut(), ctx);
        verify(CanvasLayersView::build(ctx).unwrap().as_mut(), ctx);
        verify(Icon::build(ctx).unwrap().as_mut(), ctx);
        verify(Svg::build(ctx).unwrap().as_mut(), ctx);
    });
}

#[test]
fn empty_pointer_target_tracks_the_full_transform_and_keeps_inclusive_edges() {
    use crate::rendering::backend::kurbo::Affine;

    with_build_context(|ctx| {
        let mut target = Empty::build(ctx).unwrap();
        let transform = StateCell::new(Affine::translate((12.0, 4.0)));
        target
            .width(px(20.0))
            .height(px(10.0))
            .translate(&transform);
        semantic_snapshot(target.as_mut(), ctx, (64.0, 48.0)).unwrap();

        assert_eq!(target.get_base().local_transform(), transform.get_val());
        assert!(target.contains_point((32.0, 14.0)).unwrap());

        // Rotate and stretch after layout. The local box now spans x=20..30 and y=5..45.
        transform.set(Affine::new([0.0, 2.0, -1.0, 0.0, 30.0, 5.0]));
        assert_eq!(target.get_base().local_transform(), transform.get_val());
        let mut hits = BoxHitTestResult::new();
        assert!(target.hit_test(&mut hits, (25.0, 35.0), None).unwrap());
        assert_eq!(hits.entries()[0].target, target.id());
        assert!(target.contains_point((20.0, 45.0)).unwrap());
        assert!(!target.contains_point((35.0, 10.0)).unwrap());

        target.width(px(0.0));
        semantic_snapshot(target.as_mut(), ctx, (64.0, 48.0)).unwrap();
        assert!(!target.contains_point((30.0, 5.0)).unwrap());

        transform.set(Affine::scale(f64::NAN));
        assert!(target.contains_point((5.0, 5.0)).is_err());
    });
}

#[test]
fn canvas_hits_exclude_the_far_edges_after_world_projection() {
    use crate::rendering::backend::kurbo::Affine;
    fn verify<W: Widget + StyleExt>(widget: &mut W, ctx: &mut BuildContext<'_>) {
        widget.width(px(20.0)).height(px(10.0));
        semantic_snapshot(widget, ctx, (64.0, 48.0)).unwrap();
        let id = widget.id();
        let transform = Affine::translate((4.0, 6.0)) * Affine::scale(2.0);
        widget
            .get_base_mut()
            .set_transform(id, W::POSITION_DIRTY, transform);
        assert!(widget.contains_point((4.0, 6.0)).unwrap());
        assert!(widget.contains_point((43.5, 25.5)).unwrap());
        assert!(!widget.contains_point((44.0, 10.0)).unwrap());
        assert!(!widget.contains_point((10.0, 26.0)).unwrap());
        assert!(!widget.contains_point((f32::NAN, 10.0)).unwrap());
        widget
            .get_base_mut()
            .set_transform(id, W::POSITION_DIRTY, Affine::scale(f64::NAN));
        assert!(widget.contains_point((10.0, 10.0)).is_err());
    }
    with_build_context(|ctx| {
        verify(CanvasView::build(ctx).unwrap().as_mut(), ctx);
        verify(CanvasLayersView::build(ctx).unwrap().as_mut(), ctx);
    });
}

#[test]
fn icon_and_svg_hits_respect_their_actual_box_and_empty_extent() {
    fn bounded<W: Widget + StyleExt>(widget: &mut W, ctx: &mut BuildContext<'_>) {
        widget.width(px(20.0)).height(px(10.0));
        semantic_snapshot(widget, ctx, (64.0, 48.0)).unwrap();
        assert!(widget.contains_point((5.0, 5.0)).unwrap());
        assert!(!widget.contains_point((40.0, 5.0)).unwrap());
        assert!(!widget.contains_point((f32::NAN, 5.0)).unwrap());
        assert!(
            !widget
                .hit_test(&mut BoxHitTestResult::new(), (40.0, 5.0), None)
                .unwrap()
        );
        widget.width(px(0.0));
        semantic_snapshot(widget, ctx, (64.0, 48.0)).unwrap();
        assert!(!widget.contains_point((0.0, 5.0)).unwrap());
    }
    with_build_context(|ctx| {
        bounded(Icon::build(ctx).unwrap().as_mut(), ctx);
        bounded(Svg::build(ctx).unwrap().as_mut(), ctx);
    });
}

fn rejected<W: Widget>(widget: &mut W, ctx: &mut BuildContext<'_>) {
    assert!(semantic_snapshot(widget, ctx, (64.0, 48.0)).is_err());
    assert!(widget.contains_point((10.0, 10.0)).is_err());
}

#[test]
fn invalid_rect_radii_fail_frame_hit_and_clip_queries_then_recover() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.0)).height(px(30.0));
        let radius = StateCell::new(BorderRadius::all(4.0));
        rect.border_radius(&radius);
        semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).unwrap();
        for value in [f32::NAN, f32::INFINITY, -1.0] {
            radius.set(BorderRadius::all(value));
            rejected(rect.as_mut(), ctx);
            assert!(rect.get_clip_region().is_err());
            radius.set(BorderRadius::all(4.0));
            semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).unwrap();
            assert!(rect.contains_point((10.0, 10.0)).unwrap());
            assert!(rect.get_clip_region().is_ok());
        }
    });
}

#[test]
fn invalid_triangle_rounding_is_not_changed_to_a_square_corner() {
    with_build_context(|ctx| {
        let mut triangle = Triangle::build(ctx).unwrap();
        triangle.width(px(40.0)).height(px(30.0));
        for value in [f32::NAN, f32::NEG_INFINITY, -1.0] {
            triangle.corner_radius(value);
            rejected(triangle.as_mut(), ctx);
        }
        triangle.corner_radius(0.0);
        semantic_snapshot(triangle.as_mut(), ctx, (64.0, 48.0)).unwrap();
    });
}

#[test]
fn invalid_circle_radius_stroke_or_angles_fail_instead_of_disappearing() {
    with_build_context(|ctx| {
        let mut circle = Circle::build(ctx).unwrap();
        circle.width(px(40.0)).height(px(30.0));
        for value in [f32::NAN, f32::INFINITY, -1.0] {
            circle.radius(Some(value));
            rejected(circle.as_mut(), ctx);
        }
        circle.radius(None);
        circle.stroke_width(f32::NAN);
        rejected(circle.as_mut(), ctx);
        circle.stroke_width(1.0).start_angle(f32::INFINITY);
        rejected(circle.as_mut(), ctx);
        circle.start_angle(0.0).sweep_angle(f32::NAN);
        rejected(circle.as_mut(), ctx);
        circle.sweep_angle(0.0);
        semantic_snapshot(circle.as_mut(), ctx, (64.0, 48.0)).unwrap();
    });
}

#[test]
fn invalid_callout_tail_values_fail_before_body_only_or_center_substitution() {
    with_build_context(|ctx| {
        let mut callout = Callout::build(ctx).unwrap();
        callout.width(px(40.0)).height(px(30.0));
        for tail in [
            CalloutTail::new(CalloutSide::Bottom, f32::NAN, 12.0, 8.0, 1.0),
            CalloutTail::new(CalloutSide::Bottom, 20.0, -1.0, 8.0, 1.0),
            CalloutTail::new(CalloutSide::Bottom, 20.0, 12.0, f32::INFINITY, 1.0),
            CalloutTail::new(CalloutSide::Bottom, 20.0, 12.0, 8.0, -1.0),
        ] {
            callout.tail(tail);
            rejected(callout.as_mut(), ctx);
            assert!(callout.get_clip_region().is_err());
        }
        callout.tail(CalloutTail::hidden()).body_radius(f32::NAN);
        rejected(callout.as_mut(), ctx);
        callout.body_radius(4.0);
        semantic_snapshot(callout.as_mut(), ctx, (64.0, 48.0)).unwrap();
        assert!(callout.contains_point((10.0, 10.0)).unwrap());
        assert!(!callout.contains_point((f32::NAN, 10.0)).unwrap());
    });
}

#[test]
fn valid_collapsed_primitive_geometry_remains_empty_and_successful() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(0.0))
            .height(px(0.0))
            .border_radius(BorderRadius::all(8.0));
        semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).unwrap();
        assert!(!rect.contains_point((0.0, 0.0)).unwrap());
        let clip = rect.get_clip_region().unwrap();
        assert!(!clip.region.contains_point(0.0, 0.0));
        let mut triangle = Triangle::build(ctx).unwrap();
        triangle.width(px(0.0)).height(px(0.0)).corner_radius(8.0);
        semantic_snapshot(triangle.as_mut(), ctx, (64.0, 48.0)).unwrap();
        assert!(!triangle.contains_point((0.0, 0.0)).unwrap());
    });
}

#[macros::component(hierarchy: root { panel { nested { leaf } } sibling })]
struct TransformedView {
    #[child]
    root: Rect,
    #[child]
    #[view_transform]
    panel: Rect,
    #[child]
    #[view_transform]
    nested: Rect,
    #[child]
    leaf: Rect,
    #[child]
    sibling: Rect,
}

#[test]
fn explicit_view_transforms_compose_without_scaling_layout_or_siblings() {
    use crate::rendering::backend::kurbo::{Affine, Point};
    with_build_context(|ctx| {
        let mut view = TransformedView::build(ctx).unwrap();
        view.root.width(px(240.0)).height(px(180.0));
        for (rect, x, y, w, h) in [
            (&mut view.panel, 40.0, 30.0, 100.0, 80.0),
            (&mut view.nested, 10.0, 10.0, 50.0, 40.0),
            (&mut view.leaf, 2.0, 3.0, 20.0, 10.0),
            (&mut view.sibling, 200.0, 10.0, 20.0, 10.0),
        ] {
            rect.position(crate::prelude::absolute())
                .inset_left(px(x))
                .inset_top(px(y))
                .width(px(w))
                .height(px(h));
        }
        let panel = Affine::translate((5.0, 7.0)) * Affine::scale_non_uniform(0.8, 0.6);
        let nested = Affine::translate((3.0, 4.0)) * Affine::scale(0.5);
        view.panel.translate(panel);
        view.nested.translate(nested);
        semantic_snapshot(view.as_mut(), ctx, (240.0, 180.0)).unwrap();
        let expected = Affine::translate((40.0, 30.0))
            * panel
            * Affine::translate((10.0, 10.0))
            * nested
            * Affine::translate((2.0, 3.0));
        for (actual, expected) in view
            .leaf
            .get_base()
            .world_transform()
            .as_coeffs()
            .into_iter()
            .zip(expected.as_coeffs())
        {
            assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
        }
        assert_eq!(view.leaf.get_base().get_size(), (20.0, 10.0));
        assert_eq!(view.sibling.get_base().get_global_pos(), (200.0, 10.0));
        let inside = expected * Point::new(10.0, 5.0);
        let outside = expected * Point::new(21.0, 5.0);
        assert!(
            view.leaf
                .contains_point((inside.x as f32, inside.y as f32))
                .unwrap()
        );
        assert!(
            !view
                .leaf
                .contains_point((outside.x as f32, outside.y as f32))
                .unwrap()
        );
    });
}

#[macros::component(hierarchy:root)]
struct GeometryRootPart {
    #[child]
    root: Rect,
}
#[macros::component(hierarchy:root)]
struct GeometryRootAlias {
    #[child]
    root: GeometryRootPart,
}
#[macros::component(hierarchy:root {leaf})]
struct GeometryWithComponentRoot {
    #[child]
    root: GeometryRootAlias,
    #[child]
    leaf: Rect,
}
#[macros::component(hierarchy:root {spacer composed})]
struct GeometryRootComposition {
    #[child]
    root: Rect,
    #[child]
    spacer: Rect,
    #[child]
    composed: GeometryWithComponentRoot,
}
#[test]
fn generated_component_roots_return_their_own_position_for_external_descendants() {
    with_build_context(|ctx| {
        let mut view = GeometryRootComposition::build(ctx).unwrap();
        view.root
            .width(px(300.0))
            .height(px(200.0))
            .flex_direction(crate::prelude::flex_column());
        view.composed
            .root
            .width(px(120.0))
            .height(px(70.0))
            .pad_left(px(11.0))
            .pad_top(px(13.0));
        view.composed
            .leaf
            .width(px(10.0))
            .height(px(10.0))
            .semantic_role(crate::semantics::SemanticRole::Button)
            .accessible_name("Leaf");
        for (padding, spacer) in [(7.0, 23.0), (17.0, 31.0)] {
            view.root.pad(px(padding));
            view.spacer.height(px(spacer));
            let snapshot = semantic_snapshot(view.as_mut(), ctx, (300.0, 200.0)).unwrap();
            let root = view.composed.root.get_base().get_global_pos();
            let expected = (root.0 + 11.0, root.1 + 13.0);
            assert_eq!(view.composed.leaf.get_base().get_global_pos(), expected);
            let node = snapshot
                .nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("Leaf"))
                .unwrap();
            assert_eq!((node.bounds.x, node.bounds.y), expected);
            assert!(
                view.composed
                    .leaf
                    .contains_point((expected.0 + 1.0, expected.1 + 1.0))
                    .unwrap()
            );
        }
    });
}
