use std::{cell::Cell, rc::Rc};

use crate::layout::StyleExt;

use super::{
    BorderRadiusMode, Rect, RectProps, RectShadow, rect_image_sync_flags, render_rect_at,
    resolved_border_radius,
};

#[test]
fn image_content_measures_the_bound_image_and_withdraws_its_natural_size() {
    use crate::{
        Color,
        prelude::px,
        testing::{settled_semantic_snapshot, with_build_context},
        utils::brush::{Brush, ImageBrush},
        var::State,
    };

    let image = |width, height| {
        Brush::Image(
            ImageBrush::from_rgba8(width, height, vec![255; (width * height * 4) as usize])
                .unwrap(),
        )
    };
    with_build_context(|ctx| {
        let paint = State::new(image(8, 4));
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(taffy::Dimension::auto())
            .height(px(24.0))
            .color(&paint);
        let measure = |rect: &mut Rect, ctx: &mut crate::build::BuildContext<'_>| {
            settled_semantic_snapshot(rect, ctx, (120.0, 120.0)).unwrap();
            let layout = ctx.tree.layout(rect.id()).unwrap().size;
            let ratio = ctx.tree.node(rect.id()).unwrap().style().aspect_ratio;
            (layout.width, layout.height, ratio)
        };
        assert_eq!(measure(&mut rect, ctx).2, None);
        rect.image_content(true);
        assert_eq!(measure(&mut rect, ctx), (48.0, 24.0, Some(2.0)));
        paint.set(image(4, 8));
        assert_eq!(measure(&mut rect, ctx), (12.0, 24.0, Some(0.5)));
        rect.aspect_ratio(Some(1.0));
        assert_eq!(measure(&mut rect, ctx), (24.0, 24.0, Some(1.0)));
        rect.aspect_ratio(None).width(px(30.0));
        assert_eq!(measure(&mut rect, ctx), (30.0, 24.0, None));
        rect.width(taffy::Dimension::auto()).image_content(false);
        assert_eq!(measure(&mut rect, ctx).2, None);
        rect.image_content(true);
        paint.set(Brush::Solid(Color::BLACK));
        assert_eq!(measure(&mut rect, ctx).2, None);
    });
}

#[test]
fn partial_pill_overrides_resolve_remaining_corners_at_the_actual_paint_size() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.pill_border_radius();
        rect.get_base_mut().set_size(20.0, 10.75);
        rect.set_devtools_style_override(
            crate::devtools::DevtoolsStyleProperty::RectRadiusTopLeft,
            1.0,
        )
        .unwrap();
        let (radius, mode) = rect.props.effective_border_radius(20.0, 11.0);
        let resolved = resolved_border_radius(radius, mode, 20.0, 11.0).unwrap();
        assert_eq!(resolved.top_left, 1.0);
        assert_eq!(resolved.top_right, 5.5);
        assert_eq!(resolved.bottom_left, 5.5);
    });
}

#[test]
fn resolved_radius_reads_live_authored_and_pill_geometry_without_changing_style() {
    use crate::{prelude::px, var::StateCell};
    crate::testing::with_build_context(|ctx| {
        let corners = StateCell::new(BorderRadius {
            top_left: 20.,
            top_right: 10.,
            ..BorderRadius::default()
        });
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(24.)).height(px(40.));
        rect.border_radius(&corners);
        crate::testing::settled_semantic_snapshot(rect.as_mut(), ctx, (80., 80.)).unwrap();
        assert_eq!(
            rect.resolved_border_radius().unwrap(),
            BorderRadius {
                top_left: 16.,
                top_right: 8.,
                ..BorderRadius::default()
            }
        );

        let trimmed = BorderRadius {
            top_left: 9.,
            top_right: 2.,
            bottom_left: 4.,
            bottom_right: 6.,
        };
        corners.set(trimmed);
        crate::testing::settled_semantic_snapshot(rect.as_mut(), ctx, (80., 80.)).unwrap();
        assert_eq!(rect.resolved_border_radius().unwrap(), trimmed);

        rect.pill_border_radius();
        rect.height(px(12.));
        crate::testing::settled_semantic_snapshot(rect.as_mut(), ctx, (80., 80.)).unwrap();
        assert_eq!(
            rect.resolved_border_radius().unwrap(),
            BorderRadius::all(6.)
        );
        assert_eq!(corners.get_val(), trimmed);
    });
}

