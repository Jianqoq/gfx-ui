use super::*;
use crate::{
    Brush, Color,
    layout::StyleExt,
    motion::{Ease, StyleTransition},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
fn settle(rect: &mut Rect, ctx: &mut BuildContext) {
    settled_semantic_snapshot(rect, ctx, (300., 120.)).unwrap();
}
fn seek(rect: &mut Rect, ctx: &mut BuildContext, time: u64) {
    ctx.motion_manager.update_animations().unwrap();
    for id in ctx.motion_manager.get_component_animations(&rect.id()) {
        ctx.motion_manager.pause_animation(id);
    }
    ctx.motion_manager
        .seek_component_animations(&rect.id(), Duration::from_millis(time))
        .unwrap();
    ctx.motion_manager.update_animations().unwrap();
    settle(rect, ctx);
}
#[test]
fn automatic_styles_keep_authored_sources_and_animate_the_actual_layout() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let width = StateCell::new(taffy::Dimension::length(40.));
        rect.width(&width).height(px(20.));
        rect.style_transition(
            ctx,
            Some(
                StyleTransition::new(MotionPolicy::Animated(Duration::from_millis(100)))
                    .easing(Ease::Linear),
            ),
        )
        .unwrap();
        settle(&mut rect, ctx);
        width.set(taffy::Dimension::length(100.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 40.);
        let style: taffy::Style = rect.style().clone().into();
        assert_eq!(style.size.width, taffy::Dimension::length(100.));
        seek(&mut rect, ctx, 50);
        assert_eq!(rect.get_size().0, 70.);
        seek(&mut rect, ctx, 100);
        assert_eq!(rect.get_size().0, 100.);
        width.set(taffy::Dimension::length(160.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 100.);
        rect.style_transition(ctx, None).unwrap();
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 160.);
        assert!(
            ctx.motion_manager
                .get_component_animations(&rect.id())
                .is_empty()
        );
    });
}
#[test]
fn automatic_colors_use_oklab_and_paint_only_updates_do_not_change_layout() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let color = StateCell::new(Color::RED);
        rect.width(px(100.))
            .height(px(40.))
            .color_in(&color, crate::motion::StyleColorSpace::Oklab)
            .border_color_in(&color, crate::motion::StyleColorSpace::Oklab);
        rect.style_transition(
            ctx,
            Some(
                StyleTransition::new(MotionPolicy::Animated(Duration::from_millis(100)))
                    .easing(Ease::Linear),
            ),
        )
        .unwrap();
        settle(&mut rect, ctx);
        color.set(Color::BLUE);
        settle(&mut rect, ctx);
        assert_eq!(*rect.props.paint_color(), Brush::Solid(Color::RED));
        seek(&mut rect, ctx, 50);
        let Brush::Solid(actual) = *rect.props.paint_color() else {
            panic!("solid color")
        };
        assert!(
            (i16::from(actual.r) - 140).abs() <= 1
                && (i16::from(actual.g) - 83).abs() <= 1
                && (i16::from(actual.b) - 162).abs() <= 1
        );
        assert_eq!(*rect.props.paint_border(), Brush::Solid(actual));
        assert_eq!(rect.get_size(), (100., 40.));
        assert_eq!(*rect.props.color.get(), Brush::Solid(Color::BLUE));
        seek(&mut rect, ctx, 100);
        assert_eq!(*rect.props.paint_color(), Brush::Solid(Color::BLUE));
    });
}
#[test]
fn instant_policy_is_live_and_never_allocates_an_idle_animation() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let policy = StateCell::new(MotionPolicy::Instant);
        let width = StateCell::new(taffy::Dimension::length(40.));
        rect.width(&width).height(px(20.));
        let config = StyleTransition::controlled(&policy).easing(Ease::Linear);
        rect.style_transition(ctx, Some(config.clone())).unwrap();
        settle(&mut rect, ctx);
        width.set(taffy::Dimension::length(100.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 100.);
        assert!(
            ctx.motion_manager
                .get_component_animations(&rect.id())
                .is_empty()
        );
        policy.set(MotionPolicy::Animated(Duration::from_millis(100)));
        width.set(taffy::Dimension::length(200.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 100.);
        rect.style_transition(ctx, Some(config)).unwrap();
        assert_eq!(
            ctx.motion_manager
                .get_component_animations(&rect.id())
                .len(),
            1
        );
        policy.set(MotionPolicy::Instant);
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 200.);
    });
}
#[test]
fn auto_dimensions_and_hidden_sources_do_not_create_fake_interpolation() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.)).height(px(20.));
        rect.style_transition(
            ctx,
            Some(StyleTransition::new(MotionPolicy::Animated(
                Duration::from_millis(100),
            ))),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.width(px(100.)).visible(false);
        settle(&mut rect, ctx);
        rect.visible(true);
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 100.);
        rect.width(taffy::Dimension::auto());
        settle(&mut rect, ctx);
        rect.width(px(160.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 160.);
        assert!(
            ctx.motion_manager
                .get_component_animations(&rect.id())
                .is_empty()
        );
    });
}
#[test]
fn foreign_configuration_is_rejected_before_retiring_the_working_surface() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.)).height(px(20.));
        rect.style_transition(
            ctx,
            Some(StyleTransition::new(MotionPolicy::Animated(
                Duration::from_millis(100),
            ))),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.width(px(100.));
        settle(&mut rect, ctx);
        with_build_context(|other| {
            assert!(rect.style_transition(other, None).is_err());
        });
        assert_eq!(
            ctx.motion_manager
                .get_component_animations(&rect.id())
                .len(),
            1
        );
        assert_eq!(rect.get_size().0, 40.);
    });
}

