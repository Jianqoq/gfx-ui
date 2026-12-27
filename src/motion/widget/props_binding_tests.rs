use super::*;
use crate::{
    elements::Rect,
    motion::{tween, visual},
    testing::{settled_semantic_snapshot, with_build_context},
    var::State,
};

fn opacity(value: f64) -> MotionProps {
    MotionProps::new()
        .animate(visual().opacity(value))
        .transition(tween(0.0))
}

#[test]
fn bound_motion_props_update_the_original_owner_and_retire_replaced_sources() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let owner = widget.id();
        let first = State::new(opacity(0.8));
        let second = State::new(opacity(0.5));
        widget.bind_motion(ctx, &first).unwrap();
        let prepare = |widget: &mut Motion<Rect>, ctx: &mut BuildContext<'_>| {
            settled_semantic_snapshot(widget, ctx, (100.0, 100.0)).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            widget.controller().current(Property::Opacity).unwrap()
        };
        assert_eq!(prepare(&mut widget, ctx), 0.8);

        ctx.redraw_signal.set(false);
        first.set(opacity(0.4));
        assert!(ctx.redraw_signal.get());
        assert_eq!(prepare(&mut widget, ctx), 0.4);
        assert_eq!(widget.id(), owner);

        widget.bind_motion(ctx, &second).unwrap();
        assert_eq!(prepare(&mut widget, ctx), 0.5);
        ctx.redraw_signal.set(false);
        first.set(opacity(0.2));
        assert!(!ctx.redraw_signal.get());

        widget.configure_motion(ctx, opacity(0.7)).unwrap();
        assert_eq!(prepare(&mut widget, ctx), 0.7);
        ctx.redraw_signal.set(false);
        second.set(opacity(0.3));
        assert!(!ctx.redraw_signal.get());

        widget.bind_motion(ctx, &second).unwrap();
        assert_eq!(prepare(&mut widget, ctx), 0.3);
        ctx.remove(owner).unwrap();
        ctx.redraw_signal.set(false);
        second.set(opacity(0.9));
        assert!(!ctx.redraw_signal.get());
    });
}