#[test]
fn explicit_overrides_validate_the_effective_corners_without_reading_replaced_values() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(crate::prelude::px(40.0))
            .height(crate::prelude::px(30.0));
        rect.border_radius(BorderRadius::all(f32::NAN));
        for property in [
            crate::devtools::DevtoolsStyleProperty::RectRadiusTopLeft,
            crate::devtools::DevtoolsStyleProperty::RectRadiusTopRight,
            crate::devtools::DevtoolsStyleProperty::RectRadiusBottomLeft,
            crate::devtools::DevtoolsStyleProperty::RectRadiusBottomRight,
        ] {
            rect.set_devtools_style_override(property, 4.0).unwrap();
        }
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).unwrap();
        rect.clear_devtools_style_overrides();
        assert!(crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 48.0)).is_err());
    });
}
use crate::Color;
use crate::build::Widget;
use crate::core::id::ElementId;
use crate::interaction::hit_test::shape::Shape;
use crate::props::{BorderRadius, BorderWidths};
use crate::utils::brush::Brush;
use crate::utils::flags::flag::Flag;
use crate::utils::state::handle_cell_arg;
use crate::var::{DerivedCell, StateCell, VariableCell};

// Regression: layout-only Rects used to emit transparent SDF draws and retained nodes on every
// resize. Transparent paint has no visual effect, so it must not enter the recorded scene.
#[test]
fn transparent_layout_rect_records_no_draw() {
    let mut props = RectProps::default();
    props.base.width = 20.0;
    props.base.height = 10.0;
    let mut scene = crate::rendering::backend::Canvas::new(20, 10, 1.0);

    render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();

    assert_eq!(scene.draw_count(), 0);
}

// Root-cause regression: recording identical fill and border geometry separately applies the
// same antialiased outer-edge coverage twice, making small high-contrast corners look faceted.
#[test]
fn matching_fill_and_border_record_one_outer_coverage_draw() {
    let paint = Brush::Solid(Color::rgb(37, 104, 245));
    let mut props = RectProps::default();
    props.base.width = 120.0;
    props.base.height = 30.0;
    props.border_radius.set_value(BorderRadius::all(8.0));
    props.border_widths = BorderWidths::all(1.0);
    props.color.set_value(paint.clone());
    props.border_color.set_value(paint);
    let mut scene = crate::rendering::backend::Canvas::new(120, 30, 1.0);

    render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();

    assert_eq!(scene.draw_count(), 1);
    assert_eq!(rect_image_sync_flags(&props, true), [true, false, false]);
}

#[test]
fn different_fill_and_border_preserve_the_border_ring_draw() {
    let mut props = RectProps::default();
    props.base.width = 120.0;
    props.base.height = 30.0;
    props.border_radius.set_value(BorderRadius::all(8.0));
    props.border_widths = BorderWidths::all(1.0);
    props
        .color
        .set_value(Brush::Solid(Color::rgb(37, 104, 245)));
    props
        .border_color
        .set_value(Brush::Solid(Color::rgb(255, 255, 255)));
    let mut scene = crate::rendering::backend::Canvas::new(120, 30, 1.0);

    render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();

    assert_eq!(scene.draw_count(), 2);
    assert_eq!(rect_image_sync_flags(&props, true), [true, true, false]);
}

#[test]
fn matching_liquid_glass_fill_and_border_also_record_one_paint_draw() {
    let paint = Brush::Solid(Color::rgb(37, 104, 245));
    let mut props = RectProps::default();
    props.base.width = 120.0;
    props.base.height = 30.0;
    props.border_radius.set_value(BorderRadius::all(8.0));
    props.border_widths = BorderWidths::all(1.0);
    props.color.set_value(paint.clone());
    props.border_color.set_value(paint);
    props.liquid_glass_enabled = true;
    let mut scene = crate::rendering::backend::Canvas::new(120, 30, 1.0);

    render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();

    assert_eq!(scene.draw_count(), 1);
}

