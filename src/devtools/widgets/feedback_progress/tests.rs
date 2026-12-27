use super::*;
use gfx_ui::{build::Widget, elements::Rect, testing::with_build_context};

#[test]
fn feedback_reaches_exact_endpoints_and_retired_owners_stay_inert() {
    with_build_context(|ctx| {
        for (current, active, target) in [
            (f32::EPSILON / 2.0, false, 0.0),
            (1.0 - f32::EPSILON / 2.0, true, 1.0),
        ] {
            let mut owner = Rect::build(ctx).unwrap();
            let progress = StateCell::new(current);
            let feedback = FeedbackProgress::new(
                ctx,
                owner.as_mut(),
                progress.clone(),
                Some(MotionPolicy::Animated(Duration::from_millis(100))),
            );
            let animation = ctx.motion_manager.get_component_animations(&owner.id())[0];
            feedback.apply(active);
            ctx.motion_manager.update_animations().unwrap();
            ctx.motion_manager
                .get_mut(animation)
                .unwrap()
                .seek(Duration::from_secs(1));
            ctx.motion_manager.update_animations().unwrap();
            assert_eq!(
                progress.get_val(),
                target,
                "a nonzero transition must reach its endpoint"
            );
            feedback.settle(!active);
            assert_eq!(progress.get_val(), 1.0 - target);
            feedback.settle(active);
            assert_eq!(progress.get_val(), target);
            ctx.motion_manager.remove_component_animations(&owner.id());
            let accepted = progress.get_val();
            feedback.apply(!active);
            assert_eq!(
                progress.get_val(),
                accepted,
                "a removed trigger cannot publish a fallback sample"
            );
            assert!(!ctx.motion_manager.has_running_animations());
        }
    });
}
