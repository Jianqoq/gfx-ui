//! Execute native mount state against snapshots from unmodified makeUseVisualState.
use super::*;
use crate::{
    elements::Rect,
    motion::{tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
include!("fixtures/initial.rs");
#[crate::macros::component(hierarchy:root {child})]
struct Group {
    #[child]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}
#[crate::macros::component(hierarchy:root {parent})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    parent: Motion<Group>,
}
#[test]
fn native_initial_values_match_all_pinned_source_snapshots() {
    for &(initial, label, inherit, context, expected) in INITIALS {
        with_build_context(|ctx| {
            let mut fixture = Fixture::build(ctx).unwrap();
            fixture.root.width(px(300.0)).height(px(100.0));
            fixture.parent.view.child.width(px(40.0)).height(px(20.0));
            let closed = visual().x(-10.0).opacity(0.0).width(0.0);
            let open = visual().x(100.0).opacity(0.5).width(100.0);
            let parent = match context {
                1 => MotionProps::new()
                    .initial_variant("closed")
                    .animate_variant("open"),
                2 => MotionProps::new()
                    .initially_target()
                    .animate_variant("open"),
                _ => MotionProps::new(),
            };
            fixture.parent.configure_motion(ctx, parent).unwrap();
            let mut props = MotionProps::new()
                .variants(
                    [
                        ("closed".into(), closed.clone()),
                        ("open".into(), open.clone()),
                    ]
                    .into(),
                )
                .inherit(inherit)
                .transition(tween(100.0));
            props = if label {
                props.animate_variant("open")
            } else {
                props.animate(open)
            };
            props = match initial {
                1 => props.initially_target(),
                2 => props.initial(closed),
                3 => props.initial_variant("closed"),
                _ => props,
            };
            fixture
                .parent
                .view
                .child
                .configure_motion(ctx, props)
                .unwrap();
            settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
            let control = fixture.parent.view.child.controller();
            assert_eq!(
                [
                    control.current(Property::X).unwrap(),
                    control.current(Property::Opacity).unwrap(),
                    control.current(Property::Width).unwrap()
                ],
                expected,
                "initial={initial} label={label} inherit={inherit} context={context}"
            );
        });
    }
}