// Regression: image resource registration belongs to paint changes. Position/layout-only
// updates reuse the stable renderer ImageKey and must not touch the image resource table.
#[test]
fn image_resources_ignore_position_only_dirty_state() {
    let mut props = RectProps::default();
    props.base.remove_common_dirty(Rect::UNINITIALIZED);
    props.base.add_common_dirty(Rect::POSITION_DIRTY);
    assert_eq!(rect_image_sync_flags(&props, false), [false, false, false]);

    props.base.add_dirty(Rect::COLOR_DIRTY);
    assert_eq!(rect_image_sync_flags(&props, false), [true, false, false]);
}

// Regression: inactive border and shadow paints used to decode/register Image Brushes even
// though no Canvas operation could consume those resources.
#[test]
fn image_resources_skip_inactive_optional_paints() {
    let mut props = RectProps::default();
    props
        .base
        .add_dirty(Rect::BORDER_DIRTY | Rect::SHADOW_DIRTY);
    assert_eq!(rect_image_sync_flags(&props, false), [true, false, false]);

    props.border_widths = BorderWidths::all(1.0);
    props
        .border_color
        .set_value(Brush::Solid(Color::rgb(255, 255, 255)));
    props.shadows = Some(Box::new(super::shadow::stack::Shadows::single(
        RectShadow::new(0.0, 1.0, 2.0),
        Color::TRANSPARENT.into(),
    )));
    assert_eq!(rect_image_sync_flags(&props, false), [true, true, true]);
}

// Regression: offscreen capture records cached scenes into a new Tileink renderer. Even when
// no widget paint is dirty, every referenced image resource must be republished to that fresh
// target; otherwise the screenshot contains unresolved ImageKeys.
#[test]
fn fresh_capture_renderer_resynchronizes_active_image_paints() {
    let mut props = RectProps::default();
    props.base.remove_common_dirty(Rect::UNINITIALIZED);
    props.border_widths = BorderWidths::all(1.0);
    props
        .border_color
        .set_value(Brush::Solid(Color::rgb(255, 255, 255)));
    props.shadows = Some(Box::new(super::shadow::stack::Shadows::single(
        RectShadow::new(0.0, 1.0, 2.0),
        Color::TRANSPARENT.into(),
    )));

    assert_eq!(rect_image_sync_flags(&props, true), [true, true, true]);

    props.border_widths = BorderWidths::default();
    props.shadows = None;
    assert_eq!(rect_image_sync_flags(&props, true), [true, false, false]);
}

#[test]
fn radius_state_rebinding_and_plain_assignment_remove_stale_watchers() {
    let dirty_flag = Flag::new(1);
    let dirty = Rc::new(Cell::new(Flag::from(0)));
    let redraw = Rc::new(Cell::new(false));
    let first = StateCell::new(BorderRadius::all(4.0));
    let second = StateCell::new(BorderRadius::all(8.0));
    let mut radius: VariableCell<BorderRadius> = BorderRadius::default().into();

    handle_cell_arg(
        ElementId::new(1),
        &mut radius,
        dirty.clone(),
        redraw.clone(),
        dirty_flag,
        &first,
    );
    dirty.set(Flag::from(0));
    first.set(BorderRadius::all(5.0));
    assert!(dirty.get().contains(dirty_flag));

    handle_cell_arg(
        ElementId::new(1),
        &mut radius,
        dirty.clone(),
        redraw.clone(),
        dirty_flag,
        &second,
    );
    dirty.set(Flag::from(0));
    first.set(BorderRadius::all(6.0));
    assert!(!dirty.get().contains(dirty_flag));
    second.set(BorderRadius::all(9.0));
    assert!(dirty.get().contains(dirty_flag));

    handle_cell_arg(
        ElementId::new(1),
        &mut radius,
        dirty.clone(),
        redraw,
        dirty_flag,
        BorderRadius::all(2.0),
    );
    dirty.set(Flag::from(0));
    second.set(BorderRadius::all(10.0));
    assert!(!dirty.get().contains(dirty_flag));
    assert_eq!(radius.get(), BorderRadius::all(2.0));
}

