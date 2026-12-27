use super::*;
use crate::{
    build::Widget,
    elements::{Rect, ScrollBarY},
    motion::{Motion, MotionProps, tween, visual},
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn scroll_values_preserve_fractional_input_and_feed_derived_native_outputs_in_one_frame() {
    with_build_context(|ctx| {
        ctx.scene.set_viewport_size((1000.0, 800.0)).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        let mut owner = Rect::build(ctx).unwrap();
        let controller = bar.controller();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&controller, Default::default())
            .unwrap();
        let derived = ctx
            .motion(owner.id())
            .unwrap()
            .values()
            .derive(std::slice::from_ref(&values.progress), |v| Ok(v[0] * 100.0))
            .unwrap();
        let output = StateCell::new(0.0);
        let native = output.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind(&derived, move |value| {
                native.set_if_changed(value);
                Ok(())
            })
            .unwrap();
        controller.set_offset(20.25).unwrap();
        controller.set_offset(30.5).unwrap();
        controller.set_offset(40.75).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.position.get(), 40.75);
        assert_eq!(values.progress.get(), 40.75 / 800.0);
        assert_eq!(output.get_val(), 40.75 / 8.0);
        assert!(!ctx.motion_manager.has_running_animations());
        owner.drop_widget(ctx).unwrap();
        assert!(!values.is_alive());
        ctx.redraw_signal.set(false);
        controller.set_offset(40.875).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
        assert_eq!(values.position.get(), 40.75);
    });
}
#[test]
fn viewport_offsets_follow_window_resize_and_unused_outputs_release_their_source() {
    with_build_context(|ctx| {
        ctx.scene.set_viewport_size((1000.0, 800.0)).unwrap();
        let owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        let controller = bar.controller();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(
                &controller,
                ScrollOptions {
                    offsets: Some(vec!["0px".parse().unwrap(), "100vh".parse().unwrap()]),
                    ..Default::default()
                },
            )
            .unwrap();
        controller.set_offset(400.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.5);
        ctx.scene.set_viewport_size((1000.0, 1600.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.25);
        drop(values);
        assert!(!ctx.motion_manager.has_running_animations());
        controller.set_offset(400.25).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn binding_errors_defer_completion_until_the_final_native_output_is_accepted() {
    with_build_context(|ctx| {
        let mut owner = Motion::<Rect>::build(ctx).unwrap();
        owner
            .configure_motion(ctx, MotionProps::new().animate(visual().opacity(1.0)))
            .unwrap();
        let value = MotionValue::new(0.0).unwrap();
        let reject = Rc::new(Cell::new(true));
        let bad = reject.clone();
        let output = StateCell::new(0.0);
        let native = output.clone();
        let binding = ctx
            .motion(owner.id())
            .unwrap()
            .bind(&value, move |value| {
                if bad.get() {
                    anyhow::bail!("native output rejected");
                }
                native.set(value);
                Ok(())
            })
            .unwrap();
        let completed = Rc::new(Cell::new(0));
        let count = completed.clone();
        let observed = output.clone();
        let handle = ctx
            .motion(owner.id())
            .unwrap()
            .register(
                gfx_motion::Keyframes::new([0.0, 1.0], 100.0).unwrap(),
                tween(100.0),
                move |sample, time| {
                    value.set(sample.value, time)?;
                    Ok(())
                },
                Some(Box::new(move || {
                    assert_eq!(observed.get_val(), 1.0);
                    count.set(count.get() + 1);
                })),
            )
            .unwrap();
        handle.complete().unwrap();
        assert!(ctx.motion_manager.update_animations().is_err());
        assert_eq!(completed.get(), 0);
        reject.set(false);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(output.get_val(), 1.0);
        assert_eq!(completed.get(), 1);
        owner.drop_widget(ctx).unwrap();
        assert!(!binding.is_alive());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn layout_measurement_sources_stabilize_without_advancing_animation_commands_twice() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&bar.controller(), Default::default())
            .unwrap();
        let native = StateCell::new(0.0);
        let output = native.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind(&values.progress, move |value| {
                output.set_if_changed(value);
                Ok(())
            })
            .unwrap();
        bar.set_offset(400.0).unwrap();
        settled_semantic_snapshot(owner.as_mut(), ctx, (1000.0, 800.0)).unwrap();
        assert_eq!(values.progress.get(), 0.5);
        assert_eq!(native.get_val(), 0.5);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn attaching_at_an_existing_scroll_position_starts_with_zero_velocity() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        bar.set_offset(400.0).unwrap();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&bar.controller(), Default::default())
            .unwrap();
        assert_eq!(values.position.get(), 400.0);
        assert_eq!(values.progress.get(), 0.5);
        assert_eq!(values.info().velocity, 0.0);
    });
}
#[test]
fn metadata_remeasurement_in_one_native_frame_preserves_scroll_velocity() {
    with_build_context(|ctx| {
        ctx.scene.set_viewport_size((1000.0, 800.0)).unwrap();
        let owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&bar.controller(), Default::default())
            .unwrap();
        bar.set_offset(40.0).unwrap();
        ctx.motion(owner.id())
            .unwrap()
            .sources
            .update_inputs(10.0)
            .unwrap();
        let velocity = values.info().velocity;
        assert!(velocity > 0.0);
        assert!((values.position.velocity(10.0) - velocity).abs() < velocity.abs() * 1e-12);
        ctx.scene.set_viewport_size((1200.0, 900.0)).unwrap();
        ctx.motion(owner.id())
            .unwrap()
            .sources
            .update_inputs(12.0)
            .unwrap();
        assert_eq!(
            values.info().velocity,
            velocity,
            "a post-layout metadata pass is not another physical scroll sample"
        );
        assert!(
            (values.position.velocity(12.0) - velocity).abs() < velocity.abs() * 1e-12,
            "the value also retains one velocity history within this frame"
        );
    });
}
#[test]
fn unmeasured_scroll_sources_preserve_initial_zero_until_real_geometry_is_available() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&bar.controller(), Default::default())
            .unwrap();
        assert_eq!(
            values.progress.get(),
            0.0,
            "an unattached container is not a completed empty range"
        );
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.0);
        assert!(!ctx.motion_manager.has_running_animations());
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_content_size((200.0, 1000.0)).unwrap();
        bar.set_offset(400.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.5);
        assert_eq!(
            values.info().velocity,
            0.0,
            "the first real measurement attaches at its current position"
        );
        assert_eq!(values.position.velocity(values.info().time), 0.0);
        bar.set_viewport_size((0.0, 0.0)).unwrap();
        bar.set_content_size((0.0, 0.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(
            values.progress.get(),
            1.0,
            "explicitly measured zero geometry follows the upstream completed range"
        );
    });
}
#[test]
fn partial_or_rejected_metrics_do_not_attach_a_scroll_source_and_clones_share_readiness() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut bar = ScrollBarY::build(ctx).unwrap();
        let early_controller = bar.controller();
        let values = ctx
            .motion(owner.id())
            .unwrap()
            .scroll(&early_controller, Default::default())
            .unwrap();
        bar.set_viewport_size((200.0, 200.0)).unwrap();
        bar.set_rail_size((20.0, 20.0)).unwrap();
        assert!(bar.set_content_size((200.0, f32::NAN)).is_err());
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.0);
        bar.set_content_size((200.0, 1000.0)).unwrap();
        early_controller.set_offset(400.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(values.progress.get(), 0.5);
        assert_eq!(values.info().velocity, 0.0);
    });
}
