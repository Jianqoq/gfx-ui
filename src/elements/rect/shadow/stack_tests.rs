use crate::{
    Brush, Color,
    build::Widget,
    elements::rect::{Rect, RectShadow, RectShadowLayer},
    layout::StyleExt,
    var::{State, StateCell},
};
fn layer(offset: f32) -> RectShadowLayer {
    RectShadowLayer::new(RectShadow::new(offset, 1.0, 2.0).outer(), Color::BLACK)
}

#[test]
fn clearing_shadow_requests_a_frame_and_retires_geometry_and_brush_sources() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let geometry = crate::var::StateCell::new(RectShadow::new(0.0, 1.0, 2.0));
        let brush = crate::var::State::new(crate::Brush::Solid(crate::Color::BLACK));
        rect.shadow(&geometry, &brush);
        ctx.redraw_signal.set(false);
        rect.clear_shadow();
        assert!(
            ctx.redraw_signal.get(),
            "clearing a painted shadow must schedule removal even without another input"
        );
        assert_eq!(rect.get_shadow(), None);
        ctx.redraw_signal.set(false);
        geometry.set(RectShadow::new(1.0, 2.0, 3.0));
        brush.set(crate::Brush::Solid(crate::Color::WHITE));
        assert!(
            !ctx.redraw_signal.get(),
            "cleared property observers must be retired"
        );
    });
}

#[test]
fn shadow_list_publications_are_paint_only_and_replacement_clear_and_teardown_retire_all_sources() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let list = State::new(vec![layer(1.0), layer(2.0)]);
        let geometry = StateCell::new(RectShadow::new(1.0, 2.0, 3.0));
        let brush = State::new(Brush::Solid(Color::BLACK));
        rect.shadows(&list);
        assert_eq!(rect.get_shadows(), vec![layer(1.0), layer(2.0)]);
        rect.props.base.remove_common_dirty(Rect::LAYOUT_DIRTY);
        rect.props
            .base
            .remove_dirty(Rect::SHADOW_DIRTY | Rect::GEOMETRY_VALIDATION_DIRTY);
        ctx.redraw_signal.set(false);
        list.set(vec![layer(3.0)]);
        assert!(rect.props.base.is_dirty(Rect::SHADOW_DIRTY));
        assert!(rect.props.base.is_dirty(Rect::GEOMETRY_VALIDATION_DIRTY));
        assert!(!rect.props.base.is_common_dirty(Rect::LAYOUT_DIRTY));
        assert!(ctx.redraw_signal.get());
        rect.shadow(&geometry, &brush);
        ctx.redraw_signal.set(false);
        list.set(vec![layer(4.0)]);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(rect.get_shadow(), Some(geometry.get_val()));
        rect.shadows(&list);
        ctx.redraw_signal.set(false);
        geometry.set(RectShadow::new(4.0, 5.0, 6.0));
        brush.set(Brush::Solid(Color::WHITE));
        assert!(!ctx.redraw_signal.get());
        rect.clear_shadow();
        assert!(ctx.redraw_signal.get());
        ctx.redraw_signal.set(false);
        list.set(vec![layer(5.0)]);
        assert!(!ctx.redraw_signal.get());
        assert!(rect.get_shadows().is_empty());
        rect.shadows(&list);
        rect.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        list.set(vec![layer(6.0)]);
        assert!(!ctx.redraw_signal.get());
    });
}
#[test]
fn all_layer_geometry_is_validated_even_when_hidden_and_recoverable_after_a_rejected_publication() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let list = State::new(vec![layer(0.0)]);
        rect.shadows(&list).visible(false);
        let invalid = [
            RectShadow {
                offset_x: f32::NAN,
                ..layer(0.0).shadow
            },
            RectShadow {
                std_dev: -1.0,
                ..layer(0.0).shadow
            },
            RectShadow {
                strength: f32::INFINITY,
                ..layer(0.0).shadow
            },
            RectShadow {
                radius: Some(-1.0),
                ..layer(0.0).shadow
            },
        ];
        for geometry in invalid {
            list.set(vec![
                layer(0.0),
                RectShadowLayer::new(geometry, Color::WHITE),
            ]);
            assert!(rect.before_compute_layout(ctx, true).is_err());
            list.set(vec![layer(0.0), layer(2.0)]);
            assert!(!rect.before_compute_layout(ctx, true).unwrap());
        }
        list.set(Vec::new());
        assert!(!rect.before_compute_layout(ctx, true).unwrap());
        assert_eq!(rect.get_shadow(), None);
    });
}
#[test]
fn cloned_properties_share_current_layer_values_without_owning_the_original_observer() {
    crate::testing::with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let list = State::new(vec![layer(1.0)]);
        rect.shadows(&list);
        let cloned = rect.props.clone();
        list.set(vec![layer(2.0)]);
        assert_eq!(cloned.shadows.as_ref().unwrap().to_vec(), vec![layer(2.0)]);
        drop(cloned);
        ctx.redraw_signal.set(false);
        list.set(vec![layer(3.0)]);
        assert!(ctx.redraw_signal.get());
        let cloned = rect.props.clone();
        rect.clear_shadow();
        ctx.redraw_signal.set(false);
        list.set(vec![layer(4.0)]);
        assert!(!ctx.redraw_signal.get());
        assert_eq!(cloned.shadows.as_ref().unwrap().to_vec(), vec![layer(4.0)]);
    });
}
#[test]
fn css_layer_order_and_independent_paints_are_preserved_without_changing_single_shadow_semantics() {
    use super::stack::Shadows;
    let top = RectShadowLayer::new(
        RectShadow::new(1.0, 0.0, 0.0).outer(),
        Color::rgb(255, 0, 0),
    );
    let back = RectShadowLayer::new(
        RectShadow::new(2.0, 0.0, 0.0).outer(),
        Color::rgb(0, 0, 255),
    );
    let layers = Shadows::Layers(vec![top.clone(), back.clone()].into());
    let mut seen = Vec::new();
    layers
        .try_for_each(|geometry, color| {
            seen.push(RectShadowLayer::new(geometry, color.clone()));
            Ok(())
        })
        .unwrap();
    assert_eq!(seen, vec![back, top.clone()]);
    assert_eq!(layers.first(), Some(top.shadow));
    let single = Shadows::single(top.shadow, top.color.clone());
    assert_eq!(single.to_vec(), vec![top]);
}

#[test]
fn inactive_layer_brushes_are_never_requested_for_paint_or_resource_sync() {
    use super::stack::Shadows;
    let layers = Shadows::Layers(
        vec![
            RectShadowLayer::new(RectShadow::new(0.0, 0.0, 3.0).strength(0.0), Color::WHITE),
            RectShadowLayer::new(RectShadow::new(0.0, 0.0, 0.0), Color::WHITE),
            RectShadowLayer::new(RectShadow::new(0.0, 0.0, 0.0).outer(), Color::BLACK),
        ]
        .into(),
    );
    let mut seen = Vec::new();
    layers
        .try_for_each_paint(|_, brush| {
            assert_eq!(brush, &Brush::Solid(Color::BLACK));
            seen.push(brush.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(seen.len(), 1);
    let mut authored = 0;
    layers
        .try_for_each(|_, _| {
            authored += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(authored, 3, "inactive geometry still requires validation");
}