#[test]
fn derived_radius_binding_tracks_its_root_state() {
    let dirty_flag = Flag::new(1);
    let dirty = Rc::new(Cell::new(Flag::from(0)));
    let redraw = Rc::new(Cell::new(false));
    let root = StateCell::new(4.0);
    let derived = DerivedCell::new(BorderRadius::default());
    derived.bind_cell(&root, BorderRadius::all);
    let mut radius: VariableCell<BorderRadius> = BorderRadius::default().into();

    handle_cell_arg(
        ElementId::new(1),
        &mut radius,
        dirty.clone(),
        redraw,
        dirty_flag,
        &derived,
    );
    dirty.set(Flag::from(0));
    root.set(7.0);

    assert_eq!(radius.get(), BorderRadius::all(7.0));
    assert!(dirty.get().contains(dirty_flag));
}

#[test]
fn devtools_style_layer_preserves_and_restores_rect_state_bindings() {
    crate::testing::with_build_context(|ctx| {
        let opacity = StateCell::new(0.7);
        let radius = StateCell::new(BorderRadius::all(4.0));
        let mut rect = Rect::build(ctx).unwrap();
        rect.opacity(&opacity).border_radius(&radius);
        rect.props.base.width = 100.0;
        rect.props.base.height = 100.0;
        assert!(rect.props.devtools_style.is_none());
        assert_eq!(
            rect.set_devtools_style_override(
                crate::devtools::DevtoolsStyleProperty::TextFontSize,
                12.0,
            ),
            Err(crate::devtools::DevtoolsOverrideError::UnsupportedProperty)
        );
        assert!(rect.props.devtools_style.is_none());

        rect.set_devtools_style_override(crate::devtools::DevtoolsStyleProperty::RectOpacity, 0.35)
            .unwrap();
        rect.set_devtools_style_override(
            crate::devtools::DevtoolsStyleProperty::RectRadiusTopLeft,
            12.0,
        )
        .unwrap();
        opacity.set(0.9);
        radius.set(BorderRadius::all(8.0));

        assert!(rect.props.devtools_style.is_some());
        assert_eq!(rect.props.effective_opacity(), 0.35);
        assert_eq!(
            rect.props.effective_border_radius(100.0, 30.0).0.top_left,
            12.0
        );
        assert_eq!(
            rect.props.effective_border_radius(100.0, 30.0).0.top_right,
            8.0
        );

        rect.clear_devtools_style_overrides();
        assert!(rect.props.devtools_style.is_none());
        assert_eq!(rect.props.effective_opacity(), 0.9);
        assert_eq!(
            rect.props.effective_border_radius(100.0, 30.0).0,
            BorderRadius::all(8.0)
        );
    });
}

#[test]
fn radius_resolution_rejects_invalid_fixed_values_and_resolves_pills() {
    for value in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(
            resolved_border_radius(
                BorderRadius::all(value),
                BorderRadiusMode::Fixed,
                100.0,
                20.0
            )
            .is_err()
        );
    }
    assert_eq!(
        resolved_border_radius(
            BorderRadius::all(200.0),
            BorderRadiusMode::Fixed,
            100.0,
            20.0
        )
        .unwrap(),
        BorderRadius::all(10.0)
    );
    assert_eq!(
        resolved_border_radius(BorderRadius::default(), BorderRadiusMode::Pill, 100.0, 20.0,)
            .unwrap(),
        BorderRadius::all(10.0)
    );
}

// Root-cause regression: Tileink clamps oversized paint radii to the shortest side, so hit
// testing must resolve the same geometry before evaluating the rounded rectangle.
#[test]
fn oversized_radius_keeps_the_visible_center_interactive() {
    let shape = crate::interaction::hit_test::rect::Rect::try_new(
        0.0,
        0.0,
        100.0,
        20.0,
        BorderRadius::all(999.0),
    )
    .unwrap();

    assert!(shape.contains_point(50.0, 10.0));
    assert!(shape.contains_point(20.0, 10.0));
    assert!(!shape.contains_point(0.0, 0.0));
}

// Model a successful retained paint after validating through the real layout path. Geometry
// invalidation must survive until that paint, including while hidden or after a failed frame.
fn finish_rect_paint(rect: &mut Rect) {
    rect.props
        .base
        .remove_common_dirty(Rect::UNINITIALIZED | Rect::SIZE_DIRTY);
    rect.props
        .base
        .remove_dirty(Rect::BORDER_DIRTY | Rect::OPACITY_DIRTY | Rect::SHADOW_DIRTY);
}