#[test]
fn instant_updates_of_an_idle_frame_are_the_next_animation_start() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let policy = StateCell::new(MotionPolicy::Animated(Duration::from_millis(100)));
        rect.width(px(40.)).height(px(20.));
        rect.style_transition(
            ctx,
            Some(StyleTransition::controlled(&policy).easing(Ease::Linear)),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.width(px(100.));
        settle(&mut rect, ctx);
        seek(&mut rect, ctx, 100);
        policy.set(MotionPolicy::Instant);
        rect.width(px(160.));
        settle(&mut rect, ctx);
        assert_eq!(rect.get_size().0, 160.);
        policy.set(MotionPolicy::Animated(Duration::from_millis(100)));
        rect.width(px(220.));
        settle(&mut rect, ctx);
        assert_eq!(
            rect.get_size().0,
            160.,
            "an idle driver must not retain its older pre-instant endpoint"
        );
    });
}

#[crate::macros::component(hierarchy:root {child})]
struct PercentCase {
    #[child]
    root: Rect,
    #[child]
    child: Rect,
}
#[test]
fn mixed_length_units_stay_discrete_at_the_official_taffy_tree_calc_boundary() {
    with_build_context(|ctx| {
        let mut case = PercentCase::build(ctx).unwrap();
        case.root.width(px(300.)).height(px(100.));
        case.child.width(px(100.)).height(px(20.));
        case.child
            .style_transition(
                ctx,
                Some(StyleTransition::new(MotionPolicy::Animated(
                    Duration::from_millis(100),
                ))),
            )
            .unwrap();
        settled_semantic_snapshot(case.as_mut(), ctx, (300., 100.)).unwrap();
        case.child.width(pct(50.));
        settled_semantic_snapshot(case.as_mut(), ctx, (300., 100.)).unwrap();
        assert_eq!(
            case.child.get_size().0,
            150.,
            "TaffyTree cannot resolve calc: never substitute the previous layout basis"
        );
    });
}

#[test]
fn native_numeric_mixing_keeps_css_easing_overshoot() {
    assert_eq!(
        Value::Number(40.).mix(Value::Number(100.), 1.2),
        Value::Number(112.)
    );
    assert_eq!(
        Value::Number(40.).mix(Value::Number(100.), -0.2),
        Value::Number(28.)
    );
}
#[test]
fn interrupted_frames_keep_displayed_values_and_css_reversal_shortening() {
    let mut frame = Frame::new(Value::Number(0.));
    let policy = MotionPolicy::Animated(Duration::from_millis(100));
    assert_eq!(
        frame.retarget(Value::Number(100.), policy),
        Some(Duration::from_millis(100))
    );
    frame.sample(0.5);
    assert_eq!(frame.current, Value::Number(50.));
    assert_eq!(
        frame.retarget(Value::Number(0.), policy),
        Some(Duration::from_millis(50))
    );
    assert_eq!(frame.current, Value::Number(50.));
}

#[test]
fn border_width_presentation_is_shared_by_layout_and_paint() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(100.))
            .height(px(40.))
            .border_widths(crate::props::BorderWidths::all(2.));
        rect.style_transition(
            ctx,
            Some(
                StyleTransition::new(MotionPolicy::Animated(Duration::from_millis(100)))
                    .easing(Ease::Linear),
            ),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.border_widths(crate::props::BorderWidths::all(6.));
        settle(&mut rect, ctx);
        assert_eq!(
            rect.props.paint_border_widths(),
            crate::props::BorderWidths::all(2.)
        );
        seek(&mut rect, ctx, 50);
        assert_eq!(ctx.tree.layout(rect.id()).unwrap().border.left, 4.);
        assert_eq!(
            rect.props.paint_border_widths(),
            crate::props::BorderWidths::all(4.)
        );
        assert_eq!(
            rect.props.border_widths,
            crate::props::BorderWidths::all(6.)
        );
    });
}
#[test]
fn retained_surfaces_retire_policy_subscriptions_with_the_window() {
    let mut retained = None;
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.)).height(px(20.));
        rect.style_transition(
            ctx,
            Some(StyleTransition::new(MotionPolicy::Animated(
                Duration::from_millis(100),
            ))),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.width(px(100.));
        settle(&mut rect, ctx);
        let runtime = rect.transitions.as_ref().unwrap();
        retained = Some((runtime.live.clone(), runtime.policy.clone(), rect));
    });
    let (live, policy, rect) = retained.unwrap();
    assert!(!live.get());
    assert!(policy.borrow().is_none());
    assert!(
        rect.transitions
            .as_ref()
            .unwrap()
            .tracks
            .values()
            .all(|track| !track.trigger.is_alive())
    );
}

#[test]
fn legacy_rgb_declarations_keep_the_browser_srgb_transition() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(100.)).height(px(40.)).color(Color::RED);
        rect.style_transition(
            ctx,
            Some(
                StyleTransition::new(MotionPolicy::Animated(Duration::from_millis(100)))
                    .easing(Ease::Linear),
            ),
        )
        .unwrap();
        settle(&mut rect, ctx);
        rect.color(Color::BLUE);
        settle(&mut rect, ctx);
        seek(&mut rect, ctx, 50);
        assert_eq!(
            *rect.props.paint_color(),
            Brush::Solid(Color::rgb(128, 0, 128))
        );
        assert_eq!(rect.props.color_space, crate::motion::StyleColorSpace::Srgb);
    });
}

#[test]
fn unconfigured_modern_colors_do_not_leave_transition_dirty() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(100.))
            .height(px(40.))
            .color_in(Color::RED, crate::motion::StyleColorSpace::Oklab);
        settle(&mut rect, ctx);
        assert!(
            !rect.props.base.is_dirty(Rect::STYLE_TRANSITION_DIRTY),
            "declaration metadata must not leave ordinary unconfigured surfaces permanently dirty"
        );
    });
}
