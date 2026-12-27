use super::*;
use gfx_ui::{build::Widget, elements::Rect, testing::with_build_context};

#[test]
fn scale_preserves_the_resolved_anchor_edge_and_stays_invertible() {
    use PopoverPlacement::*;
    use gfx_ui::rendering::backend::kurbo::Point;
    for (placement, anchor) in [
        (BottomStart, Point::ORIGIN),
        (TopEnd, Point::new(0.0, 100.0)),
        (Right, Point::ORIGIN),
        (LeftStart, Point::new(200.0, 0.0)),
    ] {
        for p in [0.0, 0.25, 0.75, 1.0] {
            let pose = transform(placement, (200.0, 100.0), p);
            assert_eq!(pose * anchor, anchor);
            assert!(pose.determinant() > 0.0);
        }
        assert_eq!(transform(placement, (200.0, 100.0), 1.0), Affine::IDENTITY);
    }
}

#[test]
fn exit_keeps_paint_but_disables_interaction_and_reversal_preserves_the_sample() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let open = StateCell::new(false);
        let presented = StateCell::new(false);
        let progress = StateCell::new(0.0);
        let _motion = PopupMotion::new(
            ctx,
            owner.as_mut(),
            open.clone(),
            presented.clone(),
            progress.clone(),
            DEFAULT_TRANSITION,
        )
        .unwrap();
        open.set(true);
        assert!(presented.get_val());
        ctx.motion_manager.update_animations().unwrap();
        let id = ctx.motion_manager.get_component_animations(&owner.id())[0];
        {
            let mut animation = ctx.motion_manager.get_mut(id).unwrap();
            animation.seek(Duration::from_millis(100));
        }
        ctx.motion_manager.update_animations().unwrap();
        let sampled = progress.get_val();
        // Motion's standard EaseOut replaces the removed quintic implementation.
        assert!((0.68..0.70).contains(&sampled), "Motion EaseOut: {sampled}");
        open.set(false);
        assert!(presented.get_val());
        assert!(!owner.interaction_handle().is_enabled());
        assert_eq!(progress.get_val(), sampled);
        open.set(true);
        assert!(presented.get_val());
        assert_eq!(progress.get_val(), sampled);
        open.set(false);
        ctx.motion_manager.update_animations().unwrap();
        ctx.motion_manager
            .get_mut(id)
            .unwrap()
            .seek(Duration::from_millis(250));
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(progress.get_val(), 0.0);
        assert!(!presented.get_val());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn instant_and_zero_duration_own_no_animation_and_fast_close_cancels_entrance() {
    for transition in [
        MotionPolicy::Instant,
        MotionPolicy::Animated(Duration::ZERO),
        DEFAULT_TRANSITION,
    ] {
        with_build_context(|ctx| {
            let mut owner = Rect::build(ctx).unwrap();
            let open = StateCell::new(false);
            let presented = StateCell::new(false);
            let progress = StateCell::new(0.0);
            let _motion = PopupMotion::new(
                ctx,
                owner.as_mut(),
                open.clone(),
                presented.clone(),
                progress.clone(),
                transition,
            )
            .unwrap();
            if transition.duration().is_none() {
                assert!(
                    ctx.motion_manager
                        .get_component_animations(&owner.id())
                        .is_empty()
                );
            }
            open.set(true);
            open.set(false);
            ctx.motion_manager.update_animations().unwrap();
            assert!(!presented.get_val());
            assert_eq!(progress.get_val(), 0.0);
            assert!(!ctx.motion_manager.has_running_animations());
        });
    }
}

#[test]
fn unmount_cancels_pending_motion_and_releases_the_open_observer() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let open = StateCell::new(false);
        let presented = StateCell::new(false);
        let progress = StateCell::new(0.0);
        let _motion = PopupMotion::new(
            ctx,
            owner.as_mut(),
            open.clone(),
            presented.clone(),
            progress.clone(),
            DEFAULT_TRANSITION,
        )
        .unwrap();
        open.set(true);
        owner.drop_widget(ctx).unwrap();
        assert!(!presented.get_val());
        open.set(false);
        open.set(true);
        ctx.motion_manager.update_animations().unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
        assert!(!presented.get_val());
    });
}

// Hiding a page during exit must retire the popup, not cancel its only completion callback
// while keeping it presented. Otherwise the next open can miss its visibility/anchor hooks.
#[test]
fn hiding_a_closing_popup_retires_presence_before_the_next_open() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let open = StateCell::new(true);
        let presented = StateCell::new(false);
        let progress = StateCell::new(1.0);
        let motion = PopupMotion::new(
            ctx,
            owner.as_mut(),
            open.clone(),
            presented.clone(),
            progress.clone(),
            DEFAULT_TRANSITION,
        )
        .unwrap();
        open.set(false);
        motion.suspend();
        assert!(!presented.get_val());
        ctx.motion_manager.update_animations().unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
        open.set(true);
        assert!(presented.get_val());
        assert_eq!(progress.get_val(), 0.0);
    });
}