#[test]
fn retained_rect_revalidates_bound_styles_while_hidden_or_zero_sized() {
    for (visible, extent) in [(true, 40.0), (false, 40.0), (true, 0.0)] {
        crate::testing::with_build_context(|ctx| {
            let opacity = StateCell::new(1.0);
            let radius = StateCell::new(BorderRadius::all(2.0));
            let mut rect = Rect::build(ctx).unwrap();
            rect.width(crate::prelude::px(40.0))
                .height(crate::prelude::px(40.0))
                .opacity(&opacity)
                .border_radius(&radius);
            crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
            finish_rect_paint(&mut rect);
            rect.visible(visible).width(crate::prelude::px(extent));
            for _ in 0..2 {
                opacity.set(f32::NAN);
                for _ in 0..2 {
                    assert!(rect.before_compute_layout(ctx, true).is_err());
                    assert!(rect.props.base.is_dirty(Rect::OPACITY_DIRTY));
                }
                opacity.set(0.5);
                radius.set(BorderRadius::all(-1.0));
                assert!(rect.before_compute_layout(ctx, true).is_err());
                radius.set(BorderRadius::all(3.0));
                crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
                assert!(
                    rect.props
                        .base
                        .is_dirty(Rect::BORDER_DIRTY | Rect::OPACITY_DIRTY)
                );
            }
        });
    }
}

#[test]
fn retained_rect_revalidates_static_styles_and_removed_overrides() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(crate::prelude::px(40.0))
            .height(crate::prelude::px(30.0));
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
        finish_rect_paint(&mut rect);
        rect.shadow(RectShadow::new(0.0, 0.0, -1.0), Color::BLACK);
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.clear_shadow().opacity(f32::INFINITY);
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.set_devtools_style_override(crate::devtools::DevtoolsStyleProperty::RectOpacity, 0.5)
            .unwrap();
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
        finish_rect_paint(&mut rect);
        rect.clear_devtools_style_overrides();
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.opacity(1.0).border_radius(BorderRadius::all(-1.0));
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.pill_border_radius();
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
        finish_rect_paint(&mut rect);
        rect.border_widths(BorderWidths::all(-1.0));
        assert!(crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).is_err());
        rect.border_widths(BorderWidths::all(1.0));
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
    });
}

#[test]
fn retained_rect_revalidates_a_binding_changed_after_layout_preparation() {
    crate::testing::with_build_context(|ctx| {
        let opacity = StateCell::new(1.0);
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(crate::prelude::px(40.0))
            .height(crate::prelude::px(30.0))
            .opacity(&opacity);
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
        finish_rect_paint(&mut rect);
        rect.before_compute_layout(ctx, true).unwrap();
        ctx.compute_layout(rect.id(), (64.0, 64.0)).unwrap();
        let mut global_pos = Default::default();
        let mut layout_pos = Default::default();
        let mut redraw = false;
        for value in [f32::NAN, 0.5] {
            opacity.set(value);
            let result = crate::scene::finalize::finalize_root_scene(
                rect.as_mut(),
                ctx,
                &mut global_pos,
                &mut layout_pos,
                false,
                ctx.default_font,
                &mut redraw,
            );
            assert_eq!(result.is_ok(), value.is_finite());
            assert!(rect.props.base.is_dirty(Rect::OPACITY_DIRTY));
        }
    });
}

#[test]
fn unpainted_rect_consumes_validation_without_consuming_paint_invalidation() {
    crate::testing::with_build_context(|ctx| {
        let opacity = StateCell::new(1.0);
        let radius = StateCell::new(BorderRadius::all(2.0));
        let mut rect = Rect::build(ctx).unwrap();
        rect.visible(false).opacity(&opacity).border_radius(&radius);
        assert!(rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        for _ in 0..2 {
            crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
            assert!(!rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
            assert!(rect.props.base.is_common_dirty(Rect::UNINITIALIZED));
            assert!(
                rect.props
                    .base
                    .is_dirty(Rect::BORDER_DIRTY | Rect::OPACITY_DIRTY)
            );
        }
        // Root regression: paint flags stay pending while hidden. A separate validation bit
        // must still observe subsequent bindings, retry failures and consume successful checks.
        opacity.set(f32::NAN);
        for _ in 0..2 {
            assert!(rect.before_compute_layout(ctx, true).is_err());
            assert!(rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        }
        opacity.set(0.5);
        rect.before_compute_layout(ctx, true).unwrap();
        assert!(!rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        radius.set(BorderRadius::all(-1.0));
        assert!(rect.before_compute_layout(ctx, true).is_err());
        radius.set(BorderRadius::all(4.0));
        rect.visible(true);
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (64.0, 64.0)).unwrap();
        assert!(!rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        assert!(rect.props.base.is_common_dirty(Rect::UNINITIALIZED));
    });
}

#[test]
fn unpainted_rect_rebinding_and_shadow_changes_revalidate_geometry() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.before_compute_layout(ctx, true).unwrap();
        let opacity = StateCell::new(f32::INFINITY);
        rect.opacity(&opacity);
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.opacity(1.0);
        rect.before_compute_layout(ctx, true).unwrap();
        // Replacing a subscription must not leave validation attached to the old binding.
        opacity.set(f32::NAN);
        assert!(!rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        rect.shadow(RectShadow::new(0.0, 0.0, -1.0), Color::BLACK);
        assert!(rect.before_compute_layout(ctx, true).is_err());
        rect.clear_shadow();
        rect.before_compute_layout(ctx, true).unwrap();
        assert!(!rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
    });
}

#[test]
fn reactive_border_widths_commit_layout_and_paint_geometry_together() {
    use crate::{layout::layout::StyleExt, var::StateCell};
    #[macros::component(hierarchy:root {child})]
    struct BorderHost {
        #[child]
        root: Rect,
        #[child]
        child: Rect,
    }
    crate::testing::with_build_context(|ctx| {
        let widths = StateCell::new(BorderWidths::all(2.0));
        let mut host = BorderHost::build(ctx).unwrap();
        host.root
            .border_widths(&widths)
            .width(crate::prelude::px(60.0))
            .height(crate::prelude::px(40.0));
        host.child
            .width(crate::prelude::px(10.0))
            .height(crate::prelude::px(10.0));
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(host.child.get_base().world_bounds().x0, 2.0);
        let next = BorderWidths {
            left: 5.0,
            top: 3.0,
            right: 0.0,
            bottom: 1.0,
        };
        widths.set(next);
        assert!(host.root.props.base.is_dirty(Rect::BORDER_WIDTHS_DIRTY));
        crate::testing::semantic_snapshot(host.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(host.child.get_base().world_bounds().x0, 5.0);
        assert_eq!(host.child.get_base().world_bounds().y0, 3.0);
        assert_eq!(host.root.props.border_widths, next);
        assert!(!host.root.props.base.is_dirty(Rect::BORDER_WIDTHS_DIRTY));
        host.root.border_color(crate::Color::BLACK);
        assert!(!host.root.props.base.is_dirty(Rect::BORDER_WIDTHS_DIRTY));
    });
}
#[test]
fn reactive_border_widths_rebinding_static_assignment_and_unmount_retire_sources() {
    crate::testing::with_build_context(|ctx| {
        let old = crate::var::StateCell::new(BorderWidths::all(1.0));
        let current = crate::var::StateCell::new(BorderWidths::all(2.0));
        let mut rect = Rect::build(ctx).unwrap();
        assert!(rect.props.border_widths_source.is_none());
        rect.border_widths(&old).border_widths(&current);
        ctx.redraw_signal.set(false);
        old.set(BorderWidths::all(9.0));
        assert!(!ctx.redraw_signal.get());
        rect.border_widths(BorderWidths::all(3.0));
        assert!(rect.props.border_widths_source.is_none());
        ctx.redraw_signal.set(false);
        current.set(BorderWidths::all(8.0));
        assert!(!ctx.redraw_signal.get());
        rect.border_widths(&current);
        rect.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        current.set(BorderWidths::all(7.0));
        assert!(!ctx.redraw_signal.get());
    });
}
#[test]
fn reactive_border_widths_reject_invalid_inputs_before_layout_and_can_recover() {
    crate::testing::with_build_context(|ctx| {
        let source = crate::var::StateCell::new(BorderWidths::all(1.0));
        let mut rect = Rect::build(ctx).unwrap();
        rect.border_widths(&source);
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (100.0, 100.0)).unwrap();
        for invalid in [-1.0, f32::NAN, f32::INFINITY] {
            source.set(BorderWidths::all(invalid));
            assert!(rect.before_compute_layout(ctx, true).is_err());
            assert_eq!(rect.props.border_widths, BorderWidths::all(1.0));
            source.set(BorderWidths::all(1.0));
            crate::testing::semantic_snapshot(rect.as_mut(), ctx, (100.0, 100.0)).unwrap();
        }
    });
}

#[test]
fn shadow_geometry_publications_invalidate_paint_and_validation_but_not_layout() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let source = crate::var::StateCell::new(RectShadow::new(0.0, 1.0, 1.0));
        rect.shadow(&source, crate::Color::BLACK);
        rect.props.base.remove_common_dirty(Rect::LAYOUT_DIRTY);
        rect.props
            .base
            .remove_dirty(Rect::SHADOW_DIRTY | Rect::GEOMETRY_VALIDATION_DIRTY);
        ctx.redraw_signal.set(false);
        source.set(RectShadow::new(2.0, 3.0, 4.0));
        assert!(rect.props.base.is_dirty(Rect::SHADOW_DIRTY));
        assert!(rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        assert!(!rect.props.base.is_common_dirty(Rect::LAYOUT_DIRTY));
        assert!(ctx.redraw_signal.get());
    });
}

#[test]
fn backdrop_blur_is_paint_only_and_rebinding_clear_and_unmount_release_sources() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let old = StateCell::new(4.0);
        let current = StateCell::new(2.0);
        assert_eq!(rect.get_backdrop_blur(), None);
        rect.backdrop_blur(&old);
        rect.props.base.remove_common_dirty(Rect::LAYOUT_DIRTY);
        rect.props
            .base
            .remove_dirty(Rect::BACKDROP_DIRTY | Rect::GEOMETRY_VALIDATION_DIRTY);
        ctx.redraw_signal.set(false);
        old.set(6.0);
        assert_eq!(rect.get_backdrop_blur(), Some(6.0));
        assert!(rect.props.base.is_dirty(Rect::BACKDROP_DIRTY));
        assert!(rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        assert!(!rect.props.base.is_common_dirty(Rect::LAYOUT_DIRTY));
        assert!(ctx.redraw_signal.get());
        rect.backdrop_blur(&current);
        ctx.redraw_signal.set(false);
        old.set(9.0);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(rect.get_backdrop_blur(), Some(2.0));
        rect.clear_backdrop_blur();
        ctx.redraw_signal.set(false);
        current.set(8.0);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(rect.get_backdrop_blur(), None);
        rect.backdrop_blur(&current);
        rect.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        current.set(3.0);
        assert!(!ctx.redraw_signal.get());
    });
}

#[test]
fn backdrop_blur_rejects_invalid_sigma_even_while_hidden_and_recovers() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let sigma = StateCell::new(4.0);
        rect.width(crate::prelude::px(40.0))
            .height(crate::prelude::px(30.0));
        rect.backdrop_blur(&sigma).visible(false);
        for invalid in [-1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            sigma.set(invalid);
            assert!(rect.before_compute_layout(ctx, true).is_err());
            sigma.set(4.0);
            assert!(!rect.before_compute_layout(ctx, true).unwrap());
        }
        sigma.set(0.0);
        rect.visible(true);
        crate::testing::semantic_snapshot(rect.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(rect.get_backdrop_blur(), Some(0.0));
    });
}

#[test]
fn backdrop_saturation_is_reactive_paint_and_retires_its_binding() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let source = StateCell::new(1.5);
        rect.backdrop_saturation(&source);
        rect.props.base.remove_common_dirty(Rect::LAYOUT_DIRTY);
        rect.props
            .base
            .remove_dirty(Rect::BACKDROP_DIRTY | Rect::GEOMETRY_VALIDATION_DIRTY);
        source.set(0.0);
        assert_eq!(rect.get_backdrop_saturation(), Some(0.0));
        assert!(rect.props.base.is_dirty(Rect::BACKDROP_DIRTY));
        assert!(!rect.props.base.is_common_dirty(Rect::LAYOUT_DIRTY));
        for invalid in [-1.0, f32::NAN, f32::INFINITY] {
            source.set(invalid);
            assert!(rect.before_compute_layout(ctx, true).is_err());
        }
        rect.clear_backdrop_saturation();
        ctx.redraw_signal.set(false);
        source.set(2.0);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(rect.get_backdrop_saturation(), None);
        rect.before_compute_layout(ctx, true).unwrap();
    });
}

#[test]
fn border_style_is_paint_only_and_rebinding_retires_the_previous_source() {
    use crate::props::BorderStyle;
    crate::testing::with_build_context(|ctx| {
        let mut r = Rect::build(ctx).unwrap();
        r.width(crate::prelude::px(160.))
            .height(crate::prelude::px(58.))
            .border(crate::prelude::px(1.));
        let source = StateCell::new(BorderStyle::Solid);
        r.border_style(&source);
        crate::testing::semantic_snapshot(r.as_mut(), ctx, (180., 80.)).unwrap();
        let generation = ctx.tree.structure_generation();
        source.set(BorderStyle::Dashed);
        assert!(r.get_base().is_dirty(Rect::BORDER_DIRTY));
        assert!(!r.get_base().is_common_dirty(Rect::LAYOUT_DIRTY));
        assert_eq!(r.get_border_style(), BorderStyle::Dashed);
        r.border_style(BorderStyle::Solid);
        source.set(BorderStyle::Solid);
        source.set(BorderStyle::Dashed);
        assert_eq!(r.get_border_style(), BorderStyle::Solid);
        assert_eq!(ctx.tree.structure_generation(), generation);
    });
}

// CSS permits an individual corner beyond half a side when adjacent sums still fit.
// Independently clamping it changes both the silhouette and pointer/clip geometry.
#[test]
fn css_corner_normalization_preserves_non_overlapping_large_single_corners() {
    let authored = BorderRadius::top_left(6.0);
    assert_eq!(
        resolved_border_radius(authored, BorderRadiusMode::Fixed, 8.0, 8.0).unwrap(),
        authored
    );
    let shape =
        crate::interaction::hit_test::rect::Rect::try_new(0., 0., 8., 8., authored).unwrap();
    assert!(!shape.contains_point(2., 1.));
    assert!(
        !shape.contains_point(5., 0.01),
        "the arc extends beyond the rectangle's midpoint"
    );
    assert!(shape.contains_point(6., 0.1));
    assert!(shape.contains_point(4., 4.));
    assert!(shape.contains_point(0.1, 7.9));
}

#[test]
fn css_corner_normalization_scales_every_corner_by_the_same_adjacent_edge_constraint() {
    let authored = BorderRadius {
        top_left: 12.,
        top_right: 8.,
        bottom_left: 2.,
        bottom_right: 6.,
    };
    let actual = resolved_border_radius(authored, BorderRadiusMode::Fixed, 12., 10.).unwrap();
    for (actual, expected) in [
        (actual.top_left, 7.2),
        (actual.top_right, 4.8),
        (actual.bottom_left, 1.2),
        (actual.bottom_right, 3.6),
    ] {
        assert!((actual - expected).abs() < 0.000_001);
    }
}

#[test]
fn css_corner_normalization_remains_finite_for_empty_tiny_and_extreme_boxes() {
    for extent in [0., f32::from_bits(1), 1e-30, 8., f32::MAX] {
        let actual = resolved_border_radius(
            BorderRadius::top_left(f32::MAX),
            BorderRadiusMode::Fixed,
            extent,
            extent,
        )
        .unwrap();
        assert_eq!(actual, BorderRadius::top_left(extent));
        assert!(
            resolved_border_radius(
                BorderRadius::all(f32::NAN),
                BorderRadiusMode::Fixed,
                extent,
                extent,
            )
            .is_err()
        );
    }
}
